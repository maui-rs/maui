use super::{Error, Reply, Value};
use crate::Events;
use std::{cell::RefCell, collections::HashMap};
type Call = Reply<'static, Result<Value, Error>>;
type Pending = RefCell<Option<Call>>;
type Requests = Rc<RefCell<HashMap<*const Pending, std::rc::Weak<Pending>>>>;
type Channels = Rc<RefCell<HashMap<&'static str, Rc<Events<Value>>>>>;
use std::{cell::Cell, future::poll_fn, pin::pin, rc::Rc, task::Poll, time::Duration};
use web_time::Instant;

type Action = RefCell<Option<Box<dyn FnOnce()>>>;
#[derive(Default)]
pub(super) struct Releases(RefCell<Vec<std::rc::Weak<Action>>>);
impl Releases {
    pub(super) fn track(&self, release: &Release) {
        let mut entries = self.0.borrow_mut();
        entries.retain(|v| v.strong_count() > 0);
        entries.push(Rc::downgrade(&release.0));
    }
    pub(super) fn drain(&self) -> impl Iterator<Item = Box<dyn FnOnce()>> {
        self.0
            .take()
            .into_iter()
            .rev()
            .filter_map(|weak| weak.upgrade()?.take())
    }
}

/// Runs a pre-bound release once, on drop or when its plugin detaches.
#[must_use = "retain this guard for the lifetime of the native resource"]
pub struct Release(Rc<Action>);

impl Release {
    /// Call after an explicit release has succeeded.
    pub fn disarm(&self) {
        self.0.take();
    }

    pub fn is_armed(&self) -> bool {
        self.0.borrow().is_some()
    }
}
impl Drop for Release {
    fn drop(&mut self) {
        if let Some(action) = self.0.take() {
            action();
        }
    }
}

/// Per-registration totals. Only method names and timings are recorded.
#[derive(Default, Clone, Copy, Debug)]
pub struct Diagnostics {
    pub plugin: &'static str,
    pub pending: usize,
    pub completed: u64,
    pub cancelled: u64,
    pub failed: u64,
    pub elapsed: Duration,
    pub dropped_events: u64,
    /// Live native topic subscriptions and queued deliveries across them.
    pub subscribers: usize,
    pub queued_events: usize,
    pub last_method: &'static str,
    pub last_duration: Duration,
}

#[derive(Clone)]
pub(crate) struct Scope {
    closed: async_channel::Receiver<()>,
    close: async_channel::Sender<()>,
    pub stats: Rc<Cell<Diagnostics>>,
    pub channels: Channels,
    requests: Requests,
    releases: Rc<Releases>,
}

impl Default for Scope {
    fn default() -> Self {
        Self::new("")
    }
}

impl Scope {
    pub(crate) fn new(name: &'static str) -> Self {
        let (close, closed) = async_channel::bounded(1);
        Self {
            close,
            closed,
            requests: Default::default(),
            releases: Default::default(),
            channels: Default::default(),
            stats: Rc::new(Cell::new(Diagnostics {
                plugin: name,
                ..Default::default()
            })),
        }
    }

    pub(super) fn release(&self, action: impl FnOnce() + 'static) -> Result<Release, Error> {
        if !self.active() {
            return Err(Error::Disconnected);
        }
        let guard = Release(Rc::new(RefCell::new(Some(Box::new(action)))));
        self.releases.track(&guard);
        Ok(guard)
    }

    pub(crate) fn close(&self) {
        if !self.close.close() {
            return;
        }
        let mut stats = self.stats.get();
        stats.cancelled = stats.cancelled.saturating_add(stats.pending as u64);
        stats.pending = 0;
        self.stats.set(stats);
        // A cancelled consumer may leave an unpolled read in an EventReader.
        // Revoke the underlying ticket even when that reader is never polled again.
        for (_, pending) in self.requests.take() {
            if let Some(call) = pending.upgrade() {
                call.take();
            }
        }
        for action in self.releases.drain() {
            action();
        }
        for (_, channel) in self.channels.take() {
            self.retire(&channel);
            channel.close();
        }
    }
    pub(super) fn retire(&self, channel: &Events<Value>) {
        let mut stats = self.stats.get();
        stats.dropped_events = stats.dropped_events.saturating_add(channel.dropped());
        self.stats.set(stats);
    }
    pub(super) fn diagnostics(&self) -> Diagnostics {
        let mut stats = self.stats.get();
        for channel in self.channels.borrow().values() {
            let (subscribers, queued) = channel.queues();
            stats.subscribers += subscribers;
            stats.queued_events += queued;
            stats.dropped_events = stats.dropped_events.saturating_add(channel.dropped());
        }
        stats
    }
    pub(super) fn active(&self) -> bool {
        !self.closed.is_closed()
    }

    pub(super) async fn wait(&self, call: Call) -> Result<Value, Error> {
        struct Ticket<'a>(&'a Requests, Rc<Pending>);
        impl Drop for Ticket<'_> {
            fn drop(&mut self) {
                self.0.borrow_mut().remove(&Rc::as_ptr(&self.1));
            }
        }
        if !self.active() {
            return Err(Error::Disconnected);
        }
        let ticket = Ticket(&self.requests, Rc::new(RefCell::new(Some(call))));
        self.requests
            .borrow_mut()
            .insert(Rc::as_ptr(&ticket.1), Rc::downgrade(&ticket.1));
        poll_fn(|cx| {
            // Native calls can synchronously re-enter the application.
            let Some(mut future) = ticket.1.take() else {
                return Poll::Ready(Err(Error::Disconnected));
            };
            let result = future.as_mut().poll(cx);
            if !self.active() {
                return Poll::Ready(Err(Error::Disconnected));
            }
            if result.is_pending() {
                ticket.1.replace(Some(future));
            }
            result
        })
        .await
    }

    pub(crate) async fn run<T>(
        &self,
        name: &'static str,
        call: impl Future<Output = Result<T, Error>>,
    ) -> Result<T, Error> {
        if self.closed.is_closed() {
            return Err(Error::Disconnected);
        }
        let mut stats = self.stats.get();
        stats.pending += 1;
        self.stats.set(stats);
        let mut guard = Measure {
            scope: self,
            start: Instant::now(),
            name,
            success: None,
        };
        let mut end = pin!(self.closed.recv());
        let mut future = pin!(call);
        let result = poll_fn(|cx| {
            if end.as_mut().poll(cx).is_ready() {
                return Poll::Ready(Err(Error::Disconnected));
            }
            future.as_mut().poll(cx)
        })
        .await;
        if !self.active() {
            return Err(Error::Disconnected);
        }
        if !matches!(result, Err(Error::Cancelled)) {
            guard.success = Some(result.is_ok());
        }
        result
    }
}

struct Measure<'a> {
    scope: &'a Scope,
    start: Instant,
    name: &'static str,
    success: Option<bool>,
}
impl Drop for Measure<'_> {
    fn drop(&mut self) {
        // close() already accounted for every outstanding call, including
        // futures retained in a reader that may never be polled again.
        if !self.scope.active() {
            return;
        }
        let mut stats = self.scope.stats.get();
        stats.pending -= 1;
        match self.success {
            Some(true) => stats.completed += 1,
            Some(false) => stats.failed += 1,
            None => stats.cancelled += 1,
        }
        stats.last_method = self.name;
        stats.last_duration = self.start.elapsed();
        stats.elapsed += stats.last_duration;
        self.scope.stats.set(stats);
    }
}

/// One outstanding native read per stream. Cancelling the consumer never
/// abandons the host waiter. A later consumer resumes the same read.
#[derive(Default)]
pub struct EventReader {
    pending: async_lock::Mutex<Option<Call>>,
}
impl EventReader {
    pub async fn next(
        &self,
        start: impl FnOnce() -> Reply<'static, Result<Value, Error>>,
    ) -> Result<Value, Error> {
        let mut pending = self.pending.lock().await;
        let value = pending.get_or_insert_with(start).as_mut().await;
        *pending = None;
        value
    }
}

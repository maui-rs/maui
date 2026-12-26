//! Deterministic, application-local test transport. No native runtime required.
use super::*;
use std::{cell::RefCell, collections::VecDeque};

#[derive(Default)]
pub struct MockHost {
    topics: Topics,
    calls: RefCell<VecDeque<Invocation>>,
}
pub struct Invocation {
    pub plugin: &'static str,
    pub method: &'static str,
    pub args: Vec<Value>,
    buffer: Option<Weak<Buffer>>,
    result: async_channel::Sender<Result<Value, Error>>,
}
impl Invocation {
    pub fn take_bytes(&self) -> Option<Vec<u8>> {
        self.buffer.as_ref()?.upgrade()?.take()
    }
    pub fn reply_bytes(self, bytes: Vec<u8>) -> bool {
        let Some(packet) = self.buffer.as_ref().and_then(Weak::upgrade) else {
            return false;
        };
        packet.reply(bytes);
        self.reply(Ok(Value::Null))
    }
    pub fn reply(self, value: Result<Value, Error>) -> bool {
        self.result.try_send(value).is_ok()
    }
}
impl MockHost {
    pub fn emit(&self, plugin: &str, topic: &str, value: Value) {
        self.topics.emit(plugin, topic, value);
    }
    pub fn services(self: &Rc<Self>) -> Services {
        Services::with_host(self.clone())
    }
    pub fn next(&self) -> Option<Invocation> {
        let mut calls = self.calls.borrow_mut();
        while let Some(call) = calls.pop_front() {
            if !call.result.is_closed() {
                return Some(call);
            }
        }
        None
    }
}
impl Transport for MockHost {
    fn listen(
        &self,
        plugin: &'static str,
        topic: &'static str,
        sink: Weak<crate::Events<Value>>,
    ) -> Result<(), Error> {
        self.topics.add(plugin, topic, sink);
        Ok(())
    }
    fn invoke(
        &self,
        plugin: &'static str,
        method: &'static str,
        args: Vec<Value>,
        buffer: Option<Rc<Buffer>>,
    ) -> Reply<'static, Result<Value, Error>> {
        let (tx, rx) = async_channel::bounded(1);
        self.calls.borrow_mut().push_back(Invocation {
            plugin,
            method,
            args,
            buffer: buffer.as_ref().map(Rc::downgrade),
            result: tx,
        });
        Box::pin(async move {
            let _packet = buffer;
            rx.recv().await.map_err(|_| Error::Disconnected)?
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    fn setup() -> (Services, Rc<MockHost>, Rc<Adapter>) {
        let host = Rc::new(MockHost::default());
        let mut services = host.services();
        services
            .register_plugin("files", |s| {
                s.register(Rc::new(s.adapter()?))
                    .map_err(|_| "duplicate adapter")
            })
            .unwrap();
        let adapter = services.get().unwrap();
        (services, host, adapter)
    }

    #[test]
    fn shutdown_cancels_pending_and_retained_handles_on_a_live_host() {
        let (mut services, host, adapter) = setup();
        let mut cx = Context::from_waker(Waker::noop());
        let mut call = Box::pin(adapter.request::<Value>(json!({"op":"pick"})));
        assert!(call.as_mut().poll(&mut cx).is_pending());
        assert_eq!(services.diagnostics()[0].pending, 1);
        let sent = host.next().unwrap();
        services.shutdown();
        assert_eq!(adapter.diagnostics().pending, 0);
        assert_eq!(adapter.diagnostics().cancelled, 1);
        assert!(matches!(
            call.as_mut().poll(&mut cx),
            Poll::Ready(Err(Error::Disconnected))
        ));
        assert!(!sent.reply(Ok(Value::Null)));
        let mut another = Box::pin(adapter.request::<Value>(()));
        assert!(matches!(
            another.as_mut().poll(&mut cx),
            Poll::Ready(Err(Error::Disconnected))
        ));
        assert!(host.next().is_none());
        assert_eq!(adapter.diagnostics().pending, 0);
    }

    #[test]
    fn binary_calls_are_scoped_and_cancellation_is_not_a_failure() {
        let (_services, host, adapter) = setup();
        let mut cx = Context::from_waker(Waker::noop());
        let mut call = Box::pin(adapter.transfer("write", vec![], &[0, 255, 1]));
        assert!(call.as_mut().poll(&mut cx).is_pending());
        let post = host.next().unwrap();
        assert_eq!(post.take_bytes().unwrap(), [0, 255, 1]);
        assert!(post.take_bytes().is_none());
        assert!(post.reply_bytes(vec![4, 0, 5]));
        assert!(matches!(call.as_mut().poll(&mut cx),Poll::Ready(Ok((_,data))) if data==[4,0,5]));
        let mut pending = Box::pin(adapter.transfer("write", vec![], &[7]));
        assert!(pending.as_mut().poll(&mut cx).is_pending());
        let cancelled = host.next().unwrap();
        drop(pending);
        assert!(cancelled.take_bytes().is_none());
        assert!(!cancelled.reply_bytes(vec![9]));
        let mut denied = Box::pin(adapter.call::<Value>("pick", vec![]));
        assert!(denied.as_mut().poll(&mut cx).is_pending());
        assert!(host.next().unwrap().reply(Err(Error::Cancelled)));
        assert!(matches!(
            denied.as_mut().poll(&mut cx),
            Poll::Ready(Err(Error::Cancelled))
        ));
        let stats = adapter.diagnostics();
        assert_eq!(
            (
                stats.completed,
                stats.cancelled,
                stats.failed,
                stats.pending
            ),
            (1, 2, 0, 0)
        );
    }

    #[test]
    fn shutdown_releases_unread_input_before_the_caller_polls_again() {
        let (mut services, host, adapter) = setup();
        let mut cx = Context::from_waker(Waker::noop());
        let mut send = Box::pin(adapter.transfer("send", vec![], &[123]));
        assert!(send.as_mut().poll(&mut cx).is_pending());
        let pending = host.next().unwrap();
        services.shutdown();
        assert!(pending.take_bytes().is_none());
        assert!(!pending.reply_bytes(vec![1]));
        assert!(matches!(
            send.as_mut().poll(&mut cx),
            Poll::Ready(Err(Error::Disconnected))
        ));
    }

    #[test]
    fn resources_release_once_on_drop_or_detach_even_with_retained_handles() {
        let (mut services, host, adapter) = setup();
        let tasks = Rc::new(RefCell::new(Vec::new()));
        let release = |id| {
            let tasks = tasks.clone();
            adapter.release_on_drop("close", vec![json!(id)], move |task| {
                tasks.borrow_mut().push(task)
            })
        };
        let retained = release(1).unwrap();
        let explicit = release(2).unwrap();
        explicit.disarm();
        drop(explicit);
        drop(release(3).unwrap());
        assert_eq!(host.next().unwrap().args, vec![json!(3)]);
        assert!(host.next().is_none());
        services.shutdown();
        assert!(!retained.is_armed());
        let call = host.next().unwrap();
        assert_eq!(call.args, vec![json!(1)]);
        assert!(call.reply(Ok(Value::Null)));
        assert!(matches!(release(4), Err(Error::Disconnected)));
        drop(retained);
        assert_eq!(tasks.borrow().len(), 2);
        assert!(host.next().is_none());
    }

    #[test]
    fn shutdown_revokes_unpolled_event_tickets() {
        let (mut services, host, adapter) = setup();
        let mut cx = Context::from_waker(Waker::noop());
        let reader = EventReader::default();
        let mut first =
            Box::pin(reader.next(|| Box::pin(async move { adapter.request("event").await })));
        assert!(first.as_mut().poll(&mut cx).is_pending());
        drop(first);
        let ticket = host.next().unwrap();
        services.shutdown();
        assert!(!ticket.reply(Ok(json!("late"))));
    }
    #[test]
    fn structured_errors_survive_native_string_replies() {
        assert!(matches!(
            Error::native(json!({"code":"permission_denied"})),
            Error::PermissionDenied
        ));
        assert!(
            matches!(Error::rejection(json!({"code":"custom","message":"full","device":7})),Error::Native{details,..} if details["device"]==7)
        );
        assert!(matches!(Error::native("simple error"),Error::Rejected(v) if v=="simple error"));
    }
    #[test]
    fn cancelled_reader_resumes_the_same_native_wait() {
        let (_services, host, adapter) = setup();
        let mut cx = Context::from_waker(Waker::noop());
        let reader = EventReader::default();
        let mut first =
            Box::pin(reader.next(|| Box::pin(async move { adapter.request("event").await })));
        assert!(first.as_mut().poll(&mut cx).is_pending());
        drop(first);
        assert!(host.next().unwrap().reply(Ok(json!("started"))));
        let mut next = Box::pin(reader.next(|| panic!("duplicated read")));
        assert!(matches!(next.as_mut().poll(&mut cx),Poll::Ready(Ok(v)) if v=="started"));
    }

    #[test]
    fn topics_are_isolated_bounded_and_closed_on_shutdown() {
        let (mut services, host, adapter) = setup();
        let one = adapter
            .subscribe("progress", std::num::NonZeroUsize::MIN)
            .unwrap();
        let two = adapter
            .subscribe("progress", std::num::NonZeroUsize::new(2).unwrap())
            .unwrap();
        host.emit("other", "progress", json!(0));
        host.emit("files", "progress", json!(1));
        host.emit("files", "progress", json!(2));
        assert_eq!(adapter.diagnostics().subscribers, 2);
        assert_eq!(adapter.diagnostics().queued_events, 3);
        assert_eq!(one.try_recv().unwrap(), 2);
        assert_eq!(two.try_recv().unwrap(), 1);
        assert_eq!(adapter.diagnostics().dropped_events, 1);
        services.shutdown();
        assert!(two.is_closed());
        assert_eq!(adapter.diagnostics().subscribers, 0);
        assert_eq!(adapter.diagnostics().queued_events, 0);
        assert_eq!(adapter.diagnostics().dropped_events, 1);
    }

    #[test]
    fn rollback_revokes_only_failed_adapters() {
        let (mut services, _, _) = setup();
        let mut clone = None;
        let err = services.register_plugin("broken", |s| {
            clone = Some(s.adapter()?);
            Err("no permission")
        });
        assert_eq!(
            err,
            Err(crate::RegistrationError {
                plugin: "broken",
                reason: "no permission"
            })
        );
        assert_eq!(services.diagnostics().len(), 1);
        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(
            Box::pin(clone.unwrap().request::<Value>(()))
                .as_mut()
                .poll(&mut cx),
            Poll::Ready(Err(Error::Disconnected))
        ));
    }
}

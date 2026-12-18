use super::Route;
use futures::channel::oneshot;
use maui::plugin::{
    Reply, Services,
    host::{Error, Transport},
};
use maui::{Global, Render};
pub use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::{Rc, Weak},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct RequestId(pub(crate) u32);

pub enum Event {
    Loaded {
        query: Value,
        width: u32,
        height: u32,
    },
    Shown,
    Hidden,
    Resized {
        width: u32,
        height: u32,
    },
    Reply {
        request: RequestId,
        result: Result<Value, Value>,
    },
    Unloaded,
}

/// Native page stack operations. URLs use WeChat paths, including a leading slash.
pub enum Navigation<'a> {
    Push(&'a str),
    Replace(&'a str),
    Tab(&'a str),
    Relaunch(&'a str),
    Back,
}

/// Calls are queued until Rust returns to the host, avoiding re-entry from JS.
#[derive(Default)]
pub struct Host {
    pub(crate) route: Route,
    queue: Rc<RefCell<Queue>>,
}

#[derive(Default)]
struct Queue {
    next: u32,
    pending: BTreeMap<RequestId, Pending>,
    calls: Vec<Value>,
}

enum Pending {
    Page,
    Service(oneshot::Sender<Result<Value, Error>>),
}

impl Queue {
    fn request(&mut self, pending: Pending) -> RequestId {
        self.next = self
            .next
            .checked_add(1)
            .expect("exhausted plugin request ids");
        let id = RequestId(self.next);
        self.pending.insert(id, pending);
        id
    }
}

// A suspended Rust future must not keep the application or its services alive.
struct Request {
    id: RequestId,
    queue: Weak<RefCell<Queue>>,
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(queue) = self.queue.upgrade() {
            let mut queue = queue.borrow_mut();
            if queue.pending.remove(&self.id).is_some() {
                queue.calls.retain(|call| call["id"] != self.id.0);
            }
        }
    }
}

struct PageTransport(Rc<RefCell<Queue>>);

impl Transport for PageTransport {
    fn invoke(
        &self,
        plugin: &'static str,
        name: &'static str,
        args: Vec<Value>,
    ) -> Reply<'static, Result<Value, Error>> {
        let (tx, rx) = oneshot::channel();
        let id = {
            let mut queue = self.0.borrow_mut();
            let id = queue.request(Pending::Service(tx));
            queue
                .calls
                .push(json!({"id":id.0,"plugin":plugin,"name":name,"args":args}));
            id
        };
        let request = Request {
            id,
            queue: Rc::downgrade(&self.0),
        };
        Box::pin(async move {
            let _request = request;
            rx.await.unwrap_or(Err(Error::Disconnected))
        })
    }
}

impl Drop for PageTransport {
    fn drop(&mut self) {
        // Drop senders outside the borrow. Cancellation may wake the calling task.
        let cancelled = {
            let mut queue = self.0.borrow_mut();
            let Queue { pending, calls, .. } = &mut *queue;
            let cancelled = pending
                .extract_if(.., |_, request| matches!(request, Pending::Service(_)))
                .collect::<Vec<_>>();
            calls.retain(|call| {
                call["id"]
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .is_some_and(|id| pending.contains_key(&RequestId(id)))
            });
            cancelled
        };
        drop(cancelled);
    }
}

impl Host {
    pub(crate) fn services(&self) -> Services {
        Services::with_host(Rc::new(PageTransport(self.queue.clone())))
    }

    pub(crate) fn take_calls(&self) -> Vec<Value> {
        std::mem::take(&mut self.queue.borrow_mut().calls)
    }

    pub(crate) fn reply(
        &self,
        request: RequestId,
        result: Result<Value, Value>,
    ) -> Result<Option<Event>, &'static str> {
        let pending = self.queue.borrow_mut().pending.remove(&request);
        match pending {
            Some(Pending::Page) => Ok(Some(Event::Reply { request, result })),
            Some(Pending::Service(sender)) => {
                let _ = sender.send(result.map_err(Error::Rejected));
                Ok(None)
            }
            // A dropped future may have cancelled an already dispatched call.
            None if request.0 != 0 && request.0 <= self.queue.borrow().next => Ok(None),
            None => Err("unknown page request"),
        }
    }

    /// Available from the first Loaded event. Empty for a host with no route.
    pub fn route(&self) -> &Route {
        &self.route
    }

    /// Receive success or failure as Event::Reply with the returned ID.
    pub fn navigate(&mut self, navigation: Navigation<'_>) -> RequestId {
        let (name, options) = match navigation {
            Navigation::Push(url) => ("navigateTo", json!({"url":url})),
            Navigation::Replace(url) => ("redirectTo", json!({"url":url})),
            Navigation::Tab(url) => ("switchTab", json!({"url":url})),
            Navigation::Relaunch(url) => ("reLaunch", json!({"url":url})),
            Navigation::Back => ("navigateBack", json!({"delta":1})),
        };
        let mut queue = self.queue.borrow_mut();
        let id = queue.request(Pending::Page);
        queue
            .calls
            .push(json!({"id":id.0,"navigation":name,"options":options}));
        id
    }
}

impl Global for Host {}

/// Lifecycle hooks for a regular MAUI `Render` view. Use an empty impl
/// for pages without hooks. Listeners can use `cx.global_mut::<Host>()`.
pub trait Page: Render + Default {
    /// Configure the standard application, for example with Application::with_assets.
    fn configure(app: maui::Application) -> maui::Application {
        app
    }

    fn event(&mut self, _event: Event, _host: &mut Host) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::FutureExt as _;
    use maui::plugin::host::Adapter;

    #[test]
    fn calls_are_scoped_to_the_registered_interface_and_cancelled_on_detach() {
        let mut host = Host::default();
        let mut services = host.services();
        assert!(services.adapter().is_err());
        services
            .register_plugin("phone-info", |services| {
                let adapter = services.adapter()?;
                services.register(Rc::new(adapter)).map_err(|_| "duplicate")
            })
            .unwrap();
        assert!(services.adapter().is_err());
        let adapter = services.get::<Adapter>().unwrap();
        let mut call = Box::pin(adapter.call::<String>("read", vec![json!(7)]));
        assert!(call.as_mut().now_or_never().is_none());
        let route = host.navigate(Navigation::Back);
        let calls = host.take_calls();
        assert_eq!(
            calls[0],
            json!({"plugin":"phone-info","name":"read","id":1,"args":[7]})
        );
        assert!(
            matches!(host.reply(route,Ok(Value::Null)), Ok(Some(Event::Reply { request, .. })) if request == route)
        );
        assert!(host.reply(RequestId(1), Ok(json!("ok"))).unwrap().is_none());
        assert_eq!(call.now_or_never().unwrap().unwrap(), "ok");

        let mut cancelled = Box::pin(adapter.call::<String>("read", vec![]));
        assert!(cancelled.as_mut().now_or_never().is_none());
        drop(cancelled);
        assert!(host.take_calls().is_empty());
        assert!(
            host.reply(RequestId(3), Ok(json!("late")))
                .unwrap()
                .is_none()
        );
        let mut pending = Box::pin(adapter.call::<String>("read", vec![]));
        assert!(pending.as_mut().now_or_never().is_none());
        let back = host.navigate(Navigation::Back);
        services.shutdown();
        let queued = host.take_calls();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0]["navigation"], "navigateBack");
        assert!(matches!(
            host.reply(back, Ok(Value::Null)),
            Ok(Some(Event::Reply { .. }))
        ));
        assert!(matches!(
            pending.now_or_never(),
            Some(Err(Error::Disconnected))
        ));
        assert!(matches!(
            adapter.call::<String>("read", vec![]).now_or_never(),
            Some(Err(Error::Disconnected))
        ));
        assert!(host.reply(RequestId(99), Ok(Value::Null)).is_err());
    }
}

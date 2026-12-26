//! All dispatch and replies run on the host UI loop. A dropped future retires
//! its request, so a late Activity result cannot complete a different call.
use super::*;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

thread_local! {
    static HOST: RefCell<Option<Rc<Queue>>> = const { RefCell::new(None) };
    static SEQUENCE: Cell<u64> = const { Cell::new(0) };
}
// The native handle names a live request, never a pointer. The request
// owns both the reply sender and the byte storage for its entire lifetime.
struct Pending {
    sender: async_channel::Sender<Result<Value, Error>>,
    buffer: Option<Rc<Buffer>>,
}
fn buffer(id: u32) -> Option<Rc<Buffer>> {
    HOST.with(|h| {
        h.borrow()
            .as_ref()?
            .pending
            .borrow()
            .get(&u64::from(id))?
            .buffer
            .clone()
    })
}
pub fn take_bytes(id: u32) -> Option<Vec<u8>> {
    buffer(id)?.take()
}
pub fn reply_bytes(id: u32, bytes: Vec<u8>) {
    if let Some(packet) = buffer(id) {
        packet.reply(bytes);
    }
}

struct Queue {
    releases: scope::Releases,
    topics: Topics,
    wake: fn(),
    outbound: RefCell<Vec<Value>>,
    pending: RefCell<HashMap<u64, Pending>>,
}
pub fn attach(wake: fn()) {
    cancel_all();
    HOST.with(|h| {
        h.replace(Some(Rc::new(Queue {
            releases: Default::default(),
            wake,
            topics: Default::default(),
            outbound: RefCell::default(),
            pending: RefCell::default(),
        })))
    });
}
pub fn cancel_all() {
    if let Some(q) = HOST.with(|h| h.borrow().clone()) {
        q.outbound.borrow_mut().clear();
        let pending = q.pending.take();
        // Native detach already frees this Activity or UIAbility's resources.
        // Never run their cleanup calls on the replacement host.
        q.releases.drain().for_each(drop);
        q.topics.disconnect();
        drop(pending);
    }
}
pub fn detach() {
    cancel_all();
    HOST.with(|h| h.take());
}
pub(super) fn transport() -> Option<Rc<dyn Transport>> {
    HOST.with(|h| h.borrow().clone().map(|q| q as Rc<dyn Transport>))
}
pub fn drain() -> Vec<Value> {
    HOST.with(|h| {
        h.borrow()
            .as_ref()
            .map(|q| q.outbound.take())
            .unwrap_or_default()
    })
}
pub fn complete(message: &Value) {
    if let (Some(plugin), Some(topic)) = (message["plugin"].as_str(), message["topic"].as_str()) {
        if let Some(host) = HOST.with(|h| h.borrow().clone()) {
            host.topics.emit(plugin, topic, message["value"].clone());
        }
        return;
    }
    let Some(id) = message["id"].as_u64() else {
        return;
    };
    let tx = HOST.with(|h| h.borrow().as_ref()?.pending.borrow_mut().remove(&id));
    if let Some(tx) = tx {
        let _ = tx.sender.try_send(
            if let Some(reason) = message.get("error").filter(|e| !e.is_null()) {
                Err(Error::rejection(reason.clone()))
            } else {
                Ok(message["result"].clone())
            },
        );
    }
}
struct Ticket(u64, &'static str);
impl Drop for Ticket {
    fn drop(&mut self) {
        HOST.with(|h| {
            let app = h.borrow();
            let Some(q) = app.as_ref() else {
                return;
            };
            if q.pending.borrow_mut().remove(&self.0).is_some() {
                let mut outgoing = q.outbound.borrow_mut();
                if let Some(index) = outgoing
                    .iter()
                    .position(|m| m["id"].as_u64() == Some(self.0))
                {
                    outgoing.remove(index);
                } else {
                    outgoing.push(
                        json!({"id":self.0,"plugin":self.1,"method":"","args":[],"cancel":true}),
                    );
                    drop(outgoing);
                    (q.wake)();
                }
            }
        });
    }
}
impl Transport for Queue {
    fn track_release(&self, release: &Release) {
        self.releases.track(release);
    }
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
        interface: &'static str,
        method: &'static str,
        args: Vec<Value>,
        buffer: Option<Rc<Buffer>>,
    ) -> Reply<'static, Result<Value, Error>> {
        let id = SEQUENCE.with(|c| {
            let id = c.get() + 1;
            c.set(id);
            id
        });
        let (tx, rx) = async_channel::bounded(1);

        let mut request = json!({"id":id,"plugin":interface,"method":method});
        if buffer.is_some() {
            let Ok(slot) = u32::try_from(id) else {
                return Box::pin(async { Err(Error::Unavailable) });
            };
            request["buffer"] = json!(slot);
        }
        self.pending
            .borrow_mut()
            .insert(id, Pending { sender: tx, buffer });
        request["args"] = Value::Array(args);
        self.outbound.borrow_mut().push(request);
        (self.wake)();
        let ticket = Ticket(id, interface);
        Box::pin(async move {
            let _guard = ticket;
            rx.recv().await.map_err(|_| Error::Disconnected)?
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn json_arguments_are_never_consumed_as_buffers_and_drop_cancels_delivered_calls() {
        attach(|| {});
        let args = vec![json!({"$mauiBuffer":7})];
        let request = transport()
            .unwrap()
            .invoke("files", "read", args.clone(), None);
        let sent = drain().pop().unwrap();
        assert_eq!(sent["args"], json!(args));
        assert!(sent.get("buffer").is_none());
        drop(request);
        let cancel = drain().pop().unwrap();
        assert_eq!(cancel["id"], sent["id"]);
        assert_eq!(cancel["cancel"], true);
        detach();
    }
    #[test]
    fn binary_payloads_do_not_travel_in_json_or_cross_sessions() {
        attach(|| {});
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let adapter = Adapter {
            host: Some(Rc::downgrade(&transport().unwrap())),
            scope: Scope::new("files"),
            local: None,
            interface: "files",
        };
        let mut transfer = Box::pin(adapter.transfer("invoke", vec![json!("read")], &[0, 255, 7]));
        assert!(transfer.as_mut().poll(&mut cx).is_pending());
        let request = drain().remove(0);
        let id = request["buffer"].as_u64().unwrap() as u32;
        assert_eq!(take_bytes(id).unwrap(), [0, 255, 7]);
        reply_bytes(id, vec![0, 8, 251]);
        complete(&json!({"id":request["id"],"result":null}));
        assert!(
            matches!(transfer.as_mut().poll(&mut cx),std::task::Poll::Ready(Ok((_,v))) if v==[0,8,251])
        );
        assert!(take_bytes(id).is_none());
        detach();
    }

    #[test]
    fn disconnect_closes_topics_and_reconnection_uses_a_fresh_queue() {
        attach(|| {});
        let adapter = Adapter {
            host: Some(Rc::downgrade(&transport().unwrap())),
            scope: Scope::new("files"),
            local: None,
            interface: "files",
        };
        let listen = || {
            adapter
                .subscribe("progress", std::num::NonZeroUsize::MIN)
                .unwrap()
        };
        let update = |n: i32| complete(&json!({"plugin":"files","topic":"progress","value":n}));
        let first = listen();
        update(1);
        update(2);
        cancel_all();
        assert!(first.is_closed());
        assert_eq!(first.try_recv().unwrap(), 2);
        let second = listen();
        update(3);
        assert_eq!(second.try_recv().unwrap(), 3);
        assert!(first.try_recv().is_err());
        assert_eq!(adapter.diagnostics().dropped_events, 1);
        attach(|| {});
        assert!(second.is_closed());
        detach();
    }

    #[test]
    fn native_releases_do_not_cross_host_recreation() {
        attach(|| {});
        let adapter = Adapter {
            host: Some(Rc::downgrade(&transport().unwrap())),
            scope: Scope::new("views"),
            local: None,
            interface: "views",
        };
        let release = || {
            adapter
                .release_on_drop("close", vec![json!(7)], |_| panic!("stale cleanup"))
                .unwrap()
        };
        let old = release();
        assert!(old.is_armed());
        cancel_all();
        assert!(!old.is_armed());
        drop(old);
        let next = release();
        assert!(next.is_armed());
        attach(|| {});
        assert!(!next.is_armed());
        drop(next);
        assert!(drain().is_empty());
        assert!(matches!(
            adapter.release_on_drop("close", vec![], drop),
            Err(Error::Disconnected)
        ));
        detach();
    }

    #[test]
    fn replacing_the_host_disconnects_retained_adapters() {
        attach(|| {});
        let adapter = Adapter {
            host: Some(Rc::downgrade(&transport().unwrap())),
            scope: Scope::new("files"),
            local: None,
            interface: "files",
        };
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let mut pending = Box::pin(adapter.call::<Value>("pick", vec![]));
        assert!(std::future::Future::poll(pending.as_mut(), &mut cx).is_pending());
        attach(|| {});
        let stale = Box::pin(adapter.call::<Value>("pick", vec![]));
        for mut call in [pending, stale] {
            assert!(matches!(
                std::future::Future::poll(call.as_mut(), &mut cx),
                std::task::Poll::Ready(Err(Error::Disconnected))
            ));
        }
        assert!(drain().is_empty());
        detach();
    }
    #[test]
    fn recreation_drops_late_results_even_for_the_same_method() {
        attach(|| {});
        let mut previous = transport().unwrap().invoke("files", "pick", vec![], None);
        let old = drain()[0]["id"].clone();
        cancel_all();
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(matches!(
            previous.as_mut().poll(&mut cx),
            std::task::Poll::Ready(Err(Error::Disconnected))
        ));
        detach();
        attach(|| {});
        let mut current = transport().unwrap().invoke("files", "pick", vec![], None);
        let new = drain()[0]["id"].clone();
        assert_ne!(new, old);
        complete(&json!({"id":old,"result":"stale"}));
        assert!(current.as_mut().poll(&mut cx).is_pending());
        complete(&json!({"id":new,"result":"ok"}));
        assert!(matches!(current.as_mut().poll(&mut cx),std::task::Poll::Ready(Ok(s)) if s=="ok"));
        detach();
    }

    #[test]
    fn replies_are_correlated_and_cancelled_across_sessions() {
        attach(|| {});
        let t = transport().unwrap();
        let first = t.invoke("a", "call", vec![json!(1)], None);
        let second = t.invoke("b", "call", vec![], None);
        drop(t.invoke("b", "cancel", vec![], None));
        let calls = drain();
        assert_eq!(calls.len(), 2);
        complete(&json!({"id":calls[1]["id"],"result":false}));
        complete(&json!({"id":calls[0]["id"],"error":"closed"}));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let poll = |mut f: Reply<'static, Result<Value, Error>>,
                    cx: &mut std::task::Context<'_>| f.as_mut().poll(cx);
        assert!(matches!(
            poll(first, &mut cx),
            std::task::Poll::Ready(Err(Error::Rejected(_)))
        ));
        assert!(matches!(
            poll(second, &mut cx),
            std::task::Poll::Ready(Ok(Value::Bool(false)))
        ));
        let pending = t.invoke("a", "open", vec![], None);
        drop(t);
        detach();
        assert!(matches!(
            poll(pending, &mut cx),
            std::task::Poll::Ready(Err(Error::Disconnected))
        ));
    }
}

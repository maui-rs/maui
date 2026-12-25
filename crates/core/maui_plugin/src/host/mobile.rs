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
struct Queue {
    wake: fn(),
    outbound: RefCell<Vec<Value>>,
    pending: RefCell<HashMap<u64, async_channel::Sender<Result<Value, Error>>>>,
}
pub fn attach(wake: fn()) {
    HOST.with(|h| {
        h.replace(Some(Rc::new(Queue {
            wake,
            outbound: RefCell::default(),
            pending: RefCell::default(),
        })))
    });
}
pub fn cancel_all() {
    HOST.with(|h| {
        if let Some(q) = h.borrow().as_ref() {
            q.outbound.borrow_mut().clear();
            q.pending.borrow_mut().clear();
        }
    });
}
pub fn detach() {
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
    let Some(id) = message["id"].as_u64() else {
        return;
    };
    let tx = HOST.with(|h| h.borrow().as_ref()?.pending.borrow_mut().remove(&id));
    if let Some(tx) = tx {
        let _ = tx.try_send(
            if let Some(reason) = message.get("error").filter(|e| !e.is_null()) {
                Err(Error::Rejected(reason.clone()))
            } else {
                Ok(message["result"].clone())
            },
        );
    }
}
struct Ticket(u64);
impl Drop for Ticket {
    fn drop(&mut self) {
        HOST.with(|h| {
            let app = h.borrow();
            let Some(q) = app.as_ref() else {
                return;
            };
            if q.pending.borrow_mut().remove(&self.0).is_some() {
                q.outbound
                    .borrow_mut()
                    .retain(|m| m["id"].as_u64() != Some(self.0));
            }
        });
    }
}
impl Transport for Queue {
    fn invoke(
        &self,
        interface: &'static str,
        method: &'static str,
        args: Vec<Value>,
    ) -> Reply<'static, Result<Value, Error>> {
        let id = SEQUENCE.with(|c| {
            let id = c.get() + 1;
            c.set(id);
            id
        });
        let (tx, rx) = async_channel::bounded(1);
        self.pending.borrow_mut().insert(id, tx);
        self.outbound
            .borrow_mut()
            .push(json!({"id":id,"plugin":interface,"method":method,"args":args}));
        (self.wake)();
        let ticket = Ticket(id);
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
    fn replacing_the_host_disconnects_retained_adapters() {
        attach(|| {});
        let adapter = Adapter {
            host: Rc::downgrade(&transport().unwrap()),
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
        let mut previous = transport().unwrap().invoke("files", "pick", vec![]);
        let old = drain()[0]["id"].clone();
        cancel_all();
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(matches!(
            previous.as_mut().poll(&mut cx),
            std::task::Poll::Ready(Err(Error::Disconnected))
        ));
        detach();
        attach(|| {});
        let mut current = transport().unwrap().invoke("files", "pick", vec![]);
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
        let first = t.invoke("a", "call", vec![json!(1)]);
        let second = t.invoke("b", "call", vec![]);
        drop(t.invoke("b", "cancel", vec![]));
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
        let pending = t.invoke("a", "open", vec![]);
        drop(t);
        detach();
        assert!(matches!(
            poll(pending, &mut cx),
            std::task::Poll::Ready(Err(Error::Disconnected))
        ));
    }
}

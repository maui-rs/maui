//! Text clipboard operations for event-loop hosts. Each window/page owns one queue.
//! Only one request can be in flight so a paste after a copy observes the write.
use crate::{ClipboardError, ClipboardItem, ForegroundExecutor, Task};
use futures::channel::oneshot;
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::atomic::{AtomicI32, Ordering},
};

type Reply = Result<Option<String>, ClipboardError>;

struct Request {
    id: i32,
    text: Option<String>,
    reply: oneshot::Sender<Reply>,
}

#[derive(Default)]
struct Queue {
    requests: VecDeque<Request>,
    active: bool,
}

#[doc(hidden)]
#[derive(Default)]
pub struct HostClipboard(RefCell<Queue>);

impl HostClipboard {
    fn enqueue(&self, text: Option<String>) -> oneshot::Receiver<Reply> {
        // Avoid matching a late callback from a previous Activity or page.
        static NEXT: AtomicI32 = AtomicI32::new(0);
        let id = (NEXT.fetch_add(1, Ordering::Relaxed) & 0x3fff_ffff) + 1;
        let (reply, receiver) = oneshot::channel();
        self.0
            .borrow_mut()
            .requests
            .push_back(Request { id, text, reply });
        receiver
    }

    pub fn read(
        &self,
        executor: &ForegroundExecutor,
    ) -> Task<Result<Option<ClipboardItem>, ClipboardError>> {
        let reply = self.enqueue(None);
        executor.spawn(async move {
            Ok(reply
                .await
                .map_err(|_| ClipboardError::Unavailable)??
                .map(ClipboardItem::new_string))
        })
    }

    pub fn write(
        &self,
        item: ClipboardItem,
        executor: &ForegroundExecutor,
    ) -> Task<Result<(), ClipboardError>> {
        let Some(text) = item.text() else {
            return Task::ready(Err(ClipboardError::UnsupportedContent));
        };
        let reply = self.enqueue(Some(text));
        executor.spawn(async move {
            reply.await.map_err(|_| ClipboardError::Unavailable)??;
            Ok(())
        })
    }

    /// Pass the next request to the host once. A missing string requests a read.
    pub fn start<T>(&self, send: impl FnOnce(i32, Option<&str>) -> T) -> Option<T> {
        let mut queue = self.0.borrow_mut();
        if queue.active {
            return None;
        }
        while queue
            .requests
            .front()
            .is_some_and(|r| r.reply.is_canceled())
        {
            queue.requests.pop_front();
        }
        queue.active = !queue.requests.is_empty();
        let request = queue.requests.front()?;
        Some(send(request.id, request.text.as_deref()))
    }

    /// The in-flight write stays valid until the host completes or cancels it.
    pub fn with_text<T>(&self, read: impl FnOnce(&str) -> T) -> Option<T> {
        let queue = self.0.borrow();
        if !queue.active {
            return None;
        }
        Some(read(queue.requests.front()?.text.as_deref()?))
    }

    /// Status codes shared by the Android, HarmonyOS and Mini Program hosts.
    pub fn complete(&self, id: i32, status: i32, text: Option<String>) {
        let result = match status {
            0 => Ok(text),
            1 => Err(ClipboardError::Unavailable),
            2 => Err(ClipboardError::Denied("system policy".into())),
            3 => Err(ClipboardError::UnsupportedContent),
            _ => Err(ClipboardError::Failed),
        };
        self.finish(id, result)
    }

    fn finish(&self, id: i32, result: Reply) {
        let mut queue = self.0.borrow_mut();
        if queue.active && queue.requests.front().is_some_and(|r| r.id == id) {
            let request = queue.requests.pop_front().unwrap();
            queue.active = false;
            drop(queue);
            let _ = request.reply.send(result);
        }
    }

    pub fn cancel_all(&self) {
        self.0.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;

    #[test]
    fn host_replies_are_ordered_and_bound_to_the_original_page() {
        let clipboard = HostClipboard::default();
        let write = clipboard.enqueue(Some("你好🦀".into()));
        let read = clipboard.enqueue(None);
        let first = clipboard
            .start(|id, text| {
                assert_eq!(text, Some("你好🦀"));
                id
            })
            .unwrap();
        assert!(clipboard.start(|_, _| ()).is_none());
        clipboard.finish(first, Err(ClipboardError::Denied("user".into())));
        assert!(matches!(
            block_on(write),
            Ok(Err(ClipboardError::Denied(_)))
        ));
        let id = clipboard
            .start(|id, text| {
                assert!(text.is_none());
                id
            })
            .unwrap();
        clipboard.finish(first, Ok(None));
        clipboard.finish(id, Ok(Some("hello".into())));
        assert_eq!(block_on(read).unwrap().unwrap().as_deref(), Some("hello"));
        let stale = clipboard.enqueue(None);
        let id = clipboard.start(|id, _| id).unwrap();
        clipboard.cancel_all();
        assert!(block_on(stale).is_err());
        let next = clipboard.enqueue(None);
        let fresh = clipboard.start(|id, _| id).unwrap();
        clipboard.finish(id, Ok(Some("old".into())));
        clipboard.finish(fresh, Ok(None));
        assert_eq!(block_on(next).unwrap().unwrap(), None);
    }
}

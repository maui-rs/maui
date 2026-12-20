//! A page owns its network requests. Only control messages use the page's JSON queue.
//! The host copies a response directly into the destination Wasm allocation.
use anyhow::{Result, anyhow, ensure};
use futures::{channel::oneshot, future::BoxFuture};
use maui::http_client::{AsyncBody, HttpClient, HttpRequest, Response};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

type Reply = Result<Response<AsyncBody>>;

#[derive(Default)]
struct Queue {
    next: u32,
    active: HashMap<u32, (u64, oneshot::Sender<Reply>)>,
    commands: Vec<Value>,
    closed: bool,
}

#[derive(Default, Clone)]
pub(crate) struct Downloads(Arc<Mutex<Queue>>);

struct Ticket {
    queue: Arc<Mutex<Queue>>,
    id: u32,
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut queue = self.queue.lock().unwrap();
        if queue.active.remove(&self.id).is_some() {
            queue.commands.push(json!({"cancel":self.id}));
        }
    }
}

impl HttpClient for Downloads {
    fn get(&self, request: HttpRequest) -> BoxFuture<'static, Reply> {
        let downloads = self.clone();
        Box::pin(async move {
            let (send, recv) = oneshot::channel();
            let _ticket = {
                let mut queue = downloads.0.lock().unwrap();
                ensure!(!queue.closed, "page unloaded");
                let id = queue
                    .next
                    .checked_add(1)
                    .ok_or_else(|| anyhow!("too many downloads"))?;
                queue.next = id;
                queue.active.insert(id, (request.max_bytes, send));
                queue.commands.push(json!({
                    "id":id, "url":request.url.as_str(),
                    "timeout":request.timeout.as_millis().clamp(1, i32::MAX as u128) as u32,
                    "limit":request.max_bytes,
                }));
                Ticket {
                    queue: downloads.0.clone(),
                    id,
                }
            };
            recv.await.map_err(|_| anyhow!("page unloaded"))?
        })
    }
}

impl Downloads {
    pub(crate) fn commands(&self) -> Vec<Value> {
        std::mem::take(&mut self.0.lock().unwrap().commands)
    }

    pub(crate) fn accepts(&self, id: u32, len: usize) -> bool {
        self.0
            .lock()
            .unwrap()
            .active
            .get(&id)
            .is_some_and(|(limit, _)| len as u64 <= *limit)
    }

    pub(crate) fn finish(&self, id: u32, result: Result<(u32, Vec<u8>)>) {
        let pending = self.0.lock().unwrap().active.remove(&id);
        if let Some((limit, send)) = pending {
            let response = result.and_then(|(status, bytes)| {
                ensure!(bytes.len() as u64 <= limit, "response too large");
                Ok(Response::builder()
                    .status(u16::try_from(status)?)
                    .header("content-length", bytes.len())
                    .body(AsyncBody::from_bytes(bytes))?)
            });
            let _ = send.send(response);
        }
    }

    pub(crate) fn close(&self) {
        let pending = {
            let mut queue = self.0.lock().unwrap();
            queue.closed = true;
            queue.commands.clear();
            std::mem::take(&mut queue.active)
        };
        drop(pending);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{AsyncReadExt as _, FutureExt as _, executor::block_on};

    #[test]
    fn reply_limit_cancellation_and_page_shutdown() {
        let downloads = Downloads::default();
        let request = HttpRequest::new("https://example.com/photo.png").unwrap();
        let mut first = downloads.get(request.clone());
        let mut second = downloads.get(request.clone());
        assert!(first.as_mut().now_or_never().is_none());
        assert!(second.as_mut().now_or_never().is_none());
        let commands = downloads.commands();
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0]["timeout"], 60_000);
        assert!(!downloads.accepts(1, request.max_bytes as usize + 1));
        drop(second);
        assert_eq!(downloads.commands(), [json!({"cancel":2})]);
        assert!(!downloads.accepts(2, 1));
        downloads.finish(2, Ok((200, vec![0])));
        downloads.finish(1, Ok((200, vec![0, 255, 3])));
        let mut response = block_on(first).unwrap();
        let mut bytes = vec![];
        block_on(response.body_mut().read_to_end(&mut bytes)).unwrap();
        assert_eq!(bytes, [0, 255, 3]);
        let mut pending = downloads.get(request.clone());
        assert!(pending.as_mut().now_or_never().is_none());
        downloads.close();
        assert!(block_on(pending).is_err());
        assert!(block_on(downloads.get(request)).is_err());
        assert!(downloads.commands().is_empty());
    }
}

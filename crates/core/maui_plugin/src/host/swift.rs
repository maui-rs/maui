//! A Swift plugin copies the request before returning and calls its completion
//! with a UTF-8 JSON value or an error. Completion can run on any thread.
use super::*;
use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
pub type Completion = unsafe extern "C" fn(u64, *const c_char, *const c_char);
pub type Entry = unsafe extern "C" fn(u64, *const c_char, Completion);
type Pending = HashMap<u64, async_channel::Sender<Result<Value, Error>>>;
static PENDING: LazyLock<Mutex<Pending>> = LazyLock::new(Mutex::default);
struct Ticket(u64);
impl Ticket {
    fn remove(&self) -> Option<async_channel::Sender<Result<Value, Error>>> {
        PENDING
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0)
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        self.remove();
    }
}
unsafe extern "C" fn finish(id: u64, result: *const c_char, error: *const c_char) {
    let Some(tx) = Ticket(id).remove() else {
        return;
    };
    let value = if !error.is_null() {
        // SAFETY: the callback contract requires a live NUL-terminated error string.
        Err(Error::Rejected(Value::String(
            unsafe { CStr::from_ptr(error) }
                .to_string_lossy()
                .into_owned(),
        )))
    } else if result.is_null() {
        Ok(Value::Null)
    } else {
        // SAFETY: copy the Swift string before returning to the caller.
        serde_json::from_slice(unsafe { CStr::from_ptr(result) }.to_bytes())
            .map_err(Error::InvalidReply)
    };
    let _ = tx.try_send(value);
}
/// Run an asynchronous Swift operation without holding a Rust pointer in Swift.
///
/// # Safety
/// The entry must copy the request synchronously, must not unwind, and must
/// provide valid C strings (or null) for the duration of each completion.
pub unsafe fn invoke(entry: Entry, request: Value) -> Reply<'static, Result<Value, Error>> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let ticket = Ticket(id);
    let request = CString::new(request.to_string()).expect("JSON escapes NUL");
    let (tx, rx) = async_channel::bounded(1);
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, tx);
    // SAFETY: the caller guarantees the entry contract above.
    unsafe { entry(id, request.as_ptr(), finish) };
    Box::pin(async move {
        let _ticket = ticket;
        rx.recv().await.map_err(|_| Error::Disconnected)?
    })
}

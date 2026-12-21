//! A worker receives an id, never a pointer to caller-owned memory. A failed
//! start and a successful claim race for the same one-shot job.
use maui::{WorkerJob, WorkerMode};
use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex, TryLockError,
        atomic::{AtomicU32, Ordering},
    },
};
use wasm_bindgen::prelude::*;

static JOBS: LazyLock<Mutex<HashMap<u32, WorkerJob>>> = LazyLock::new(Default::default);
static NEXT: AtomicU32 = AtomicU32::new(1);

fn jobs() -> std::sync::MutexGuard<'static, HashMap<u32, WorkerJob>> {
    loop {
        match JOBS.try_lock() {
            Ok(guard) => return guard,
            Err(TryLockError::Poisoned(e)) => return e.into_inner(),
            Err(TryLockError::WouldBlock) => std::hint::spin_loop(),
        }
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(thread_local_v2, js_namespace = ["import", "meta"], js_name = url)]
    static MODULE_URL: String;
}

#[wasm_bindgen(module = "/src/worker.js")]
extern "C" {
    #[wasm_bindgen(js_name = startWorker)]
    fn start(url: &str, module: JsValue, memory: JsValue, name: &str, id: u32, complete: JsValue);
}

/// Launch a blocking job from the browser event loop.
pub fn launch(name: String, job: WorkerJob) {
    let id = {
        let mut pending = jobs();
        let id = loop {
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            if !pending.contains_key(&next) {
                break next;
            }
        };
        pending.insert(id, job);
        id
    };
    // Keep startup in a JS promise. Parking a separate Rust future for every
    // Worker would leave extra waitAsync calls alive when the page is suspended.
    let complete = Closure::once_into_js(move |error: JsValue| {
        if !error.is_null() {
            log::warn!("MAUI worker {id} failed to start: {error:?}");
            let job = jobs().remove(&id);
            if let Some(job) = job {
                job(WorkerMode::Cooperative);
            }
        }
    });
    MODULE_URL.with(|url| {
        start(
            url,
            wasm_bindgen::module(),
            wasm_bindgen::memory(),
            &name,
            id,
            complete,
        );
    });
}

/// Only the initialized worker can consume the job. Never block the UI thread.
#[wasm_bindgen]
pub fn maui_worker_entry(id: u32) {
    if web_sys::window().is_some() {
        return;
    }
    let job = jobs().remove(&id);
    if let Some(job) = job {
        job(WorkerMode::Dedicated);
    }
}

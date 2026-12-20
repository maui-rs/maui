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
    #[wasm_bindgen(catch, js_name = startWorker)]
    async fn start(
        url: &str,
        module: JsValue,
        memory: JsValue,
        name: &str,
        id: u32,
    ) -> Result<JsValue, JsValue>;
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
    wasm_bindgen_futures::spawn_local(async move {
        let url = MODULE_URL.with(Clone::clone);
        if let Err(error) = start(
            &url,
            wasm_bindgen::module(),
            wasm_bindgen::memory(),
            &name,
            id,
        )
        .await
        {
            log::warn!("MAUI worker {name} failed to start: {error:?}");
            let job = jobs().remove(&id);
            if let Some(job) = job {
                job(WorkerMode::Cooperative);
            }
        }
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

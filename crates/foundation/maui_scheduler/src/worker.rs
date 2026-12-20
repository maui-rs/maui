//! Execution policy shared by native thread pools and browser workers.
use crate::queue::PriorityQueueReceiver;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

/// Only a dedicated execution context may block on a receiver.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerMode {
    Dedicated,
    Cooperative,
}

/// A launcher must invoke this exactly once, including on asynchronous startup failure.
pub type WorkerJob = Box<dyn FnOnce(WorkerMode) + Send + 'static>;

/// The default launcher for native platforms and single-threaded Wasm hosts.
pub fn spawn_native_worker(name: String, job: WorkerJob) {
    #[cfg(not(target_family = "wasm"))]
    std::thread::Builder::new()
        .name(name)
        .spawn(move || job(WorkerMode::Dedicated))
        .expect("failed to start worker");
    #[cfg(target_family = "wasm")]
    {
        let _ = name;
        job(WorkerMode::Cooperative);
    }
}

/// Share a priority queue between workers. If none can start, the last
/// launcher hands pending work back to the host without blocking its UI.
pub fn start_workers<T: Send + 'static>(
    receiver: PriorityQueueReceiver<T>,
    count: usize,
    mut start: impl FnMut(usize, WorkerJob),
    run: impl Fn(T) + Send + Sync + 'static,
    unavailable: impl Fn(PriorityQueueReceiver<T>) + Send + Sync + 'static,
) {
    if count == 0 {
        unavailable(receiver);
        return;
    }
    let live = Arc::new(AtomicUsize::new(count));
    let run = Arc::new(run);
    let unavailable = Arc::new(unavailable);
    for index in 0..count {
        let (mut rx, live, run, unavailable) = (
            receiver.clone(),
            live.clone(),
            run.clone(),
            unavailable.clone(),
        );
        start(
            index,
            Box::new(move |mode| {
                if mode == WorkerMode::Dedicated {
                    while let Ok(item) = rx.pop() {
                        run(item);
                    }
                } else if live.fetch_sub(1, Ordering::AcqRel) == 1 {
                    unavailable(rx);
                }
            }),
        );
    }
}

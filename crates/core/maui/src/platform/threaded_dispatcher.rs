use crate::{PlatformDispatcher, Priority, RunnableVariant, ThreadPriority, profiler};
use maui_scheduler::ThreadedExecutor;
use std::time::Duration;

/// A native dispatcher whose UI queue is driven by the embedding event loop.
pub struct ThreadedDispatcher(ThreadedExecutor);

impl Default for ThreadedDispatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl ThreadedDispatcher {
    /// Use the calling thread as the foreground thread.
    pub fn new() -> Self {
        Self(ThreadedExecutor::new(|runnable| {
            profiler::update_running_task(
                runnable.metadata().spawned,
                runnable.metadata().location,
            );
            runnable.run();
            profiler::save_task_timing();
        }))
    }
}

impl std::ops::Deref for ThreadedDispatcher {
    type Target = ThreadedExecutor;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl PlatformDispatcher for ThreadedDispatcher {
    fn is_main_thread(&self) -> bool {
        self.0.is_main_thread()
    }
    fn dispatch(&self, runnable: RunnableVariant, priority: Priority) {
        self.0.background().dispatch(runnable, priority);
    }
    #[cfg(not(target_family = "wasm"))]
    fn dispatch_blocking(&self, runnable: RunnableVariant) {
        self.0
            .background()
            .dispatch_blocking(runnable, super::run_blocking);
    }
    fn dispatch_on_main_thread(&self, runnable: RunnableVariant, priority: Priority) {
        self.0.dispatch_on_main_thread(runnable, priority);
    }
    fn dispatch_after(&self, duration: Duration, runnable: RunnableVariant) {
        self.0.background().dispatch_after(duration, runnable)
    }
    fn spawn_worker(&self, name: String, _priority: ThreadPriority, job: crate::WorkerJob) {
        maui_scheduler::spawn_native_worker(name, job);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::{future::Future, sync::Arc, thread};

    use super::*;
    use crate::ForegroundExecutor;

    #[test]
    fn spawn_blocking_tracks_work_until_completion_even_after_cancellation() {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let foreground = ForegroundExecutor::new(dispatcher.clone());
        let background = foreground.background_executor();
        let (started, wait_started) = std::sync::mpsc::channel();
        let (release, wait_release) = std::sync::mpsc::channel();
        let (done, wait_done) = std::sync::mpsc::channel();
        let timeout = Duration::from_secs(5);
        let task = background.spawn_blocking(move || {
            started.send(()).unwrap();
            wait_release.recv_timeout(timeout).unwrap();
            done.send(42).unwrap();
        });
        wait_started.recv_timeout(timeout).unwrap();
        drop(task);
        assert!(!dispatcher.is_idle());
        background
            .spawn(async move { release.send(()).unwrap() })
            .detach();
        dispatcher.run_until_idle();
        assert_eq!(wait_done.try_recv().unwrap(), 42);
        assert!(dispatcher.is_idle());
    }

    #[test]
    fn is_idle_tracks_queued_work_but_ignores_undue_timers() {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let foreground = ForegroundExecutor::new(dispatcher.clone());
        assert!(dispatcher.is_idle());

        foreground.spawn(async {}).detach();
        assert!(!dispatcher.is_idle());
        dispatcher.run_until_idle();
        assert!(dispatcher.is_idle());

        let background = foreground.background_executor();
        let timer = background.timer(Duration::from_secs(60));
        assert!(
            dispatcher.is_idle(),
            "a timer that is not due yet should not count as pending work"
        );
        drop(timer);
        dispatcher.cancel_pending_timers();
        dispatcher.run_until_idle();
        assert!(dispatcher.is_idle());
    }

    #[test]
    fn run_ready_main_tasks_does_not_wait_for_background_handoffs() {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let foreground = ForegroundExecutor::new(dispatcher.clone());
        let background = foreground.background_executor();

        let (sender, receiver) = futures::channel::oneshot::channel();
        // The background task hands off only once the test releases it, so the
        // handoff is still pending while `run_ready_main_tasks` runs.
        let (release, released) = std::sync::mpsc::channel::<()>();
        background
            .spawn(async move {
                released.recv().ok();
                sender.send(()).ok();
            })
            .detach();

        let completed = Arc::new(AtomicBool::new(false));
        foreground
            .spawn({
                let completed = completed.clone();
                async move {
                    receiver.await.ok();
                    completed.store(true, Ordering::SeqCst);
                }
            })
            .detach();

        assert!(dispatcher.run_ready_main_tasks());
        assert!(!completed.load(Ordering::SeqCst));

        release.send(()).unwrap();
        dispatcher.run_until_idle();
        assert!(completed.load(Ordering::SeqCst));
    }

    #[test]
    fn run_until_idle_completes_background_to_main_handoffs() {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let foreground = ForegroundExecutor::new(dispatcher.clone());
        let background = foreground.background_executor();

        let (sender, receiver) = futures::channel::oneshot::channel();
        // The background task hands off only once the foreground task is
        // waiting for it, so `run_until_idle` has to wait for the handoff.
        let (release, released) = std::sync::mpsc::channel::<()>();
        background
            .spawn(async move {
                released.recv().ok();
                sender.send(()).ok();
            })
            .detach();

        let completed = Arc::new(AtomicBool::new(false));
        foreground
            .spawn({
                let completed = completed.clone();
                async move {
                    release.send(()).ok();
                    receiver.await.ok();
                    completed.store(true, Ordering::SeqCst);
                }
            })
            .detach();

        dispatcher.run_until_idle();
        assert!(completed.load(Ordering::SeqCst));
    }

    #[test]
    fn run_until_waits_for_untracked_external_wakes() {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let foreground = ForegroundExecutor::new(dispatcher.clone());
        let (sender, receiver) = futures::channel::oneshot::channel();
        // The external thread wakes the task only once it is waiting, so
        // `run_until` has to wait for a wake it doesn't track.
        let (release, released) = std::sync::mpsc::channel::<()>();
        let sender_thread = thread::spawn(move || {
            released.recv().ok();
            sender
                .send(())
                .expect("foreground receiver should remain alive");
        });

        let completed = Arc::new(AtomicBool::new(false));
        foreground
            .spawn({
                let completed = completed.clone();
                async move {
                    release.send(()).ok();
                    receiver
                        .await
                        .expect("external sender should deliver its wake");
                    completed.store(true, Ordering::SeqCst);
                }
            })
            .detach();

        dispatcher.run_until(|| completed.load(Ordering::SeqCst).then_some(()));
        sender_thread.join().expect("sender thread should finish");
        assert!(completed.load(Ordering::SeqCst));
    }

    #[test]
    fn run_until_returns_at_readiness_despite_requeuing_main_work() {
        const REQUEUE_LIMIT: usize = 10_000;

        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let foreground = ForegroundExecutor::new(dispatcher.clone());

        // Mirrors main-thread work that yields and immediately re-queues
        // itself (e.g. an idle-time sweep): the main queue never drains until
        // such work finishes every iteration, so readiness must be observed
        // between runnables rather than only at quiescence.
        let iterations = Arc::new(AtomicUsize::new(0));
        foreground
            .spawn({
                let iterations = iterations.clone();
                async move {
                    for _ in 0..REQUEUE_LIMIT {
                        iterations.fetch_add(1, Ordering::SeqCst);
                        yield_once().await;
                    }
                }
            })
            .detach();

        let completed = Arc::new(AtomicBool::new(false));
        foreground
            .spawn({
                let completed = completed.clone();
                async move {
                    completed.store(true, Ordering::SeqCst);
                }
            })
            .detach();

        dispatcher.run_until(|| completed.load(Ordering::SeqCst).then_some(()));
        assert!(
            iterations.load(Ordering::SeqCst) < REQUEUE_LIMIT,
            "run_until should return at readiness instead of draining re-queued main work"
        );
    }

    /// Completes after one re-schedule: the poll returns `Pending` and wakes
    /// immediately, so the runnable re-enters the main queue.
    fn yield_once() -> impl Future<Output = ()> {
        let mut yielded = false;
        std::future::poll_fn(move |poll_context| {
            if yielded {
                std::task::Poll::Ready(())
            } else {
                yielded = true;
                poll_context.waker().wake_by_ref();
                std::task::Poll::Pending
            }
        })
    }

    #[test]
    fn run_ready_main_tasks_advances_requeuing_work_one_batch_per_call() {
        const REQUEUE_LIMIT: usize = 10_000;

        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let foreground = ForegroundExecutor::new(dispatcher.clone());

        let iterations = Arc::new(AtomicUsize::new(0));
        foreground
            .spawn({
                let iterations = iterations.clone();
                async move {
                    for _ in 0..REQUEUE_LIMIT {
                        iterations.fetch_add(1, Ordering::SeqCst);
                        yield_once().await;
                    }
                }
            })
            .detach();

        assert!(dispatcher.run_ready_main_tasks());
        assert_eq!(iterations.load(Ordering::SeqCst), 1);
        assert!(dispatcher.run_ready_main_tasks());
        assert_eq!(iterations.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn timers_fire_in_real_time() {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let background = ForegroundExecutor::new(dispatcher).background_executor();

        let (fired, fired_receiver) = std::sync::mpsc::channel();
        let timer = background.timer(Duration::from_millis(10));
        background
            .spawn(async move {
                timer.await;
                fired.send(()).ok();
            })
            .detach();

        fired_receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("the timer should fire");
    }

    #[test]
    fn cancel_pending_timers_wakes_waiters_without_waiting_for_deadline() {
        let dispatcher = Arc::new(ThreadedDispatcher::new());
        let background = ForegroundExecutor::new(dispatcher.clone()).background_executor();

        let fired = Arc::new(AtomicBool::new(false));
        let timer = background.timer(Duration::from_secs(10));
        background
            .spawn({
                let fired = fired.clone();
                async move {
                    timer.await;
                    fired.store(true, Ordering::SeqCst);
                }
            })
            .detach();

        dispatcher.run_until_idle();
        assert_eq!(dispatcher.cancel_pending_timers(), 1);
        dispatcher.run_until_idle();

        assert!(fired.load(Ordering::SeqCst));
        assert_eq!(dispatcher.cancel_pending_timers(), 0);
    }
}

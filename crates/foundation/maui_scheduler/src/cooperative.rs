//! Bounded scheduling for hosts that drive execution from a page or frame callback.
use crate::{
    Instant, Priority,
    deadline::TimerQueueState,
    queue::{PriorityQueueReceiver, PriorityQueueSender},
};
use parking_lot::Mutex;
use std::time::Duration;

pub struct CooperativeQueue<T> {
    sender: PriorityQueueSender<T>,
    ready: Mutex<PriorityQueueReceiver<T>>,
    timers: Mutex<TimerQueueState<T>>,
}
impl<T> Default for CooperativeQueue<T> {
    fn default() -> Self {
        let (sender, ready) = PriorityQueueReceiver::new();
        Self {
            sender,
            ready: Mutex::new(ready),
            timers: Mutex::default(),
        }
    }
}
impl<T> CooperativeQueue<T> {
    /// Cooperative hosts cannot promise real-time execution.
    pub fn push(&self, priority: Priority, item: T) {
        let p = match priority {
            Priority::RealtimeAudio => Priority::High,
            p => p,
        };
        let _ = self.sender.send(p, item);
    }
    pub fn at(&self, due: Instant, item: T) {
        self.timers.lock().push(due, item)
    }
    pub fn wake_in(&self, now: Instant) -> Option<Duration> {
        if !self.ready.lock().is_empty() {
            return Some(Duration::ZERO);
        }
        self.timers
            .lock()
            .heap
            .peek()
            .map(|e| e.due.saturating_duration_since(now))
    }
    /// Never hold the receiver or timer lock while polling user code.
    pub fn pump(&self, now: Instant, budget: usize, mut run: impl FnMut(T)) {
        {
            let mut timers = self.timers.lock();
            for _ in 0..budget {
                if !timers.heap.peek().is_some_and(|e| e.due <= now) {
                    break;
                }
                let item = timers.heap.pop().unwrap().runnable;
                self.push(Priority::default(), item);
            }
        }
        for _ in 0..budget {
            let Ok(Some(item)) = self.ready.lock().try_pop() else {
                break;
            };
            run(item);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equal_deadlines_are_fifo_and_reentrant_tasks_yield() {
        let q = CooperativeQueue::default();
        let now = Instant::now();
        let due = now + Duration::from_millis(25);
        q.at(due, 1);
        q.at(due, 2);
        assert_eq!(q.wake_in(now), Some(Duration::from_millis(25)));
        let mut seen = Vec::new();
        q.pump(due, 2, |value| {
            seen.push(value);
            q.push(Priority::Medium, value + 2)
        });
        assert_eq!(seen, [1, 2]);
        assert_eq!(q.wake_in(due), Some(Duration::ZERO));
        q.pump(due, 2, |v| seen.push(v));
        assert_eq!(seen, [1, 2, 3, 4]);
        assert_eq!(q.wake_in(due), None);
    }
}

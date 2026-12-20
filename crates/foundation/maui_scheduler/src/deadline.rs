//! Stable ordering for both threaded and event-loop timers.
use crate::Instant;
use std::collections::BinaryHeap;

pub(crate) struct TimerQueueState<T> {
    pub heap: BinaryHeap<TimerEntry<T>>,
    next_seq: u64,
    pub closed: bool,
}

pub(crate) struct TimerEntry<T> {
    pub due: Instant,
    seq: u64,
    pub runnable: T,
}

impl<T> PartialEq for TimerEntry<T> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl<T> Eq for TimerEntry<T> {}

impl<T> PartialOrd for TimerEntry<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl<T> Ord for TimerEntry<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Reversed so that the entry with the earliest due time (breaking ties
        // by insertion order) is at the top of the max-heap.
        let Self {
            due,
            seq,
            runnable: _,
        } = self;
        other.due.cmp(due).then_with(|| other.seq.cmp(seq))
    }
}

impl<T> Default for TimerQueueState<T> {
    fn default() -> Self {
        Self {
            heap: BinaryHeap::new(),
            next_seq: 0,
            closed: false,
        }
    }
}
impl<T> TimerQueueState<T> {
    pub(crate) fn push(&mut self, due: Instant, runnable: T) {
        let seq = self.next_seq;
        self.next_seq = self.next_seq.wrapping_add(1);
        self.heap.push(TimerEntry { due, seq, runnable });
    }
}

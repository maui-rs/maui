use std::time::Duration;

use maui_scheduler::Instant;

/// One action handler invocation recorded in the foreground journal.
#[derive(Copy, Clone)]
pub struct ActionTiming {
    /// The action's registered name.
    pub name: &'static str,
    /// When this handler started running.
    pub start: Instant,
    /// When this handler returned.
    pub end: Instant,
}

impl core::fmt::Debug for ActionTiming {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionTiming")
            .field("name", &self.name)
            .field("duration", &self.duration())
            .finish()
    }
}

impl ActionTiming {
    /// Elapsed time including any nested handlers.
    pub fn duration(&self) -> Duration {
        self.end.saturating_duration_since(self.start)
    }
}

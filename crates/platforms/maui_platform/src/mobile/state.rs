//! Host state that outlives individual bridge messages and frame requests.
use std::cell::{Cell, RefCell};

#[derive(Default)]
pub(super) struct WindowTitle {
    current: RefCell<String>,
    pending: Cell<bool>,
}

impl WindowTitle {
    pub(super) fn set(&self, title: &str) {
        title.clone_into(&mut self.current.borrow_mut());
        self.pending.set(true);
    }

    pub(super) fn get(&self) -> String {
        self.current.borrow().clone()
    }

    pub(super) fn take_update(&self) -> Option<String> {
        self.pending.replace(false).then(|| self.get())
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct FrameChanges {
    pub(super) resized: bool,
    pub(super) redraw: bool,
}

impl FrameChanges {
    pub(super) fn request(pending: &Cell<Self>, resized: bool) {
        pending.set(Self {
            resized: resized || pending.get().resized,
            redraw: true,
        });
    }
}

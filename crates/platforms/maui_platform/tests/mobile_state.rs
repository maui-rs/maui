//! Exercise the mobile host's state transitions without a native surface.
#[path = "../src/mobile/state.rs"]
mod state;

use state::{FrameChanges, WindowTitle};
use std::cell::Cell;

#[test]
fn reading_the_title_survives_host_polling() {
    let title = WindowTitle::default();
    assert_eq!(title.take_update(), None);
    title.set("Initial");
    assert_eq!(title.get(), "Initial");
    assert_eq!(title.take_update().as_deref(), Some("Initial"));
    assert_eq!(title.get(), "Initial");
    title.set("Editing");
    title.set("Saved");
    assert_eq!(title.take_update().as_deref(), Some("Saved"));
    assert_eq!(title.take_update(), None);
    assert_eq!(title.get(), "Saved");
    title.set("");
    assert_eq!(title.take_update().as_deref(), Some(""));
}

#[test]
fn only_a_metrics_change_dispatches_a_resize() {
    let pending = Cell::new(FrameChanges::default());
    FrameChanges::request(&pending, true);
    FrameChanges::request(&pending, false);
    let first = pending.take();
    assert!(first.resized && first.redraw);
    FrameChanges::request(&pending, false);
    let focus = pending.take();
    assert!(focus.redraw && !focus.resized);
    let retry = pending.take();
    assert!(!retry.resized && !retry.redraw);
}

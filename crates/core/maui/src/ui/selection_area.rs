//! Selection across ordinary and styled text in a subtree.
use super::{EditMenu, EditMenuItem, EditMenuLabels};
use crate::{
    AnyElement, App, ClipboardItem, ElementId, Hsla, MouseButton, Pixels, Point, SharedString,
    StyledText, TextLayout, TextRun, TouchPhase, Window, div, prelude::*, px,
};
use std::{cell::RefCell, ops::Range, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;

type Changed = Box<dyn Fn(&str, &mut App)>;

/// Wrap a subtree to select and copy its text in layout order. Separate text
/// elements are joined by a newline. Nested areas own their own selections.
#[derive(crate::IntoElement)]
pub struct SelectionArea {
    id: ElementId,
    children: Vec<AnyElement>,
    highlight: Hsla,
    change: Option<Changed>,
    labels: EditMenuLabels,
    menu: Option<EditMenu>,
}

impl crate::ParentElement for SelectionArea {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(children)
    }
}

impl SelectionArea {
    /// Begin an empty area with a selection background.
    pub fn new(id: impl Into<ElementId>, highlight: Hsla) -> Self {
        Self {
            id: id.into(),
            children: vec![],
            highlight,
            change: None,
            labels: EditMenuLabels::ENGLISH,
            menu: None,
        }
    }
    /// Add a plain paragraph.
    pub fn text(self, text: impl Into<SharedString>) -> Self {
        self.child(text.into())
    }
    /// Add a paragraph with custom styling.
    pub fn block<E: IntoElement>(
        self,
        text: impl Into<SharedString>,
        wrap: impl FnOnce(StyledText) -> E,
    ) -> Self {
        self.child(wrap(StyledText::new(text.into())))
    }
    /// Observe changes to the selected text.
    pub fn on_change(mut self, change: impl Fn(&str, &mut App) + 'static) -> Self {
        self.change = Some(Box::new(change));
        self
    }
    /// Supply labels for the long-press menu.
    pub fn edit_labels(mut self, labels: EditMenuLabels) -> Self {
        self.labels = labels;
        self
    }
    /// Style the selection toolbar while retaining the built-in copy action.
    pub fn edit_menu(
        mut self,
        build: impl FnOnce(Vec<EditMenuItem>) -> AnyElement + 'static,
    ) -> Self {
        self.menu = Some(Box::new(build));
        self
    }
}
#[derive(Default)]
struct Selection {
    contents: Rc<str>,
    range: Range<usize>,
    anchor: Option<Range<usize>>,
    menu: Option<Point<Pixels>>,
}

#[derive(Default)]
struct Blocks {
    text: String,
    lines: Vec<(usize, TextLayout)>,
}
impl Blocks {
    fn locate(&self, p: Point<Pixels>) -> usize {
        let mut nearest = None;
        for (start, line) in &self.lines {
            let Some(bounds) = line.placed_bounds() else {
                continue;
            };
            let dx = (bounds.left() - p.x).max(p.x - bounds.right()).max(px(0.));
            let dy = (bounds.top() - p.y).max(p.y - bounds.bottom()).max(px(0.));
            let distance = dy * 2. + dx;
            if nearest.is_none_or(|(best, _)| distance < best) {
                let index = line.index_for_position(p).unwrap_or_else(|i| i);
                nearest = Some((distance, start + index));
                if distance == px(0.) {
                    break;
                }
            }
        }
        let mut at = nearest.map_or(0, |(_, i)| i).min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1
        }
        at
    }
}

#[derive(Clone)]
struct Collector {
    blocks: Rc<RefCell<Blocks>>,
    highlight: Hsla,
    selection: Range<usize>,
    previous: Rc<str>,
}
impl PartialEq for Collector {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.blocks, &other.blocks)
    }
}

// Collect from the shared layout entry point, preserving existing font,
// foreground and decoration runs when highlighting a subrange.
pub(crate) fn collect_text(
    w: &Window,
    layout: &TextLayout,
    text: &str,
    runs: &mut Option<Vec<TextRun>>,
) {
    let Some(area) = w.inherited::<Collector>() else {
        return;
    };
    if w.is_inert() {
        return;
    }
    let mut blocks = area.blocks.borrow_mut();
    if !blocks.lines.is_empty() {
        blocks.text.push('\n')
    }
    let start = blocks.text.len();
    blocks.lines.push((start, layout.clone()));
    blocks.text.push_str(text);
    let end = blocks.text.len();
    let span = area.selection.start.max(start)..area.selection.end.min(end);
    if span.is_empty() || area.previous.get(start..end) != Some(text) {
        return;
    }
    let original = runs
        .take()
        .unwrap_or_else(|| vec![w.text_style().to_run(text.len())]);
    let mut split = Vec::with_capacity(original.len() + 2);
    let mut at = start;
    for run in original {
        let next = at + run.len;
        for stop in [span.start.min(next), span.end.min(next), next] {
            if stop <= at {
                continue;
            }
            let mut piece = run.clone();
            piece.len = stop - at;
            if span.contains(&at) {
                piece.background_color = Some(area.highlight)
            }
            split.push(piece);
            at = stop;
        }
    }
    *runs = Some(split);
}

enum Action {
    Start(Point<Pixels>, bool),
    Extend(Point<Pixels>, bool),
    EndTouch(Point<Pixels>),
    SelectAll,
    Cancel,
}

impl RenderOnce for SelectionArea {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = w.use_keyed_state((self.id.clone(), "selection"), cx, |_, _| {
            Selection::default()
        });
        let focus = w
            .use_keyed_state((self.id.clone(), "focus"), cx, |_, cx| {
                cx.focus_handle().tab_stop(true)
            })
            .read(cx)
            .clone();
        let blocks = Rc::new(RefCell::new(Blocks::default()));
        let selected = state.read(cx);
        let menu_position = selected.menu;
        let collector = Collector {
            blocks: blocks.clone(),
            highlight: self.highlight,
            selection: selected.range.clone(),
            previous: selected.contents.clone(),
        };
        let current = state.clone();
        let data = blocks.clone();
        let update = Rc::new(move |action: Action, cx: &mut App| {
            current.update(cx, |s, cx| {
                let data = data.borrow();
                let old = s.range.clone();
                let old_menu = s.menu.take();
                let changed = s.contents.as_ref() != data.text;
                if changed {
                    *s = Selection {
                        contents: Rc::from(data.text.as_str()),
                        ..Default::default()
                    };
                }
                match action {
                    Action::Start(p, word) => {
                        let i = data.locate(p);
                        let span = if word {
                            data.text
                                .split_word_bound_indices()
                                .find(|(a, part)| *a <= i && i < *a + part.len())
                                .map_or(i..i, |(a, part)| a..a + part.len())
                        } else {
                            i..i
                        };
                        s.anchor = Some(span.clone());
                        s.range = span;
                    }
                    Action::Extend(..) if changed => {}
                    Action::Extend(p, done) => {
                        let Some(anchor) = &s.anchor else {
                            s.menu = old_menu;
                            return;
                        };
                        let i = data.locate(p);
                        s.range = anchor.start.min(i)..anchor.end.max(i);
                        if done {
                            s.anchor = None
                        }
                    }
                    Action::EndTouch(p) => {
                        s.anchor = None;
                        if !s.range.is_empty() {
                            s.menu = Some(p)
                        }
                    }
                    Action::Cancel => {
                        s.anchor = None;
                        s.range = 0..0
                    }
                    Action::SelectAll => {
                        s.anchor = None;
                        s.range = 0..s.contents.len()
                    }
                }
                let selection_changed = old != s.range || (changed && !old.is_empty());
                if selection_changed {
                    if let Some(change) = &self.change {
                        change(&s.contents[s.range.clone()], cx)
                    }
                }
                if selection_changed || old_menu != s.menu {
                    cx.notify()
                }
            })
        });
        // Text is collected during layout. Clear a stale selection only after all
        // descendants have contributed and only if no newer selection replaced it.
        if !selected.range.is_empty() || selected.anchor.is_some() {
            let expected = selected.contents.clone();
            let state = state.clone();
            let data = blocks.clone();
            let clear = update.clone();
            w.defer(cx, move |_, cx| {
                if expected.as_ref() != data.borrow().text
                    && Rc::ptr_eq(&state.read(cx).contents, &expected)
                {
                    clear(Action::Cancel, cx);
                }
            });
        }
        let copy = {
            let state = state.clone();
            let data = blocks;
            Rc::new(move |cx: &mut App| {
                let value = state.read(cx);
                if value.contents.as_ref() == data.borrow().text && !value.range.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        value.contents[value.range.clone()].to_owned(),
                    ));
                }
                state.update(cx, |s, cx| {
                    if s.menu.take().is_some() {
                        cx.notify()
                    }
                });
            })
        };
        let mut root = div()
            .id(self.id)
            .w_full()
            .relative()
            .flex()
            .flex_col()
            .track_focus(&focus)
            .cursor(crate::CursorStyle::IBeam)
            .children(
                self.children
                    .into_iter()
                    .map(|child| super::scope(collector.clone(), child).local()),
            );
        if let Some(at) = menu_position.filter(|_| focus.is_focused(w)) {
            let copy = copy.clone();
            let label = self.labels.copy;
            let button = super::pressable(
                "copy",
                crate::Role::Button,
                label,
                false,
                move |_, _, cx| copy(cx),
            )
            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default());
            let items = vec![EditMenuItem { label, button }];
            let menu = if let Some(build) = self.menu {
                build(items)
            } else {
                super::default_edit_menu(items).into_any_element()
            };
            root = root.child(
                crate::deferred(
                    crate::anchored()
                        .within_bounds(w.fully_visible_bounds())
                        .position(at)
                        .anchor(crate::Anchor::BottomLeft)
                        .snap_to_window()
                        .child(menu),
                )
                .priority(super::overlay::OVERLAY_PRIORITY),
            );
        }
        let touch = update.clone();
        let handle = focus.clone();
        let capture = state.clone();
        let gestures = crate::canvas(
            |b, w, _| w.insert_hitbox(b, crate::HitboxBehavior::Normal),
            move |bounds, hit, w, _| {
                w.on_mouse_event(move |event: &crate::LongPressEvent, phase, w, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    match event.phase {
                        TouchPhase::Started
                            if !w.default_prevented()
                                && bounds.contains(&event.start_position)
                                && hit.is_hovered(w) =>
                        {
                            handle.focus(w, cx);
                            w.capture_long_press(&capture);
                            touch(Action::Start(event.start_position, true), cx)
                        }
                        TouchPhase::Moved if w.has_long_press_capture(&capture) => {
                            touch(Action::Extend(event.position, false), cx)
                        }
                        TouchPhase::Ended if w.has_long_press_capture(&capture) => {
                            touch(Action::EndTouch(event.position), cx)
                        }
                        TouchPhase::Cancelled if w.has_long_press_capture(&capture) => {
                            touch(Action::Cancel, cx)
                        }
                        _ => return,
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let down = update.clone();
        let moved = update.clone();
        let up = update.clone();
        let outside = update.clone();
        let root = root
            .child(gestures)
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                if !w.default_prevented() {
                    if w.last_input_was_touch() {
                        down(Action::Cancel, cx)
                    } else {
                        focus.focus(w, cx);
                        down(Action::Start(e.position, false), cx)
                    }
                }
            })
            .on_mouse_move(move |e, w, cx| {
                if e.dragging() && !w.last_input_was_touch() {
                    moved(Action::Extend(e.position, false), cx)
                }
            })
            .on_mouse_up(MouseButton::Left, move |e, _, cx| {
                up(Action::Extend(e.position, true), cx)
            })
            .on_mouse_up_out(MouseButton::Left, move |e, _, cx| {
                outside(Action::Extend(e.position, true), cx)
            })
            .on_key_down(move |e, w, cx| {
                let key = &e.keystroke;
                if key.key == "escape" {
                    update(Action::Cancel, cx)
                } else if (key.modifiers.control || key.modifiers.platform) && !key.modifiers.alt {
                    match key.key.as_str() {
                        "a" => update(Action::SelectAll, cx),
                        "c" if !state.read(cx).range.is_empty() => copy(cx),
                        _ => return,
                    }
                } else {
                    return;
                }
                w.prevent_default();
                cx.stop_propagation()
            });
        root
    }
}

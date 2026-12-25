//! Shared interaction primitives for controls, text editors and modal surfaces.

mod controls;
mod selection_area;
pub use selection_area::SelectionArea;
pub(crate) use selection_area::collect_text;
mod editor;
use editor::InputRules;
pub use editor::{TextController, TextEditingValue, TextScaling, character_count};
mod grid;
pub use grid::VirtualGrid;
mod layout;
mod motion;
mod paging;
pub use paging::{DragVelocity, PageProgress, PageView, drag_region};
mod presentation;
pub(crate) use presentation::Presentations;
pub use presentation::{Presentation, Response, RouteStack};
mod contour;
pub use contour::{Contour, ContourMorph};
pub use motion::{SpringTrack, Translation, reveal, spring_value, spring_value_from, translate};
mod overlay;
mod range;
mod scope;
mod scroll;
pub(crate) use scope::Inherited;
pub use scope::{Scope, ScopeSnapshot, inert, scope};
mod suggestions;
use crate::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, TextInputAction,
    TextInputConfiguration, UTF16Selection, Window, canvas, div, fill, point, prelude::*, px, rgb,
    rgba, size,
};
pub use controls::{
    ChoiceGroup, ControlState, ControlStyle, Selection, WidgetState, long_press_region, pressable,
    toggle,
};
use layout::EditorLayout;
pub use overlay::{Dropdown, Modal, ModalPlacement, dropdown};
pub use range::{RangeControl, ValueRange};
pub use scroll::{
    EdgeAutoScroll, ScrollCoordinator, ScrollPosition, Scrollbar, ScrollbarVisibility,
};
use std::ops::Range;
pub use suggestions::{ListBoxState, SuggestionMatches, Suggestions};
use unicode_segmentation::UnicodeSegmentation;

type Edit = Box<dyn Fn(String, &mut App)>;
type Submit = Box<dyn Fn(&str, &mut Window, &mut App)>;

type Snapshot = (String, usize, usize);
struct Field {
    configuration: crate::TextInputConfiguration,
    undo: std::collections::VecDeque<Snapshot>,
    redo: Vec<Snapshot>,
    dragging: bool,
    handle_drag: bool,
    menu: Option<Point<Pixels>>,

    text: String,
    focus: FocusHandle,
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    layout: Option<EditorLayout>,
    preferred_x: Option<Pixels>,
    scroll: Point<Pixels>,
    reveal: bool,
    read_only: bool,
    submit: Option<Submit>,
    blur_subscription: Option<crate::Subscription>,
    edit: Edit,
    rules: InputRules,
    observed_rows: Option<usize>,
    observed_selection: Option<Range<usize>>,
    clipboard_revision: u64,
}

fn normalize(text: &str, multiline: bool) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    if text.contains('\r') {
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        Cow::Owned(if multiline {
            normalized
        } else {
            normalized.replace('\n', " ")
        })
    } else if !multiline && text.contains('\n') {
        Cow::Owned(text.replace('\n', " "))
    } else {
        Cow::Borrowed(text)
    }
}

fn byte_at(text: &str, units: usize) -> usize {
    let mut offset = 0;
    for (i, ch) in text.char_indices() {
        if offset >= units {
            return i;
        }
        offset += ch.len_utf16();
    }
    text.len()
}

impl Field {
    fn obscured(&self) -> bool {
        self.configuration.purpose == crate::TextInputPurpose::Password
    }
    fn display_text(&self) -> String {
        if self.obscured() {
            "•".repeat(self.text.chars().count())
        } else {
            self.text.clone()
        }
    }
    fn display_index(&self, offset: usize) -> usize {
        if self.obscured() {
            self.text[..offset].chars().count() * "•".len()
        } else {
            offset
        }
    }
    fn snapshot(&self) -> Snapshot {
        (self.text.clone(), self.anchor, self.cursor)
    }
    fn restore(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let next = if redo {
            self.redo.pop()
        } else {
            self.undo.pop_back()
        };
        if let Some(next) = next {
            if redo {
                self.undo.push_back(self.snapshot());
            } else {
                self.redo.push(self.snapshot());
            }
            (self.text, self.anchor, self.cursor) = next;
            self.layout = None;
            self.preferred_x = None;
            self.reveal = true;
            self.clipboard_revision += 1;
            (self.edit)(self.text.clone(), cx);
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }
    fn drag_to(&mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self.index_at(position)
            && index != self.cursor
        {
            self.cursor = index;
            self.preferred_x = None;
            self.selection_changed(window, cx);
        }
    }

    fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }
    fn units(&self, bytes: Range<usize>) -> Range<usize> {
        self.text[..bytes.start].encode_utf16().count()
            ..self.text[..bytes.end].encode_utf16().count()
    }
    fn bytes(&self, units: Range<usize>) -> Range<usize> {
        byte_at(&self.text, units.start)..byte_at(&self.text, units.end.max(units.start))
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.command(&e.keystroke, false, window, cx)
    }
    fn command(
        &mut self,
        k: &crate::Keystroke,
        from_menu: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.menu.take().is_some() {
            cx.notify();
        }
        if self.marked.is_some() {
            // The input method owns its candidate list. Keep these strokes out
            // of parent menus and dialogs without cancelling native handling.
            if matches!(
                k.key.as_str(),
                "left"
                    | "right"
                    | "up"
                    | "down"
                    | "escape"
                    | "home"
                    | "end"
                    | "pageup"
                    | "pagedown"
                    | "space"
                    | "enter"
                    | "tab"
            ) {
                cx.stop_propagation();
            }
            return;
        }
        if !matches!(k.key.as_str(), "up" | "down") {
            self.preferred_x = None;
        }
        let command = (k.modifiers.platform || k.modifiers.control) && !k.modifiers.alt;
        let selected = self.selection();
        if (command && matches!(k.key.as_str(), "c" | "x") && self.obscured())
            || self.read_only
                && (matches!(k.key.as_str(), "backspace" | "delete")
                    || command && matches!(k.key.as_str(), "x" | "v" | "z" | "y"))
        {
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if command && matches!(k.key.as_str(), "z" | "y") {
            self.restore(k.modifiers.shift || k.key == "y", window, cx);
            cx.stop_propagation();
            window.prevent_default();
            return;
        }
        if command
            && !from_menu
            && !self.read_only
            && matches!(k.key.as_str(), "c" | "x" | "v")
            && cx.uses_native_clipboard_events()
        {
            // Let the browser deliver its ClipboardEvent during this gesture.
            return;
        }
        let by_word = k.modifiers.control || k.modifiers.alt;
        let left = || {
            if by_word {
                return self.text[..self.cursor]
                    .unicode_word_indices()
                    .next_back()
                    .map_or(0, |(i, _)| i);
            }
            self.text[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let right = || {
            if by_word {
                return self.text[self.cursor..]
                    .unicode_word_indices()
                    .next()
                    .map_or(self.text.len(), |(i, word)| self.cursor + i + word.len());
            }
            self.cursor
                + self.text[self.cursor..]
                    .graphemes(true)
                    .next()
                    .map_or(0, str::len)
        };
        match k.key.as_str() {
            "backspace" | "delete" => {
                let bytes = if !selected.is_empty() {
                    selected
                } else if k.key == "backspace" {
                    left()..self.cursor
                } else {
                    self.cursor..right()
                };
                if !bytes.is_empty() {
                    self.replace_text_in_range(Some(self.units(bytes)), "", window, cx);
                }
                window.prevent_default();
                cx.stop_propagation();
                return;
            }
            "a" if command => {
                self.anchor = 0;
                self.cursor = self.text.len();
            }
            "c" | "x" if command && !selected.is_empty() => {
                let item = ClipboardItem::new_string(self.text[selected].into());
                if k.key == "x" {
                    let write = cx.write_to_clipboard_async(item);
                    self.clipboard_edit(
                        async move { write.await.map(|()| Some(String::new())) },
                        window,
                        cx,
                    );
                } else {
                    self.clipboard_revision += 1;
                    cx.write_to_clipboard(item);
                }
                cx.stop_propagation();
                return;
            }
            "v" if command => {
                let read = cx.read_from_clipboard_async();
                self.clipboard_edit(
                    async move {
                        Ok(read
                            .await?
                            .and_then(|item| item.text())
                            .filter(|text| !text.is_empty()))
                    },
                    window,
                    cx,
                );
                cx.stop_propagation();
                return;
            }
            "up" | "down" if self.configuration.multiline => {
                if let Some(layout) = &self.layout {
                    self.cursor =
                        layout.vertical(self.cursor, &mut self.preferred_x, k.key == "down");
                    if !k.modifiers.shift {
                        self.anchor = self.cursor;
                    }
                }
            }
            "left" | "right" | "home" | "end" => {
                let end = matches!(k.key.as_str(), "end" | "right");
                self.cursor = match k.key.as_str() {
                    "left" | "right"
                        if !k.modifiers.platform && !k.modifiers.shift && !selected.is_empty() =>
                    {
                        if end {
                            selected.end
                        } else {
                            selected.start
                        }
                    }
                    "left" if !k.modifiers.platform => left(),
                    "right" if !k.modifiers.platform => right(),
                    _ if self.configuration.multiline && !by_word => self
                        .layout
                        .as_ref()
                        .map_or(self.cursor, |layout| layout.row_edge(self.cursor, end)),
                    _ if end => self.text.len(),
                    _ => 0,
                };
                if !k.modifiers.shift {
                    self.anchor = self.cursor;
                }
            }
            _ => return,
        }
        self.selection_changed(window, cx);
        window.prevent_default();
        cx.stop_propagation();
    }

    // A delayed permission prompt may outlive the selection or even the field.
    fn clipboard_edit(
        &mut self,
        edit: impl Future<Output = Result<Option<String>, crate::ClipboardError>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use futures::FutureExt as _;
        self.clipboard_revision += 1;
        let revision = self.clipboard_revision;
        let mut edit = Box::pin(edit);
        if let Some(result) = edit.as_mut().now_or_never() {
            if let Ok(Some(text)) = result {
                self.replace_text_in_range(None, &text, window, cx);
            }
            return;
        }
        cx.spawn_in(window, async move |field, cx| {
            if let Ok(Some(text)) = edit.await {
                let _ = cx.update(|window, cx| {
                    let _ = field.update(cx, |field, cx| {
                        if field.clipboard_revision == revision
                            && field.focus.is_focused(window)
                            && field.marked.is_none()
                        {
                            field.replace_text_in_range(None, &text, window, cx);
                        }
                    });
                });
            }
        })
        .detach();
    }

    fn index_at(&self, position: Point<Pixels>) -> Option<usize> {
        if self.text.is_empty() {
            return Some(0);
        }
        let index = self.layout.as_ref()?.index_at(position);
        if self.obscured() {
            return Some(
                self.text
                    .char_indices()
                    .nth(index / "•".len())
                    .map_or(self.text.len(), |(i, _)| i),
            );
        }
        Some(index)
    }

    fn selection_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reveal = true;
        self.clipboard_revision += 1;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
}

impl EntityInputHandler for Field {
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.read_only
    }

    fn perform_input_action(
        &mut self,
        action: TextInputAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.read_only || self.marked.is_some() {
            return false;
        }
        match action {
            TextInputAction::Next | TextInputAction::Previous => return false,
            TextInputAction::Unspecified | TextInputAction::Enter
                if self.configuration.multiline =>
            {
                self.replace_text_in_range(None, "\n", window, cx);
            }
            _ => {
                if let Some(submit) = &self.submit {
                    submit(&self.text, window, cx);
                }
                if self.focus.is_focused(window)
                    && matches!(action, TextInputAction::Done | TextInputAction::Unspecified)
                {
                    window.dismiss_virtual_keyboard();
                }
            }
        }
        true
    }

    fn text_input_configuration(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> crate::TextInputConfiguration {
        self.configuration.clone()
    }

    fn text_for_range(
        &mut self,
        units: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.bytes(units);
        *actual = Some(self.units(range.clone()));
        Some(self.text[range].into())
    }
    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if self.marked.is_none()
            && let Some(text) = item.text().filter(|text| !text.is_empty())
        {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.units(self.selection()),
            reversed: self.cursor < self.anchor,
        })
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }
    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.bytes(range);
        if self.anchor == range.start && self.cursor == range.end {
            return;
        }
        self.anchor = range.start;
        self.cursor = range.end;
        self.preferred_x = None;
        self.selection_changed(window, cx);
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|range| self.units(range))
    }
    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_mark(window, cx);
        self.clipboard_revision += 1;
        self.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.read_only {
            let bytes = range
                .map(|r| self.bytes(r))
                .or_else(|| self.marked.clone())
                .unwrap_or_else(|| self.selection());
            let value = self.rules.apply(
                &self.text,
                bytes.clone(),
                text,
                self.configuration.multiline,
            );
            if let Some(filter) = &self.rules.filter {
                let old = TextEditingValue {
                    text: self.text.clone(),
                    selection: self.units(self.selection()),
                };
                let mut next = old.clone();
                let end =
                    next.text[..bytes.start].encode_utf16().count() + value.encode_utf16().count();
                next.text.replace_range(bytes, &value);
                next.selection = end..end;
                let mut next = filter(&old, next);
                if let Some(limit) = self.rules.limit
                    && let Some((cut, _)) = next.text.grapheme_indices(true).nth(limit)
                {
                    next.text.truncate(cut);
                }
                let all = self.units(0..self.text.len());
                self.replace_and_mark_text_in_range(
                    Some(all),
                    &next.text,
                    Some(next.selection),
                    window,
                    cx,
                );
            } else {
                self.replace_and_mark_text_in_range(
                    Some(self.units(bytes)),
                    &value,
                    None,
                    window,
                    cx,
                );
            }
            self.marked = None;
        }
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only {
            return;
        }
        self.reveal = true;
        self.preferred_x = None;
        let composing = self.marked.is_some();
        let range = range
            .map(|r| self.bytes(r))
            .or_else(|| self.marked.take())
            .unwrap_or_else(|| self.selection());
        let start = range.start;
        let text = normalize(text, self.configuration.multiline);
        self.clipboard_revision += 1;
        let changed = self.text[range.clone()] != text;
        if !composing && changed {
            self.redo.clear();
            if self.obscured() || self.text.len() > 1_048_576 {
                self.undo.clear();
            } else {
                self.undo.push_back(self.snapshot());
                let mut bytes = self.undo.iter().map(|s| s.0.len()).sum::<usize>();
                while self.undo.len() > 64 || bytes > 1_048_576 {
                    if let Some(old) = self.undo.pop_front() {
                        bytes -= old.0.len()
                    } else {
                        break;
                    }
                }
            }
        }
        if changed {
            self.text.replace_range(range, &text);
        }
        self.marked = (!text.is_empty()).then_some(start..start + text.len());
        self.anchor = start
            + selection
                .as_ref()
                .map_or(text.len(), |r| byte_at(&text, r.start));
        self.cursor = start + selection.map_or(text.len(), |r| byte_at(&text, r.end));
        self.layout = None;
        if changed {
            (self.edit)(self.text.clone(), cx);
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        units: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let r = self.bytes(units);
        Some(layout.first_rect(self.display_index(r.start)..self.display_index(r.end)))
    }

    fn selection_bounds_for_range(
        &mut self,
        units: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let Some(layout) = &self.layout else {
            return Vec::new();
        };
        let r = self.bytes(units);
        layout
            .rects(self.display_index(r.start)..self.display_index(r.end))
            .collect()
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        self.index_at(p)
            .map(|i| self.text[..i].encode_utf16().count())
    }
}

/// Colors for the parts of an editor that do not inherit text style.
#[derive(Clone, Copy, Debug)]
pub struct TextFieldStyle {
    /// Insertion caret, selection handles and IME underline.
    pub accent: crate::Hsla,
    /// Background of the selected text.
    pub selection: crate::Hsla,
    /// Text displayed while the editor is empty.
    pub placeholder: crate::Hsla,
}
impl Default for TextFieldStyle {
    fn default() -> Self {
        Self {
            accent: rgb(0x165de8).into(),
            selection: rgba(0x165de844).into(),
            placeholder: rgb(0x888888).into(),
        }
    }
}

/// Names shared by the selection toolbar and its accessibility nodes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditMenuLabels {
    /// Select the entire field.
    pub select_all: &'static str,
    /// Copy the current selection.
    pub copy: &'static str,
    /// Cut the current selection.
    pub cut: &'static str,
    /// Paste from the clipboard.
    pub paste: &'static str,
}
impl EditMenuLabels {
    /// Built-in English actions.
    pub const ENGLISH: Self = Self {
        select_all: "Select all",
        copy: "Copy",
        cut: "Cut",
        paste: "Paste",
    };
    /// Built-in Chinese actions.
    pub const CHINESE: Self = Self {
        select_all: "全选",
        copy: "复制",
        cut: "剪切",
        paste: "粘贴",
    };
}

/// An available command in the text selection toolbar. The button already has
/// its action, accessible name and focus-preserving pointer handler.
pub struct EditMenuItem {
    /// Localized command name.
    pub label: &'static str,
    /// The unstyled interactive target.
    pub button: crate::Stateful<crate::Div>,
}

type EditMenu = Box<dyn FnOnce(Vec<EditMenuItem>) -> crate::AnyElement>;

fn default_edit_menu(items: Vec<EditMenuItem>) -> impl IntoElement {
    div()
        .flex()
        .rounded(px(8.))
        .bg(rgb(0x232323))
        .text_color(rgb(0xffffff))
        .text_size(px(14.))
        .children(
            items
                .into_iter()
                .map(|item| item.button.px(px(10.)).py(px(12.)).child(item.label)),
        )
}

/// A controlled editor with a stable element ID. The edit callback should
/// update the value supplied by the next render.
#[derive(crate::IntoElement)]
pub struct TextField {
    style: TextFieldStyle,
    label: Option<crate::SharedString>,
    description: Option<crate::SharedString>,
    edit_labels: Option<EditMenuLabels>,
    invalid: bool,
    edit_menu: Option<EditMenu>,
    id: crate::ElementId,
    value: String,
    controller: Option<TextController>,
    placeholder: String,
    configuration: TextInputConfiguration,
    focus: Option<FocusHandle>,
    read_only: bool,
    disabled: bool,
    edit: Edit,
    rules: InputRules,
    submit: Option<Submit>,
}

impl TextField {
    /// Expose a validation failure to assistive technology.
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
    /// Override toolbar labels in both the visual and semantic trees.
    pub fn edit_labels(mut self, labels: EditMenuLabels) -> Self {
        self.edit_labels = Some(labels);
        self
    }
    /// Change caret, selection and placeholder colors without replacing the editor.
    pub fn style(mut self, style: TextFieldStyle) -> Self {
        self.style = style;
        self
    }

    /// Set a stable accessible name independent of the placeholder.
    pub fn label(mut self, label: impl Into<crate::SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Describe the field, for example with a validation message.
    pub fn description(mut self, description: impl Into<crate::SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Customize the toolbar while retaining command availability and password protection.
    pub fn edit_menu(
        mut self,
        build: impl FnOnce(Vec<EditMenuItem>) -> crate::AnyElement + 'static,
    ) -> Self {
        self.edit_menu = Some(Box::new(build));
        self
    }

    /// Create a single-line field. Size it using its parent container.
    pub fn new(
        id: impl Into<crate::ElementId>,
        value: String,
        edit: impl Fn(String, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            value,
            edit: Box::new(edit),
            controller: None,
            rules: InputRules::default(),
            style: TextFieldStyle::default(),
            label: None,
            description: None,
            edit_labels: None,
            invalid: false,
            edit_menu: None,
            placeholder: String::new(),
            configuration: Default::default(),
            focus: None,
            submit: None,
            read_only: false,
            disabled: false,
        }
    }

    /// Text displayed when the value is empty.
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }

    /// Replace all input settings, including multiline behavior.
    pub fn configuration(mut self, configuration: TextInputConfiguration) -> Self {
        self.configuration = configuration;
        self
    }

    /// Wrap long lines and insert line breaks on Enter. Passwords stay single-line.
    pub fn multiline(mut self, multiline: bool) -> Self {
        self.configuration.multiline = multiline;
        self
    }

    /// Use an application-owned handle for programmatic focus and tab order.
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }

    /// Allow selection and copying without editing or opening a keyboard.
    /// Read-only fields are skipped during form navigation.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Exclude the field from focus, pointer, accessibility and editing actions.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Handle confirmation, including Done, Search, Go and Send. Navigation
    /// and inserting a line break do not call this callback.
    pub fn on_submit(mut self, submit: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.submit = Some(Box::new(submit));
        self
    }
}

/// A controlled single-line editor. Use [`TextField`] for submit callbacks and explicit focus.
pub fn input(
    id: impl Into<crate::ElementId>,
    value: String,
    placeholder: String,
    edit: impl Fn(String, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> crate::AnyElement {
    TextField::new(id, value, edit)
        .placeholder(placeholder)
        .render(window, cx)
        .into_any_element()
}

/// A controlled field with keyboard, editing and confirmation preferences.
pub fn input_with_configuration(
    id: impl Into<crate::ElementId>,
    value: String,
    placeholder: String,
    configuration: TextInputConfiguration,
    edit: impl Fn(String, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> crate::AnyElement {
    TextField::new(id, value, edit)
        .placeholder(placeholder)
        .configuration(configuration)
        .render(window, cx)
        .into_any_element()
}

impl Field {
    fn new(focus: FocusHandle) -> Self {
        Self {
            text: String::new(),
            configuration: Default::default(),
            undo: Default::default(),
            redo: Vec::new(),
            dragging: false,
            handle_drag: false,
            menu: None,
            cursor: 0,
            anchor: 0,
            marked: None,
            focus,
            layout: None,
            edit: Box::new(|_, _| {}),
            rules: InputRules::default(),
            observed_rows: None,
            observed_selection: None,
            clipboard_revision: 0,
            preferred_x: None,
            reveal: true,
            scroll: Point::default(),
            read_only: false,
            submit: None,
            blur_subscription: None,
        }
    }

    fn end_session(&mut self) {
        self.clipboard_revision += 1;
        self.marked = None;
        self.preferred_x = None;
        self.menu = None;
        self.dragging = false;
        self.handle_drag = false;
    }
}

impl RenderOnce for TextField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            id,
            value,
            placeholder,
            mut configuration,
            focus: requested_focus,
            label,
            description,
            style,
            edit_menu,
            edit_labels,
            invalid,
            disabled,
            read_only,
            edit,
            rules,
            controller,
            submit,
        } = self;
        if configuration.purpose == crate::TextInputPurpose::Password {
            configuration.autocorrect = false;
            configuration.suggestions = false;
            configuration.multiline = false;
            configuration.autocapitalize = crate::Autocapitalize::None;
        }
        let value = if value.contains('\r') || (!configuration.multiline && value.contains('\n')) {
            normalize(&value, configuration.multiline).into_owned()
        } else {
            value
        };
        let editor = window.use_keyed_state(id.clone(), cx, |_, cx| {
            Field::new(
                requested_focus
                    .clone()
                    .unwrap_or_else(|| cx.focus_handle().tab_stop(true)),
            )
        });
        if let Some(controller) = controller {
            controller.bind(&editor);
        }
        let focus = editor.update(cx, |field, cx| {
            if rules.rows.is_none() {
                field.observed_rows = None
            }
            if rules.selection.is_none() {
                field.observed_selection = None
            }
            field.rules = rules;
            if let Some(handle) = requested_focus {
                if handle.id != field.focus.id {
                    field.end_session();
                    field.blur_subscription = None;
                }
                field.focus = handle;
            }
            if field.blur_subscription.is_none() {
                field.blur_subscription = Some(cx.on_blur(&field.focus, window, |field, w, cx| {
                    field.commit_mark(w, cx);
                    field.end_session();
                    cx.notify();
                }));
            }
            field.edit = edit;
            field.submit = submit;
            let readonly = read_only || disabled;
            if field.text != value
                || field.configuration.autofill != configuration.autofill
                || field.configuration.purpose != configuration.purpose
                || field.configuration.multiline != configuration.multiline
                || field.read_only != readonly
            {
                field.end_session();
                field.undo.clear();
                field.redo.clear();
                field.layout = None;
                field.reveal = true;
                if field.text != value {
                    field.cursor = value.len();
                    field.anchor = value.len();
                    field.text = value;
                }
                window.notify_text_input_changed(&field.focus);
            }
            field.read_only = readonly;
            field.configuration = configuration;
            field.focus.clone()
        });
        if disabled && focus.is_focused(window) {
            window.blur(cx);
        }
        let field = editor.read(cx);
        let lens = field
            .rules
            .magnifier
            .as_ref()
            .filter(|_| field.handle_drag && !field.obscured() && focus.is_focused(window))
            .and_then(|build| {
                let at = field
                    .layout
                    .as_ref()?
                    .handle(field.display_index(field.cursor));
                let before = &field.text[..field.cursor];
                let start = before
                    .grapheme_indices(true)
                    .rev()
                    .take(4)
                    .last()
                    .map_or(0, |v| v.0);
                let after = &field.text[field.cursor..];
                let end = after
                    .grapheme_indices(true)
                    .nth(4)
                    .map_or(after.len(), |v| v.0);
                let body = build(&before[start..], &after[..end]);
                Some(
                    crate::deferred(
                        crate::anchored()
                            .within_bounds(window.fully_visible_bounds())
                            .position(at - point(px(64.), px(32.)))
                            .anchor(crate::Anchor::BottomLeft)
                            .snap_to_window()
                            .child(inert(body)),
                    )
                    .priority(overlay::OVERLAY_PRIORITY),
                )
            });
        let menu = editor
            .read(cx)
            .menu
            .filter(|_| lens.is_none() && focus.is_focused(window))
            .map(|at| {
                let zh = window
                    .system_preferences()
                    .locale
                    .as_deref()
                    .is_some_and(|s| s.starts_with("zh"));
                let labels = edit_labels.unwrap_or(if zh {
                    EditMenuLabels::CHINESE
                } else {
                    EditMenuLabels::ENGLISH
                });
                let field = editor.read(cx);
                let clipboard = window.capability_status(crate::WindowCapabilities::CLIPBOARD)
                    == crate::CapabilityStatus::Available;
                let copy = clipboard && !field.obscured() && !field.selection().is_empty();
                let actions = [
                    ("a", labels.select_all, !field.text.is_empty()),
                    ("c", labels.copy, copy),
                    ("x", labels.cut, copy && !field.read_only),
                    ("v", labels.paste, clipboard && !field.read_only),
                ];
                let mut items = Vec::new();
                for (key, label, available) in actions {
                    if !available {
                        continue;
                    }

                    let action = div()
                        .id(key)
                        .role(accesskit::Role::Button)
                        .aria_label(label)
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                        })
                        .on_click(window.listener_for(&editor, move |field, _, window, cx| {
                            let stroke = crate::Keystroke {
                                key: key.to_owned(),
                                key_char: None,
                                modifiers: crate::Modifiers {
                                    control: true,
                                    ..Default::default()
                                },
                            };
                            field.command(&stroke, true, window, cx);
                            cx.stop_propagation();
                        }));
                    items.push(EditMenuItem {
                        label,
                        button: action,
                    });
                }
                let menu = match edit_menu {
                    Some(build) => build(items),
                    None => default_edit_menu(items).into_any_element(),
                };
                crate::deferred(
                    crate::anchored()
                        .within_bounds(window.fully_visible_bounds())
                        .position(at)
                        .anchor(crate::Anchor::BottomLeft)
                        .snap_to_window()
                        .child(menu),
                )
                .priority(overlay::OVERLAY_PRIORITY)
            });
        let selection_target = editor.clone();
        let value_target = editor.clone();
        let run = window
            .is_a11y_active()
            .then(|| {
                let field = editor.read(cx);
                (!field.obscured()).then(|| {
                    (
                        field.text.clone(),
                        field.text[..field.anchor].chars().count(),
                        field.text[..field.cursor].chars().count(),
                    )
                })
            })
            .flatten();
        div()
            .id(id)
            .size_full()
            .overflow_hidden()
            .when(!disabled, |el| {
                el.track_focus(&focus).cursor(CursorStyle::IBeam)
            })
            .when(read_only, |mut el| {
                el.interactivity().skip_tab_stop = true;
                el
            })
            .aria_disabled(disabled)
            .aria_read_only(read_only)
            .role(if editor.read(cx).obscured() {
                accesskit::Role::PasswordInput
            } else if editor.read(cx).configuration.multiline {
                accesskit::Role::MultilineTextInput
            } else {
                accesskit::Role::TextInput
            })
            .aria_label(label.unwrap_or_else(|| placeholder.clone().into()))
            .aria_placeholder(placeholder.clone())
            .control_style(true)
            .aria_invalid(invalid)
            .when_some(description, |el, msg| el.aria_description(msg))
            .when(window.is_a11y_active(), |el| {
                el.aria_value(editor.read(cx).display_text())
            })
            .a11y_synthetic_children(move |tree| {
                let Some((text, anchor, cursor)) = run else {
                    return;
                };
                let id = tree.synthetic_node_id("text");
                let mut node = accesskit::Node::new(accesskit::Role::TextRun);
                node.set_character_lengths(
                    text.chars()
                        .map(|ch| ch.len_utf8() as u8)
                        .collect::<Vec<_>>(),
                );
                node.set_value(text);
                let position = |character_index| accesskit::TextPosition {
                    node: id,
                    character_index,
                };
                if tree.push_child(id, node) {
                    tree.parent_node()
                        .set_text_selection(accesskit::TextSelection {
                            anchor: position(anchor),
                            focus: position(cursor),
                        });
                }
            })
            .when(!disabled && !read_only, |el| {
                el.on_a11y_action(accesskit::Action::SetValue, move |data, window, cx| {
                    if let Some(accesskit::ActionData::Value(value)) = data {
                        value_target.update(cx, |field, cx| {
                            window.focus(&field.focus, cx);
                            let all = 0..field.text.encode_utf16().count();
                            field.replace_text_in_range(Some(all), value, window, cx);
                        })
                    }
                })
            })
            .when(!disabled && !editor.read(cx).obscured(), |el| {
                el.on_a11y_action(
                    accesskit::Action::SetTextSelection,
                    move |data, window, cx| {
                        if let Some(accesskit::ActionData::SetTextSelection(range)) = data {
                            selection_target.update(cx, |field, cx| {
                                if field.obscured() {
                                    return;
                                }
                                let offset = |index| {
                                    field
                                        .text
                                        .char_indices()
                                        .nth(index)
                                        .map_or(field.text.len(), |(byte, _)| byte)
                                };
                                field.anchor = offset(range.anchor.character_index);
                                field.cursor = offset(range.focus.character_index);
                                window.focus(&field.focus, cx);
                                field.preferred_x = None;
                                field.selection_changed(window, cx);
                            })
                        }
                    },
                )
            })
            .children(menu)
            .children(lens)
            .on_scroll(window.listener_for(&editor, Field::scroll_by))
            .when(!disabled, |el| {
                el.on_key_down(window.listener_for(&editor, Field::key))
                    .on_mouse_down(
                        MouseButton::Left,
                        window.listener_for(&editor, |field, e: &MouseDownEvent, window, cx| {
                            window.focus(&field.focus, cx);
                            field.dragging = true;
                            field.menu = None;
                            if !field.read_only {
                                window.request_virtual_keyboard();
                            }
                            field.preferred_x = None;
                            field.reveal = true;
                            field.clipboard_revision += 1;
                            field.cursor = field.index_at(e.position).unwrap_or(field.text.len());
                            if !e.modifiers.shift {
                                field.anchor = field.cursor;
                            }
                            window.notify_text_selection_changed(&field.focus);
                            cx.notify();
                        }),
                    )
                    .on_mouse_move(window.listener_for(
                        &editor,
                        |field, e: &crate::MouseMoveEvent, window, cx| {
                            if field.dragging && e.dragging() {
                                field.drag_to(e.position, window, cx);
                            }
                        },
                    ))
                    .on_mouse_up(
                        MouseButton::Left,
                        window.listener_for(&editor, |field, _, _, _| field.dragging = false),
                    )
                    .on_mouse_up_out(
                        MouseButton::Left,
                        window.listener_for(&editor, |field, _, _, _| field.dragging = false),
                    )
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        if !disabled && !read_only {
                            window.handle_input(
                                &focus,
                                ElementInputHandler::new(bounds, editor.clone()),
                                cx,
                            );
                        }
                        editor.update(cx, |field, cx| {
                            field.paint(bounds, &placeholder, style, window, cx)
                        });
                        let current = editor.clone();
                        if disabled {
                            return;
                        }
                        window.on_mouse_event(
                            move |event: &crate::LongPressEvent, phase, window, cx| {
                                if !phase.bubble() || !bounds.contains(&event.start_position) {
                                    return;
                                }
                                current.update(cx, |field, cx| {
                                    if event.phase == crate::TouchPhase::Started {
                                        window.focus(&field.focus, cx);
                                        if !field.read_only {
                                            window.request_virtual_keyboard();
                                        }
                                        let i = field.index_at(event.position).unwrap_or(0);
                                        let word = field
                                            .text
                                            .split_word_bound_indices()
                                            .find(|(start, s)| *start <= i && i < start + s.len());
                                        let (start, len) = word
                                            .map(|(start, s)| (start, s.len()))
                                            .unwrap_or((0, field.text.len()));
                                        field.anchor = start;
                                        field.cursor = start + len;
                                        field.menu =
                                            Some(point(event.position.x, bounds.top() - px(6.)));
                                        field.clipboard_revision += 1;
                                        window.notify_text_selection_changed(&field.focus);
                                        window.prevent_default();
                                        cx.notify();
                                    } else if event.phase == crate::TouchPhase::Moved {
                                        field.drag_to(event.position, window, cx);
                                    }
                                });
                            },
                        );
                        let field = editor.read(cx);
                        if focus.is_focused(window)
                            && (!field.selection().is_empty() || field.handle_drag)
                            && window.last_input_was_touch()
                        {
                            let Some(layout) = &field.layout else { return };
                            let a = layout.handle(field.display_index(field.anchor));
                            let b = layout.handle(field.display_index(field.cursor));
                            for position in [a, b] {
                                window.paint_quad(fill(
                                    Bounds::new(
                                        position - point(px(4.), px(4.)),
                                        size(px(8.), px(8.)),
                                    ),
                                    style.accent,
                                ));
                            }
                            let current = editor.clone();
                            window.on_mouse_event(
                                move |event: &crate::TouchDragEvent, phase, window, cx| {
                                    if !phase.bubble() {
                                        return;
                                    }
                                    current.update(cx, |field, cx| {
                                        if event.phase == crate::TouchPhase::Started {
                                            let p = event.start_position;
                                            let distance = |q: Point<Pixels>| {
                                                (p.x - q.x).abs().max((p.y - q.y).abs())
                                            };
                                            let (da, db) = (distance(a), distance(b));
                                            field.handle_drag =
                                                bounds.contains(&p) && da.min(db) < px(14.);
                                            if field.handle_drag {
                                                cx.notify();
                                                if da < db {
                                                    std::mem::swap(
                                                        &mut field.anchor,
                                                        &mut field.cursor,
                                                    );
                                                }
                                                window.prevent_default();
                                            }
                                        } else if field.handle_drag {
                                            field.drag_to(event.position, window, cx);
                                            if event.phase != crate::TouchPhase::Moved {
                                                field.handle_drag = false;
                                                cx.notify();
                                            }
                                        }
                                    });
                                },
                            );
                        }
                    },
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests;

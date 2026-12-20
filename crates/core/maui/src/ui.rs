//! Single-line controlled field. The platform speaks UTF-16 while shaped
//! lines and the local selection use UTF-8 byte boundaries.
use crate::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, ShapedLine, TextAlign,
    UTF16Selection, Window, canvas, div, fill, point, prelude::*, px, rgb, rgba, size,
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

type Edit = Box<dyn Fn(String, &mut App)>;

struct Field {
    text: String,
    focus: FocusHandle,
    anchor: usize,
    cursor: usize,
    marked: Option<Range<usize>>,
    layout: Option<(Point<Pixels>, ShapedLine)>,
    edit: Edit,
    clipboard_revision: u64,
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
        if self.marked.is_some() {
            return;
        }
        let k = &e.keystroke;
        let command = (k.modifiers.platform || k.modifiers.control) && !k.modifiers.alt;
        let selected = self.selection();
        if command && matches!(k.key.as_str(), "c" | "x" | "v") && cx.uses_native_clipboard_events()
        {
            // Let the browser deliver its ClipboardEvent during this gesture.
            return;
        }
        let left = || {
            self.text[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let right = || {
            self.cursor
                + self.text[self.cursor..]
                    .graphemes(true)
                    .next()
                    .map_or(0, str::len)
        };
        match k.key.as_str() {
            "backspace" | "delete" => {
                if selected.is_empty() {
                    self.anchor = if k.key == "backspace" {
                        left()
                    } else {
                        right()
                    };
                }
                self.replace_text_in_range(None, "", window, cx);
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
            "left" | "right" | "home" | "end" => {
                self.cursor = match k.key.as_str() {
                    "home" => 0,
                    "end" => self.text.len(),
                    "left" if !k.modifiers.shift && !selected.is_empty() => selected.start,
                    "right" if !k.modifiers.shift && !selected.is_empty() => selected.end,
                    "left" => left(),
                    _ => right(),
                };
                if !k.modifiers.shift {
                    self.anchor = self.cursor;
                }
            }
            _ => return,
        }
        self.clipboard_revision += 1;
        window.notify_text_selection_changed(&self.focus);
        cx.stop_propagation();
        cx.notify();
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
        let (origin, line) = self.layout.as_ref()?;
        (line.text.as_ref() == self.text.as_str())
            .then(|| line.closest_index_for_x(position.x - origin.x))
    }
}

impl EntityInputHandler for Field {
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
        self.clipboard_revision += 1;
        self.anchor = range.start;
        self.cursor = range.end;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().map(|range| self.units(range))
    }
    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.replace_and_mark_text_in_range(range, text, None, window, cx);
        self.marked = None;
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|r| self.bytes(r))
            .or_else(|| self.marked.take())
            .unwrap_or_else(|| self.selection());
        let start = range.start;
        let text = text.replace(['\n', '\r'], " ");
        self.clipboard_revision += 1;
        self.text.replace_range(range, &text);
        self.marked = (!text.is_empty()).then_some(start..start + text.len());
        self.anchor = start
            + selection
                .as_ref()
                .map_or(text.len(), |r| byte_at(&text, r.start));
        self.cursor = start + selection.map_or(text.len(), |r| byte_at(&text, r.end));
        self.layout = None;
        (self.edit)(self.text.clone(), cx);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        units: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (origin, line) = self.layout.as_ref()?;
        let range = self.bytes(units);
        let (a, b) = (line.x_for_index(range.start), line.x_for_index(range.end));
        Some(Bounds::from_corners(
            point(origin.x + a.min(b), bounds.top()),
            point(origin.x + a.max(b), bounds.bottom()),
        ))
    }
    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range, bounds, window, cx)
            .into_iter()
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

/// A controlled single-line editor. Give each editor a stable element ID.
/// The host sends edits through the same input handler on every platform.
pub fn input(
    id: impl Into<crate::ElementId>,
    value: String,
    placeholder: String,
    edit: impl Fn(String, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let id = id.into();
    let editor = window.use_keyed_state(id.clone(), cx, |window, cx: &mut Context<Field>| {
        let focus = cx.focus_handle();
        cx.on_blur(&focus, window, |field, _, _| field.clipboard_revision += 1)
            .detach();
        Field {
            text: String::new(),
            cursor: 0,
            anchor: 0,
            marked: None,
            focus,
            layout: None,
            edit: Box::new(|_, _| {}),
            clipboard_revision: 0,
        }
    });
    let focus = editor.update(cx, |field, _| {
        field.edit = Box::new(edit);
        if field.text != value {
            field.clipboard_revision += 1;
            field.cursor = value.len();
            field.anchor = value.len();
            field.marked = None;
            field.layout = None;
            field.text = value;
            window.notify_text_input_changed(&field.focus);
        }
        field.focus.clone()
    });
    div()
        .id(id)
        .size_full()
        .overflow_hidden()
        .track_focus(&focus)
        .cursor(CursorStyle::IBeam)
        .role(accesskit::Role::TextInput)
        .aria_label(placeholder.clone())
        .aria_value(editor.read(cx).text.clone())
        .on_key_down(window.listener_for(&editor, Field::key))
        .on_mouse_down(
            MouseButton::Left,
            window.listener_for(&editor, |field, e: &MouseDownEvent, window, cx| {
                window.focus(&field.focus, cx);
                window.request_virtual_keyboard();
                field.clipboard_revision += 1;
                field.cursor = field.index_at(e.position).unwrap_or(field.text.len());
                if !e.modifiers.shift {
                    field.anchor = field.cursor;
                }
                window.notify_text_selection_changed(&field.focus);
                cx.notify();
            }),
        )
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    window.handle_input(
                        &focus,
                        ElementInputHandler::new(bounds, editor.clone()),
                        cx,
                    );
                    let field = editor.read(cx);
                    let style = window.text_style();
                    let shown = if field.text.is_empty() {
                        &placeholder
                    } else {
                        &field.text
                    };
                    let mut run = style.to_run(shown.len());
                    if field.text.is_empty() {
                        run.color = rgb(0x888888).into();
                    }
                    let font = style.font_size.to_pixels(window.rem_size());
                    let line =
                        window
                            .text_system()
                            .shape_line(shown.clone().into(), font, &[run], None);
                    let caret = line.x_for_index(field.cursor);
                    let offset = (caret - bounds.size.width + px(2.)).max(px(0.));
                    let origin = bounds.origin - point(offset, px(0.));
                    if focus.is_focused(window) {
                        let start = line.x_for_index(field.anchor);
                        window.paint_quad(fill(
                            Bounds::new(
                                point(origin.x + start.min(caret), origin.y),
                                size((start - caret).abs().max(px(1.)), bounds.size.height),
                            ),
                            if start == caret {
                                rgba(0x165de8ff)
                            } else {
                                rgba(0x165de844)
                            },
                        ));
                    }
                    if let Err(err) = line.paint(
                        origin,
                        bounds.size.height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    ) {
                        log::error!("Could not draw input text: {err}");
                    }
                    editor.update(cx, |field, _| field.layout = Some((origin, line)));
                },
            )
            .size_full(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Modifiers, TestAppContext};

    #[derive(Default)]
    struct Form {
        name: String,
        selected: bool,
    }
    impl Render for Form {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let view = cx.entity().downgrade();
            let editor = input(
                "name",
                self.name.clone(),
                "Name".into(),
                move |name, cx| {
                    let _ = view.update(cx, |form, cx| {
                        form.name = name;
                        cx.notify();
                    });
                },
                window,
                cx,
            );
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(div().w(px(240.)).h(px(48.)).child(editor))
                .child(
                    div()
                        .id("toggle")
                        .w(px(60.))
                        .h(px(44.))
                        .on_click(cx.listener(|form, _, _, cx| {
                            form.selected = !form.selected;
                            cx.notify()
                        })),
                )
        }
    }
    #[maui::test]
    fn clipboard_shortcuts_edit_the_selection_once(cx: &mut TestAppContext) {
        let (root, cx) = cx.add_window_view(|_, _| Form::default());
        cx.run_until_parked();
        cx.simulate_click(point(px(20.), px(22.)), Modifiers::none());
        cx.simulate_input("中文🦀");
        cx.simulate_keystrokes("ctrl-a ctrl-c");
        cx.update(|_, cx| {
            assert_eq!(root.read(cx).name, "中文🦀");
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("中文🦀")
            );
        });
        cx.simulate_keystrokes("ctrl-x");
        cx.update(|_, cx| assert!(root.read(cx).name.is_empty()));
        cx.simulate_keystrokes("ctrl-v");
        cx.update(|_, cx| assert_eq!(root.read(cx).name, "中文🦀"));
    }

    #[maui::test]
    fn clipboard_edits_require_success_and_the_original_selection(cx: &mut TestAppContext) {
        let (_root, cx) = cx.add_window_view(|_, _| Form::default());
        cx.run_until_parked();
        cx.simulate_click(point(px(20.), px(22.)), Modifiers::none());
        let field = cx.update(|window, cx| {
            let focus = window.focused(cx).unwrap();
            cx.new(|_| Field {
                text: "hello".into(),
                focus,
                anchor: 0,
                cursor: 5,
                edit: Box::new(|_, _| {}),
                marked: None,
                layout: None,
                clipboard_revision: 0,
            })
        });
        for (result, move_cursor, expected) in [
            (
                Err(crate::ClipboardError::Denied("user".into())),
                false,
                "hello",
            ),
            (Ok(Some(String::new())), true, "hello"),
            (Ok(Some("🦀".into())), false, "hello🦀"),
        ] {
            let (tx, rx) = futures::channel::oneshot::channel();
            cx.update(|window, cx| {
                field.update(cx, |field, cx| {
                    field.clipboard_edit(async move { rx.await.unwrap() }, window, cx);
                    if move_cursor {
                        field.set_selected_text_range(5..5, window, cx);
                    }
                })
            });
            tx.send(result).unwrap();
            cx.run_until_parked();
            cx.update(|_, cx| assert_eq!(field.read(cx).text, expected));
        }
    }

    #[maui::test]
    fn form_preserves_text_focus_and_routes_taps(cx: &mut TestAppContext) {
        let (root, cx) = cx.add_window_view(|_, _| Form::default());
        cx.run_until_parked();
        cx.simulate_click(point(px(20.), px(22.)), Modifiers::none());
        cx.simulate_input("中文");
        cx.simulate_input("🦀");
        cx.simulate_keystrokes("backspace");
        cx.simulate_input("👍");
        cx.simulate_click(point(px(20.), px(64.)), Modifiers::none());
        cx.run_until_parked();
        cx.update(|_, cx| {
            let form = root.read(cx);
            assert_eq!(form.name, "中文👍");
            assert!(form.selected);
        });
    }
}

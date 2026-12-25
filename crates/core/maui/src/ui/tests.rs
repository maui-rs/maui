use super::*;
use crate::{Modifiers, TestAppContext};

#[derive(Default)]
struct Form {
    name: String,
    selected: bool,
    popup_keys: Vec<String>,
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
            .on_key_down(cx.listener(|form, key: &KeyDownEvent, _, _| {
                if matches!(key.keystroke.key.as_str(), "down" | "escape") {
                    form.popup_keys.push(key.keystroke.key.to_string());
                }
            }))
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
fn composing_does_not_navigate_or_dismiss_parent_popups(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(|_, _| Form::default());
    cx.run_until_parked();
    cx.simulate_click(point(px(20.), px(22.)), Modifiers::none());
    let mut handler = cx.update(|w, _| w.platform_window.take_input_handler().unwrap());
    handler.replace_and_mark_text_in_range(None, "ni", Some(2..2));
    cx.update(|w, _| w.platform_window.set_input_handler(handler));
    cx.simulate_keystrokes("down escape");
    cx.update(|_, cx| assert!(root.read(cx).popup_keys.is_empty()));

    let mut handler = cx.update(|w, _| w.platform_window.take_input_handler().unwrap());
    handler.replace_text_in_range(None, "你");
    cx.update(|w, _| w.platform_window.set_input_handler(handler));
    cx.simulate_keystrokes("down escape");
    cx.update(|_, cx| assert_eq!(root.read(cx).popup_keys, ["down", "escape"]));
}

#[maui::test]
fn native_composition_undo_and_mid_string_edits(cx: &mut TestAppContext) {
    use crate::HostEdit;
    let (root, cx) = cx.add_window_view(|_, _| Form::default());
    cx.run_until_parked();
    cx.simulate_click(point(px(20.), px(22.)), Modifiers::none());
    cx.simulate_input("🦀");
    let mut handler = cx.update(|w, _| w.platform_window.take_input_handler().unwrap());
    let apply = |h: &mut crate::PlatformInputHandler, text: &str, cursor, mark| {
        HostEdit {
            text: text.into(),
            start: cursor,
            end: cursor,
            mark,
        }
        .apply(h)
    };
    assert!(!apply(&mut handler, "🦀", 1, None));
    assert!(apply(&mut handler, "ni🦀", 2, Some([0, 2])));
    assert!(apply(&mut handler, "你好🦀", 2, Some([0, 2])));
    assert!(apply(&mut handler, "你🦀", 1, None));
    assert_eq!(handler.selected_text_range(false).unwrap().range, 1..1);
    assert!(handler.marked_text_range().is_none());
    cx.update(|w, cx| {
        w.platform_window.set_input_handler(handler);
        assert_eq!(root.read(cx).name, "你🦀");
    });
    cx.simulate_keystrokes("ctrl-z");
    cx.update(|_, cx| assert_eq!(root.read(cx).name, "🦀"));
}

#[maui::test]
fn undo_redo_preserves_multibyte_selections(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(|_, _| Form::default());
    cx.run_until_parked();
    cx.simulate_click(point(px(20.), px(22.)), Modifiers::none());
    cx.simulate_input("中文🦀");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("新");
    cx.simulate_keystrokes("ctrl-z");
    cx.update(|_, cx| assert_eq!(root.read(cx).name, "中文🦀"));
    cx.simulate_keystrokes("ctrl-shift-z");
    cx.update(|_, cx| assert_eq!(root.read(cx).name, "新"));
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
            cursor: 5,
            ..Field::new(focus)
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

struct Editors {
    values: [String; 4],
    handles: [FocusHandle; 4],
    submit: Vec<String>,
    intercept: bool,
    disable_first: bool,
}

impl Editors {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            values: Default::default(),
            handles: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            submit: Vec::new(),
            intercept: false,
            disable_first: false,
        }
    }
}

impl Render for Editors {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut form = div().flex().flex_col().size_full().on_key_down(cx.listener(
            |this, key: &KeyDownEvent, window, _| {
                if this.intercept && matches!(key.keystroke.key.as_str(), "enter" | "tab") {
                    window.prevent_default();
                }
            },
        ));
        for (i, action) in [
            TextInputAction::Next,
            TextInputAction::Done,
            TextInputAction::Done,
            TextInputAction::Send,
        ]
        .into_iter()
        .enumerate()
        {
            let owner = cx.entity().downgrade();
            let submit = owner.clone();
            let field = TextField::new(("editor", i), self.values[i].clone(), move |value, cx| {
                let _ = owner.update(cx, |form, cx| {
                    form.values[i] = value;
                    cx.notify();
                });
            })
            .configuration(TextInputConfiguration {
                input_action: action,
                ..Default::default()
            })
            .multiline(i == 3)
            .track_focus(&self.handles[i])
            .disabled(i == 1 || (i == 0 && self.disable_first))
            .read_only(i == 2)
            .on_submit(move |value, _, cx| {
                let _ = submit.update(cx, |form, _| form.submit.push(value.to_owned()));
            });
            form = form.child(div().w(px(170.)).h(px(64.)).child(field));
        }
        form
    }
}

#[maui::test]
fn tab_enter_and_shift_tab_respect_focus_order_and_prevention(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(Editors::new);
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    cx.update(|w, cx| assert!(root.read(cx).handles[0].is_focused(w)));
    cx.simulate_keystrokes("enter");
    cx.update(|w, cx| assert!(root.read(cx).handles[3].is_focused(w)));
    cx.simulate_keystrokes("shift-tab");
    cx.update(|w, cx| {
        assert!(root.read(cx).handles[0].is_focused(w));
        root.update(cx, |form, _| form.intercept = true);
    });
    cx.simulate_keystrokes("enter tab");
    cx.update(|w, cx| assert!(root.read(cx).handles[0].is_focused(w)));
}

#[maui::test]
fn multiline_input_moves_between_visual_rows_and_submits_once(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(Editors::new);
    cx.run_until_parked();
    cx.update(|w, cx| root.read(cx).handles[3].clone().focus(w, cx));
    cx.run_until_parked();
    cx.simulate_input("你好🦀");
    cx.simulate_keystrokes("shift-enter");
    cx.simulate_input("abc");
    cx.simulate_keystrokes("home up");
    cx.simulate_input("A");
    cx.simulate_keystrokes("down end enter");
    cx.update(|_, cx| {
        assert_eq!(root.read(cx).values[3], "A你好🦀\nabc");
        assert_eq!(root.read(cx).submit, ["A你好🦀\nabc"]);
    });
}

#[maui::test]
fn ime_owns_confirmation_and_does_not_survive_blur(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(Editors::new);
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    let mut handler = cx.update(|w, _| w.platform_window.take_input_handler().unwrap());
    handler.replace_and_mark_text_in_range(None, "ni", Some(2..2));
    cx.update(|w, _| w.platform_window.set_input_handler(handler));
    cx.simulate_keystrokes("enter tab");
    cx.update(|w, cx| {
        assert!(root.read(cx).handles[0].is_focused(w));
        root.read(cx).handles[3].clone().focus(w, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-tab");
    let mut handler = cx.update(|w, _| w.platform_window.take_input_handler().unwrap());
    assert_eq!(handler.marked_text_range(), None);
    handler.replace_text_in_range(None, "好");
    cx.update(|w, cx| {
        w.platform_window.set_input_handler(handler);
        assert_eq!(root.read(cx).values[0], "ni好");
    });
}

#[maui::test]
fn grapheme_delete_undo_and_pasted_crlf(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(|_, _| Form::default());
    cx.run_until_parked();
    cx.simulate_click(point(px(20.), px(22.)), Modifiers::none());
    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("a\r\nb👨‍👩‍👧".into())));
    cx.simulate_keystrokes("ctrl-v");
    cx.simulate_keystrokes("backspace");
    cx.update(|_, cx| assert_eq!(root.read(cx).name, "a b"));
    cx.simulate_keystrokes("ctrl-z");
    cx.simulate_input("!");
    cx.update(|_, cx| assert_eq!(root.read(cx).name, "a b👨‍👩‍👧!"));
}

#[maui::test]
fn partial_commit_and_new_preedit_share_one_undo_step(cx: &mut TestAppContext) {
    use crate::HostEdit;
    let (root, cx) = cx.add_window_view(Editors::new);
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    let mut handler = cx.update(|w, _| w.platform_window.take_input_handler().unwrap());
    let snapshot = |text: &str, mark| HostEdit {
        text: text.to_owned(),
        start: text.encode_utf16().count(),
        end: text.encode_utf16().count(),
        mark,
    };
    assert!(snapshot("ni", Some([0, 2])).apply(&mut handler));
    assert!(snapshot("你hao", Some([1, 4])).apply(&mut handler));
    assert_eq!(handler.marked_text_range(), Some(1..4));
    assert!(snapshot("你好", None).apply(&mut handler));
    cx.update(|w, cx| {
        w.platform_window.set_input_handler(handler);
        assert_eq!(root.read(cx).values[0], "你好");
    });
    cx.simulate_keystrokes("ctrl-z");
    cx.update(|_, cx| assert_eq!(root.read(cx).values[0], ""));
}

#[maui::test]
fn late_native_edits_cannot_write_to_a_detached_field(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(Editors::new);
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    let mut old = cx.update(|w, cx| {
        let old = w.platform_window.take_input_handler().unwrap();
        root.read(cx).handles[3].clone().focus(w, cx);
        old
    });
    old.replace_text_in_range(None, "late");
    old.replace_and_mark_text_in_range(None, "old", None);
    old.paste(ClipboardItem::new_string("paste".into()));
    cx.update(|_, cx| assert!(root.read(cx).values.iter().all(String::is_empty)));
}

#[maui::test]
fn wrapped_and_empty_lines_expose_distinct_candidate_and_selection_rects(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(Editors::new);
    cx.run_until_parked();
    cx.update(|w, cx| root.read(cx).handles[3].clone().focus(w, cx));
    cx.run_until_parked();
    cx.update(|_, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(
            "abcdefgh ".repeat(6) + "\r\n\r\n🦀\n",
        ));
    });
    cx.simulate_keystrokes("ctrl-v");
    cx.run_until_parked();
    let mut handler = cx.update(|w, _| w.platform_window.take_input_handler().unwrap());
    let end = handler.text_length_utf16().unwrap();
    assert_eq!(end, 59);
    let rects = handler.selection_bounds_for_range(0..end);
    assert!(rects.len() >= 5, "{rects:?}");
    assert!(rects.windows(2).all(|pair| pair[0].top() < pair[1].top()));
    let last = handler.bounds_for_range(end..end).unwrap();
    let empty = handler.bounds_for_range(55..55).unwrap();
    assert!(empty.top() < last.top());
    assert_eq!(handler.character_index_for_point(last.center()), Some(end));
    cx.update(|w, cx| {
        w.platform_window.set_input_handler(handler);
        assert!(root.read(cx).values[3].ends_with("\n\n🦀\n"));
    });
}

#[maui::test]
fn read_only_and_disabled_fields_do_not_open_the_keyboard(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(Editors::new);
    cx.simulate_accessibility_activation();
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        let fields = w
            .last_a11y_tree_update()
            .unwrap()
            .nodes
            .iter()
            .map(|(_, node)| node)
            .filter(|node| node.role() == crate::Role::TextInput)
            .collect::<Vec<_>>();
        assert_eq!(fields.len(), 3);
        assert!(!fields[0].is_read_only());
        assert!(fields[1].is_disabled());
        assert!(fields[2].is_read_only() && !fields[2].is_disabled());
        assert!(!fields[2].supports_action(crate::accesskit::Action::SetValue));
    });
    cx.run_until_parked();
    cx.simulate_click(point(px(5.), px(80.)), Modifiers::none());
    cx.update(|w, cx| assert!(!root.read(cx).handles[1].is_focused(w)));
    cx.simulate_click(point(px(5.), px(140.)), Modifiers::none());
    cx.update(|w, cx| {
        assert!(root.read(cx).handles[2].is_focused(w));
        assert!(w.platform_window.take_input_handler().is_none());
    });
    cx.simulate_keystrokes("tab");
    cx.update(|w, cx| assert!(root.read(cx).handles[3].is_focused(w)));
}

#[maui::test]
fn disabling_a_focused_field_releases_the_editor_and_preserves_text(cx: &mut TestAppContext) {
    let (root, cx) = cx.add_window_view(Editors::new);
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    cx.simulate_input("已输入");
    cx.update(|_, cx| {
        root.update(cx, |form, cx| {
            form.disable_first = true;
            form.values[2] = "只读".to_owned();
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|w, cx| {
        assert!(!root.read(cx).handles[0].is_focused(w));
        assert!(w.platform_window.take_input_handler().is_none());
        root.read(cx).handles[2].clone().focus(w, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-a ctrl-c ctrl-x backspace ctrl-v");
    cx.update(|_, cx| {
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("只读")
        );
        assert_eq!(root.read(cx).values[2], "只读");
        assert_eq!(root.read(cx).values[0], "已输入");
    });
    cx.simulate_keystrokes("shift-tab");
    cx.update(|w, cx| assert!(root.read(cx).handles[3].is_focused(w)));
}

#[maui::test]
fn editor_reuses_shaping_for_selection_and_invalidates_on_layout_or_content_changes(
    cx: &mut TestAppContext,
) {
    struct Notes {
        text: String,
        width: f32,
        font: f32,
        tracking: f32,
        hint: &'static str,
    }
    impl Render for Notes {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(self.width))
                .h(px(110.))
                .text_size(px(self.font))
                .letter_spacing(px(self.tracking))
                .child(
                    TextField::new("notes", self.text.clone(), |_, _| {})
                        .multiline(true)
                        .placeholder(self.hint),
                )
        }
    }
    let (root, cx) = cx.add_window_view(|_, _| Notes {
        text: "Line\n".repeat(1000),
        width: 300.,
        font: 16.,
        tracking: 0.,
        hint: "Notes",
    });
    cx.run_until_parked();
    let initial = layout::SHAPE_CALLS.get();
    cx.simulate_click(point(px(33.), px(40.)), Modifiers::none());
    cx.simulate_keystrokes("right down shift-down ctrl-a");
    cx.run_until_parked();
    assert_eq!(layout::SHAPE_CALLS.get(), initial);
    for change in [
        (|s: &mut Notes| s.text.replace_range(..4, "Same")) as fn(&mut Notes),
        |s| s.width = 110.,
        |s| s.font = 22.,
        |s| s.tracking = 0.5,
        |s| s.text.clear(),
        |s| s.hint = "Title",
    ] {
        let before = layout::SHAPE_CALLS.get();
        cx.update(|_, cx| {
            root.update(cx, |s, cx| {
                change(s);
                cx.notify()
            })
        });
        cx.run_until_parked();
        assert_eq!(layout::SHAPE_CALLS.get(), before + 1);
    }
}

#[maui::test]
fn inert_subtrees_keep_layout_but_pass_through_input_and_focus(cx: &mut TestAppContext) {
    use crate::Role;
    struct Screen(u32, crate::FocusHandle);
    impl Render for Screen {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let ghost = |id| {
                pressable(id, Role::Button, "Closing", false, |_, _, _| {
                    panic!("closing control took input")
                })
                .w_full()
                .h(px(50.))
                .occlude()
            };
            div()
                .relative()
                .flex()
                .flex_col()
                .w(px(240.))
                .h(px(160.))
                .child(inert(scope(42, ghost("first"))))
                .child(
                    pressable(
                        "next",
                        Role::Button,
                        "Next",
                        false,
                        cx.listener(|s, _, _, cx| {
                            s.0 += 1;
                            cx.notify();
                        }),
                    )
                    .track_focus(&self.1)
                    .w_full()
                    .h(px(50.)),
                )
                .child(inert(
                    div().absolute().top(px(50.)).w_full().child(ghost("cover")),
                ))
        }
    }
    let (screen, cx) = cx.add_window_view(|_, cx| Screen(0, cx.focus_handle().tab_stop(true)));
    cx.simulate_accessibility_activation();
    cx.simulate_keystrokes("tab");
    cx.update(|w, cx| assert!(screen.read(cx).1.is_focused(w)));
    cx.simulate_click(point(px(24.), px(75.)), Modifiers::none());
    cx.run_until_parked();
    cx.update(|w, cx| {
        assert_eq!(screen.read(cx).0, 1);
        w.draw(cx).clear(cx);
        let nodes = &w.last_a11y_tree_update().unwrap().nodes;
        assert!(nodes.iter().any(|(_, n)| n.label() == Some("Next")));
        assert!(!nodes.iter().any(|(_, n)| n.label() == Some("Closing")));
    });
}

#[crate::test]
fn host_text_scale_updates_open_windows(cx: &mut crate::TestAppContext) {
    struct Label;
    impl crate::Render for Label {
        fn render(
            &mut self,
            _: &mut crate::Window,
            _: &mut crate::Context<Self>,
        ) -> impl crate::IntoElement {
            crate::div()
        }
    }
    let (_, cx) = cx.add_window_view(|_, _| Label);
    for scale in [1.5, 2., 1.] {
        cx.platform_window()
            .simulate_preferences_change(crate::SystemPreferences {
                text_scale: scale,
                ..Default::default()
            });
        cx.run_until_parked();
        cx.update(|w, cx| {
            assert_eq!(cx.text_scale_factor(), scale);
            assert_eq!(w.system_preferences().text_scale, scale);
        });
    }
}

#[test]
fn steps_include_short_final_intervals_in_both_directions() {
    let range = ValueRange::new(1., 10.).step(4.);
    assert_eq!(range.step_by(10., -1), 9.);
    assert_eq!(range.step_by(9., 1), 10.);
    assert_eq!(range.step_by(10., -2), 5.);
    assert_eq!(range.step_by(1., -1), 1.);
    assert_eq!(range.step_by(f64::NAN, 1), 5.);
    let decimal = ValueRange::new(0., 0.07).step(0.01);
    assert_eq!(decimal.step_by(0.07, -1), 0.06);
    assert_eq!(decimal.step_by(0.06, 1), 0.07);
}

#[maui::test]
fn accessibility_click_targets_the_node_even_when_its_center_is_covered(cx: &mut TestAppContext) {
    #[derive(Default)]
    struct Buttons(Vec<&'static str>);
    impl Render for Buttons {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let state = cx.entity();
            let button = |label: &'static str| {
                pressable(
                    label,
                    crate::Role::Button,
                    label,
                    false,
                    cx.listener(move |s, _, _, _| s.0.push(label)),
                )
                .absolute()
                .top_0()
                .left_0()
                .size(px(60.))
            };
            div()
                .size_full()
                .child(button("covered"))
                .child(
                    button("explicit").on_a11y_action(accesskit::Action::Click, move |_, _, cx| {
                        state.update(cx, |s, _| s.0.push("custom"))
                    }),
                )
                .child(button("disabled").aria_disabled(true))
                .child(button("top").occlude())
        }
    }
    let (buttons, cx) = cx.add_window_view(|_, _| Buttons::default());
    cx.simulate_accessibility_activation();
    for name in ["covered", "explicit", "disabled"] {
        let id = cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let (id, node) = w
                .last_a11y_tree_update()
                .unwrap()
                .nodes
                .iter()
                .find(|(_, node)| node.label() == Some(name))
                .unwrap();
            assert_eq!(
                node.supports_action(accesskit::Action::Click),
                name != "disabled"
            );
            *id
        });
        cx.simulate_accessibility_action(id, accesskit::Action::Click, None);
        cx.run_until_parked();
    }
    cx.update(|_, cx| assert_eq!(buttons.read(cx).0, ["covered", "custom"]));
}

use maui::{Window, div, prelude::*, px, rgb};
use maui_platform_mp_wechat::{Event, Host, Navigation, Page, Session, Value, json};

#[derive(Default)]
struct Counter(usize);
impl Render for Counter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("increment")
                    .role(maui::Role::Button)
                    .aria_label("Add")
                    .w(px(120.))
                    .h(px(60.))
                    .bg(rgb(0x165de8))
                    .child(format!("Count {}", self.0))
                    .on_click(cx.listener(|counter, _, _, cx| {
                        counter.0 += 1;
                        cx.notify();
                    })),
            )
    }
}
impl Page for Counter {
    fn event(&mut self, event: Event, host: &mut Host) {
        if let Event::Loaded { ref query, .. } = event
            && query["navigate"] == true
        {
            assert_eq!(host.route().as_str(), "pages/index/index");
            host.navigate(Navigation::Push("/details/index"));
        }
        if let Event::Reply {
            result: Ok(value), ..
        } = event
            && value == "ready"
        {
            self.0 = 5;
        }
    }
}
fn send<P: Page>(s: &mut Session<P>, kind: u32, a: u32, b: u32, value: Value) {
    let buf = serde_json::to_string(&value)
        .unwrap()
        .encode_utf16()
        .collect::<Vec<_>>();
    s.input(buf.len()).unwrap().copy_from_slice(&buf);
    s.dispatch(kind, a, b).unwrap();
}
fn text<P: Page>(s: &Session<P>) -> String {
    s.instances()
        .iter()
        .filter(|v| v[8] >= 0.)
        .filter_map(|v| char::from_u32(v[8] as u32))
        .collect()
}
fn tap(s: &mut Session<Counter>, x: u32, y: u32) {
    s.dispatch(9, x * 64, y * 64).unwrap();
    s.dispatch(11, x * 64, y * 64).unwrap();
}
#[test]
fn window_handles_touch_and_resize_at_device_scale() {
    let mut s = Session::<Counter>::default();
    send(&mut s, 1, 360, 640, json!({"scale":2.0}));
    assert_eq!(text(&s), "Count0");
    assert_eq!(&s.instances()[0][..4], &[240., 580., 240., 120.]);
    tap(&mut s, 8, 12);
    assert_eq!(text(&s), "Count0");
    tap(&mut s, 180, 320);
    assert_eq!(text(&s), "Count1");
    send(&mut s, 4, 600, 300, json!(1.));
    assert_eq!(&s.instances()[0][..4], &[240., 120., 120., 60.]);
    tap(&mut s, 300, 150);
    assert_eq!(text(&s), "Count2");
}
#[test]
fn page_lifecycle_keeps_requests_and_instances_isolated() {
    let mut s = Session::<Counter>::default();
    send(
        &mut s,
        1,
        360,
        640,
        json!({"query":{"navigate":true},"route":"pages/index/index"}),
    );
    let out: Value = serde_json::from_str(&String::from_utf16(s.output()).unwrap()).unwrap();
    let call = &out["calls"][0];
    assert_eq!(call["options"]["url"], "/details/index");
    let id = call["id"].as_u64().unwrap() as u32;
    send(&mut s, 6, id, 0, json!("ready"));
    assert_eq!(text(&s), "Count5");
    s.dispatch(8, 0, 0).unwrap();
    assert!(s.dispatch(2, 0, 0).is_err());
    assert!(s.dispatch(20, 0, 0).is_err());
    assert!(s.input(524289).is_none());
}

#[derive(Default)]
struct Feed {
    frames: usize,
}
impl Page for Feed {}
impl Render for Feed {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frames += 1;
        if self.frames < 3 {
            window.request_animation_frame()
        }
        let frame = self.frames;
        maui::uniform_list(
            "feed",
            10_000,
            cx.processor(move |_, range: std::ops::Range<usize>, _, _| {
                assert!(range.len() < 100, "only visible rows should be rendered");
                range
                    .map(|i| div().h(px(32.)).child(format!("F{frame}R{i}")))
                    .collect()
            }),
        )
        .size_full()
    }
}
#[test]
fn window_schedules_next_frames_and_virtualizes_long_lists() {
    let mut s = Session::<Feed>::default();
    s.input(2).unwrap().copy_from_slice(&[123, 125]);
    s.dispatch(1, 320, 240).unwrap();
    assert!(s.wake_in().is_some());
    for _ in 0..3 {
        s.dispatch(5, 0, 0).unwrap();
    }
    let glyphs = s
        .instances()
        .iter()
        .filter(|v| v[8] >= 0.)
        .filter_map(|v| char::from_u32(v[8] as u32))
        .collect::<String>();
    assert!(glyphs.contains("F3R0"), "{glyphs}");
    assert!(!glyphs.contains("R9999"));
    assert_eq!(s.wake_in(), None);
}

#[test]
fn page_visibility_is_independent_of_application_lifecycle() {
    use maui::AppLifecyclePhase::*;
    thread_local! {static EVENTS:std::cell::RefCell<Vec<maui::AppLifecyclePhase>> = const {std::cell::RefCell::new(Vec::new())};}
    #[derive(Default)]
    struct Probe(bool);
    impl Page for Probe {}
    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            if !self.0 {
                self.0 = true;
                let app: &maui::App = cx;
                app.on_app_lifecycle(|phase, _| EVENTS.with_borrow_mut(|v| v.push(phase)))
                    .detach();
            }
            div()
        }
    }
    let mut session = Session::<Probe>::default();
    let mut send = |event, a, b, value: Value| {
        let units = value.to_string().encode_utf16().collect::<Vec<_>>();
        session.input(units.len()).unwrap().copy_from_slice(&units);
        session.dispatch(event, a, b).unwrap();
    };
    send(1, 320, 640, json!({"scale":1}));
    send(2, 0, 0, Value::Null);
    send(3, 0, 0, Value::Null);
    EVENTS.with_borrow(|events| assert!(events.is_empty()));
    for value in [true, true, false, false, true] {
        send(18, 0, 0, json!({"type":"active","value":value}));
    }
    EVENTS.with_borrow(|events| {
        assert_eq!(
            *events,
            [Foreground, Active, Inactive, Background, Foreground, Active]
        )
    });
}

#[test]
fn changing_host_capabilities_refreshes_an_idle_view() {
    use maui::{CapabilityStatus, WindowCapabilities as Caps};
    #[derive(Default)]
    struct Probe;
    impl Page for Probe {}
    impl Render for Probe {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            assert!(window.supports(Caps::TEXT_ENTRY | Caps::SOFT_KEYBOARD));
            assert_eq!(
                window.capability_status(Caps::TEXT_INPUT),
                CapabilityStatus::Unsupported
            );
            let paste = window.supports(Caps::TEXT_ENTRY | Caps::CLIPBOARD);
            div().child(if paste { "Paste" } else { "Type" })
        }
    }

    let mut session = Session::<Probe>::default();
    send(&mut session, 1, 320, 640, json!({"scale": 1}));
    assert_eq!(text(&session), "Type");
    for (value, expected) in [(true, "Paste"), (false, "Type")] {
        send(
            &mut session,
            18,
            0,
            0,
            json!({"type": "settings", "clipboard": value}),
        );
        session.dispatch(5, 0, 0).unwrap();
        assert_eq!(text(&session), expected);
    }
}

#[derive(Default)]
struct Fields([String; 2]);

impl Page for Fields {}

impl Render for Fields {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut view = div().flex().flex_col().justify_end().size_full();
        for i in 0..2 {
            let owner = cx.entity().downgrade();
            view = view.child(div().h(px(44.)).w_full().flex_shrink_0().child(
                maui::ui::input_with_configuration(
                    ("key", i),
                    self.0[i].clone(),
                    format!("Field{i}"),
                    maui::TextInputConfiguration {
                        input_action: if i == 0 {
                            maui::TextInputAction::Next
                        } else {
                            maui::TextInputAction::Previous
                        },
                        ..Default::default()
                    },
                    move |v, cx| {
                        let _ = owner.update(cx, |this, cx| {
                            this.0[i] = v;
                            cx.notify()
                        });
                    },
                    w,
                    cx,
                ),
            ));
        }
        view
    }
}
fn focus_field(s: &mut Session<Fields>, y: u32) -> Value {
    s.dispatch(9, 32 * 64, y * 64).unwrap();
    s.dispatch(11, 32 * 64, y * 64).unwrap();
    let packet: Value = serde_json::from_str(&String::from_utf16(s.output()).unwrap()).unwrap();
    packet["editor"].clone()
}
#[test]
fn editor_events_are_scoped_to_the_original_focus() {
    let mut s = Session::<Fields>::default();
    send(&mut s, 1, 360, 640, json!({"scale":1}));
    let first = focus_field(&mut s, 572)["session"].as_u64().unwrap() as u32;
    let second = focus_field(&mut s, 618)["session"].as_u64().unwrap() as u32;
    assert_ne!(first, second);
    send(&mut s, 13, 0, second, json!("second"));
    s.dispatch(14, 0, first).unwrap();
    send(&mut s, 13, 0, first, json!("late"));
    assert!(text(&s).contains("second"));
    send(&mut s, 13, 0, second, json!("accepted"));
    s.dispatch(14, 0, second).unwrap();
    send(&mut s, 13, 0, second, json!("late"));
    assert!(text(&s).contains("accepted"));
    let reopened = focus_field(&mut s, 618)["session"].as_u64().unwrap() as u32;
    assert_ne!(second, reopened);
    s.dispatch(3, 0, 0).unwrap();
    s.dispatch(2, 0, 0).unwrap();
    send(&mut s, 13, 0, reopened, json!("late"));
    assert!(text(&s).contains("accepted"));
}
#[test]
fn bottom_field_moves_above_keyboard_and_returns_after_dismissal() {
    let mut s = Session::<Fields>::default();
    send(&mut s, 1, 360, 640, json!({"scale":1}));
    let _ = focus_field(&mut s, 618);
    let last_y = |s: &Session<Fields>| {
        s.instances()
            .iter()
            .filter(|v| v[8] >= 0.)
            .map(|v| v[1] as i32)
            .max()
            .unwrap()
    };
    let original = last_y(&s);
    assert!(original > 560);
    for ime in [210, 270, 0] {
        send(
            &mut s,
            18,
            0,
            0,
            json!({"type":"settings","insets":true,"ime":ime,"top":24}),
        );
        s.dispatch(5, 0, 0).unwrap();
        assert_eq!(last_y(&s), original - ime);
    }
}

#[derive(Default)]
struct ScrollForm<const AVOID: bool>;
impl<const AVOID: bool> Page for ScrollForm<AVOID> {}
impl<const AVOID: bool> Render for ScrollForm<AVOID> {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        w.set_keyboard_avoidance(AVOID);
        let space = |height| div().h(px(height)).flex_shrink_0();
        let field = maui::ui::input("nested", "".to_owned(), "Test".into(), |_, _| {}, w, cx);
        div()
            .id("outer")
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .child(space(220.))
            .child(
                div()
                    .id("inner")
                    .flex()
                    .flex_col()
                    .h(px(400.))
                    .flex_shrink_0()
                    .overflow_y_scroll()
                    .child(space(356.))
                    .child(space(44.).child(field))
                    .child(space(80.)),
            )
    }
}

#[test]
fn focused_field_scrolls_through_nested_containers_unless_managed_by_app() {
    fn position<const AVOID: bool>() -> (i32, i32, i32) {
        let mut s = Session::<ScrollForm<AVOID>>::default();
        send(&mut s, 1, 360, 640, json!({"scale":1}));
        s.dispatch(9, 32 * 64, 598 * 64).unwrap();
        s.dispatch(11, 32 * 64, 598 * 64).unwrap();
        let pos = |s: &Session<ScrollForm<AVOID>>| {
            s.instances()
                .iter()
                .find(|v| v[8] == ('T' as u32) as f32)
                .map(|v| v[1] as i32)
                .unwrap_or(-1)
        };
        let original = pos(&s);
        let mut resize = |ime| {
            send(
                &mut s,
                18,
                0,
                0,
                json!({"type":"settings","insets":true,"ime":ime}),
            );
            for _ in 0..3 {
                s.dispatch(5, 0, 0).unwrap();
            }
            pos(&s)
        };
        (original, resize(260), resize(0))
    }
    let (original, visible, restored) = position::<true>();
    assert!(original > 550);
    assert!(
        (0..370).contains(&visible),
        "before {original}, after {visible}"
    );
    assert_eq!(restored, original);
    assert_eq!(position::<false>(), (original, original, original));
}

#[derive(Default)]
struct ListEditor;
impl Page for ListEditor {}
impl Render for ListEditor {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        maui::uniform_list("fields", 10_000, |range, w, cx| {
            range
                .map(|ix| {
                    let row = div().h(px(44.)).w_full();
                    if ix == 13 {
                        row.child(maui::ui::input(
                            "editor",
                            "".to_owned(),
                            "Focus".into(),
                            |_, _| {},
                            w,
                            cx,
                        ))
                    } else {
                        row
                    }
                })
                .collect::<Vec<_>>()
        })
        .size_full()
    }
}

#[test]
fn virtualized_row_stays_mounted_while_keyboard_animates() {
    check_focused_row::<ListEditor>();
}

struct VariableList(maui::ListState);

impl Default for VariableList {
    fn default() -> Self {
        Self(maui::ListState::new(
            10_000,
            maui::ListAlignment::Top,
            px(0.),
        ))
    }
}

impl Page for VariableList {}

impl Render for VariableList {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        maui::list(self.0.clone(), |i, w, cx| {
            let row = div().w_full().h(px(if i % 2 == 0 { 40. } else { 48. }));
            if i == 13 {
                row.child(maui::ui::input(
                    "editor",
                    String::new(),
                    "Focus".into(),
                    |_, _| {},
                    w,
                    cx,
                ))
                .into_any_element()
            } else {
                row.into_any_element()
            }
        })
        .size_full()
    }
}

#[test]
fn variable_height_row_keeps_its_editor_when_the_keyboard_opens() {
    check_focused_row::<VariableList>();
}

fn check_focused_row<P: Page>() {
    let mut s = Session::<P>::default();
    send(&mut s, 1, 360, 640, json!({"scale":1}));
    s.dispatch(9, 32 * 64, 594 * 64).unwrap();
    s.dispatch(11, 32 * 64, 594 * 64).unwrap();
    assert!(text(&s).contains("Focus"));
    let first: Value = serde_json::from_str(&String::from_utf16(s.output()).unwrap()).unwrap();
    let session = first["editor"]["session"].as_u64().expect("focused editor");
    for ime in [260, 300, 210, 0] {
        send(
            &mut s,
            18,
            0,
            0,
            json!({"type":"settings","insets":true,"ime":ime}),
        );
        if !s.output().is_empty() {
            let packet: Value =
                serde_json::from_str(&String::from_utf16(s.output()).unwrap()).unwrap();
            if let Some(editor) = packet.get("editor") {
                assert_eq!(
                    editor["session"], session,
                    "editor was dismissed or replaced"
                );
            }
        }
        s.dispatch(5, 0, 0).unwrap();
        let instances = s.instances();
        let field = instances
            .iter()
            .find(|v| v[8] == ('F' as u32) as f32)
            .expect("focused row was recycled");
        assert!(field[1] >= 0. && field[1] + 16. <= (640 - ime) as f32);
    }
}

#[test]
fn hidden_pages_ignore_pointer_and_accessibility_actions_until_active() {
    let mut s = Session::<Counter>::default();
    send(&mut s, 1, 360, 640, json!({"scale":1}));
    let initial: Value = serde_json::from_str(&String::from_utf16(s.output()).unwrap()).unwrap();
    let button = initial["semantics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["click"] == true)
        .unwrap();
    let click = |s: &mut Session<Counter>| {
        send(s, 18, 0, 0, json!({"type":"semantics","id":button["id"]}));
        for phase in [9, 11] {
            send(s, 19, 180 * 64, 320 * 64, json!({"phase":phase,"id":1}));
        }
    };
    s.dispatch(3, 0, 0).unwrap();
    click(&mut s);
    send(&mut s, 18, 0, 0, json!({"type":"active","value":false}));
    s.dispatch(2, 0, 0).unwrap();
    click(&mut s);
    send(&mut s, 18, 0, 0, json!({"type":"active","value":true}));
    s.dispatch(5, 0, 0).unwrap();
    assert_eq!(text(&s), "Count0");
    click(&mut s);
    s.dispatch(5, 0, 0).unwrap();
    assert_eq!(text(&s), "Count2");
}

#[test]
fn confirm_traverses_fields_and_late_edits_cannot_follow_focus() {
    let mut s = Session::<Fields>::default();
    send(&mut s, 1, 360, 640, json!({"scale":1}));
    let packet = |s: &Session<Fields>| {
        let value: Value = serde_json::from_str(&String::from_utf16(s.output()).unwrap()).unwrap();
        value["editor"].clone()
    };
    let first = focus_field(&mut s, 572);
    assert_eq!(first["action"], "next");
    let old = first["session"].as_u64().unwrap() as u32;
    // A cursor inside a surrogate pair invalidates the entire confirmation.
    send(&mut s, 20, 2, old, json!("🦀"));
    assert!(
        s.output().is_empty(),
        "invalid confirmation caused a state change"
    );
    send(&mut s, 20, 4, old, json!("one"));
    let second = packet(&s);
    assert_eq!(second["text"], "");
    let next = second["session"].as_u64().unwrap() as u32;
    assert_ne!(old, next);
    send(&mut s, 20, 6, old, json!("stale"));
    send(&mut s, 20, 4, next, json!("two"));
    let again = packet(&s);
    assert_eq!(again["text"], "one");
    assert_ne!(again["session"], first["session"]);
    assert!(text(&s).contains("two"));
}

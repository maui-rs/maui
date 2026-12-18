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
fn send(s: &mut Session<Counter>, kind: u32, a: u32, b: u32, value: Value) {
    let buf = serde_json::to_string(&value)
        .unwrap()
        .encode_utf16()
        .collect::<Vec<_>>();
    s.input(buf.len()).unwrap().copy_from_slice(&buf);
    s.dispatch(kind, a, b).unwrap();
}
fn text(s: &Session<Counter>) -> String {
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
    let mut s = Session::default();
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
    let mut s = Session::default();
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

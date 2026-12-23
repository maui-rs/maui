use ::__PACKAGE__::DeviceInfo;
use maui::{Window, div, prelude::*, px, rgb};

#[derive(Default)]
pub struct AppView {
    platform: Option<String>,
}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = self.platform.get_or_insert_with(|| {
            let Some(info) = cx.service::<dyn DeviceInfo>() else {
                return "Service unavailable".to_owned();
            };
            cx.spawn(async move |this, cx| {
                let mut label = info.device_platform().await.unwrap_or_else(|error| error);
                if let Some(level) = info.system_level() {
                    label.push_str(&format!(" ({level})"));
                }
                let _ = this.update(cx, |view, cx| {
                    view.platform = Some(label);
                    cx.notify();
                });
            })
            .detach();
            "Loading…".to_owned()
        });
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0xf4f6fb))
            .text_size(px(24.))
            .text_color(rgb(0x165de8))
            .child(label.clone())
    }
}

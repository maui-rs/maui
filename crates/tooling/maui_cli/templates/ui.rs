use maui::prelude::*;
use maui::{Window, div, px, rgb};

#[derive(Default)]
pub struct Counter(u32);

impl Counter {
    pub(crate) fn increment(&mut self) {
        self.0 += 1;
    }
}

impl Render for Counter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0xf4f6fb))
            .child(
                div()
                    .id("increment")
                    .cursor_pointer()
                    .rounded(px(12.))
                    .bg(rgb(0x165de8))
                    .px(px(24.))
                    .py(px(16.))
                    .text_size(px(20.))
                    .text_color(rgb(0xffffff))
                    .child(format!("MAUI  +  {}", self.0))
                    .on_click(cx.listener(|counter, _, _, cx| {
                        counter.increment();
                        cx.notify();
                    })),
            )
    }
}

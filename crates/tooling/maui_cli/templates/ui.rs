use maui::prelude::*;
use maui::{Window, div, px, rgb};

#[derive(Default)]
pub struct Counter {
    count: u32,
    focus: Option<maui::FocusHandle>,
}

impl Counter {
    pub(crate) fn increment(&mut self) {
        self.count += 1;
    }
}

impl Render for Counter {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.get_or_insert_with(|| {
            let focus = cx.focus_handle().tab_stop(true);
            window.focus(&focus, cx);
            focus
        });
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0xf4f6fb))
            .child(
                div()
                    .id("increment")
                    .role(maui::accesskit::Role::Button)
                    .aria_label(format!("MAUI + {}", self.count))
                    .track_focus(focus)
                    .cursor_pointer()
                    .rounded(px(12.))
                    .bg(rgb(0x165de8))
                    .px(px(24.))
                    .py(px(16.))
                    .text_size(px(20.))
                    .text_color(rgb(0xffffff))
                    .child(format!("MAUI  +  {}", self.count))
                    .on_click(cx.listener(|counter, _, _, cx| {
                        counter.increment();
                        cx.notify();
                    })),
            )
    }
}

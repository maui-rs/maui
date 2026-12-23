use maui::{Window, div, prelude::*, px, rgb, ui::input, uniform_list};

#[derive(Default)]
pub struct AppView {
    pub name: String,
    pub detail: bool,
    pub opened: bool,
    enabled: bool,
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.entity().downgrade();
        let field = input(
            "name",
            self.name.clone(),
            "Name".into(),
            move |value, cx| {
                let _ = owner.update(cx, |form, cx| {
                    form.name = value;
                    cx.notify();
                });
            },
            window,
            cx,
        );
        let row = || {
            div()
                .flex()
                .items_center()
                .px(px(12.))
                .h(px(48.))
                .flex_shrink_0()
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0xf4f6fb))
            .child(row().bg(rgb(0xffffff)).child(field))
            .child(
                row()
                    .id("toggle")
                    .child(if self.enabled { "On" } else { "Off" })
                    .on_click(cx.listener(|form, _, _, cx| {
                        form.enabled = !form.enabled;
                        cx.notify()
                    })),
            )
            .child(
                row()
                    .id("navigate")
                    .child(if self.detail { "Back" } else { "Details" })
                    .on_click(cx.listener(|form, _, _, cx| form.navigate(cx))),
            )
            .child(row().child(format!("{} {} {}", self.name, self.enabled, self.opened)))
            .child(
                uniform_list(
                    "related",
                    10_000,
                    cx.processor(|_, range: std::ops::Range<usize>, _, _| {
                        range
                            .map(|i| div().h(px(32.)).child(format!("Related {i}")))
                            .collect()
                    }),
                )
                .flex_1(),
            )
    }
}

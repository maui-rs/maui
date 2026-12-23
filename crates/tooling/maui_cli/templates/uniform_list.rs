use maui::{Window, div, prelude::*, px, rgb, uniform_list};

#[derive(Default)]
pub struct AppView {}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        uniform_list("rows", 10_000, |visible, _, _| {
            visible
                .map(|index| {
                    div()
                        .id(index)
                        .h(px(44.))
                        .px(px(16.))
                        .flex()
                        .items_center()
                        .bg(rgb(if index % 2 == 0 { 0xffffff } else { 0xf4f6fb }))
                        .text_color(rgb(0x172033))
                        .child(format!("Row {}", index + 1))
                })
                .collect::<Vec<_>>()
        })
        .size_full()
    }
}

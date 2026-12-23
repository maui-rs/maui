use maui::{Window, div, prelude::*, rgb};

#[derive(Default)]
pub struct AppView {}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x172033))
            .child("Hello, world!")
    }
}

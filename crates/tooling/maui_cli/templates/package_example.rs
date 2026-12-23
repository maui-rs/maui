use ::__PACKAGE__::greeting;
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
            .bg(rgb(0xf4f6fb))
            .child(greeting("MAUI"))
    }
}

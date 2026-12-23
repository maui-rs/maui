use maui::{Window, div, prelude::*};

#[derive(Default)]
pub struct AppView {}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

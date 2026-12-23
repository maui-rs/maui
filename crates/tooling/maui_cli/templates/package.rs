use maui::{div, prelude::*, px, rgb};

/// A greeting that can be used in any MAUI view.
pub fn greeting(name: &str) -> impl IntoElement {
    div()
        .text_size(px(24.))
        .text_color(rgb(0x165de8))
        .child(format!("Hello, {name}!"))
}

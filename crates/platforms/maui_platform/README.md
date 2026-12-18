# maui_platform

This crate selects the MAUI backend for the current build target. On desktop,
`maui_platform::application()` creates the application that runs the event loop
and opens windows, keeping platform setup out of your views.

[Explore the MAUI project](https://github.com/rust-maui/maui): Multi-platform App UI for Rust

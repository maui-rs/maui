# maui_platform_android

This crate connects the Android host's native window to MAUI's GPU renderer. Its
`AndroidWindow` handle retains the underlying `ANativeWindow` while the renderer
uses it and releases that reference when the last handle is dropped.

[Explore the MAUI project](https://github.com/rust-maui/maui): Multi-platform App UI for Rust

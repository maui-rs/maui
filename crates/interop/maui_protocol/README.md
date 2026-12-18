# maui_protocol

This crate decodes the binary commands that language bindings send to MAUI. It
checks batch lengths, node identifiers and command arguments while borrowing
text directly from the input buffer to avoid unnecessary copies.

[Explore the MAUI project](https://github.com/rust-maui/maui): Multi-platform App UI for Rust

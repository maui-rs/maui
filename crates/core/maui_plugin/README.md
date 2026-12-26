# maui_plugin

The MAUI plugin SDK lets you define a service as a Rust trait and register a
different implementation for each platform. Apps use the same interface on every
target to call asynchronous methods and subscribe to events.

Use `Services::events` for bounded subscriptions and `Services::on_lifecycle`
for app state changes. A failed registration or shutdown closes subscriptions
and cancels pending adapter calls.

Enable `host` for platform requests and `test-support` in development
dependencies for `host::testing::MockHost`. The `swiftpm` feature provides a
Cargo build helper for Swift packages.

[Explore the MAUI project](https://github.com/maui-rs/maui): Multi-platform App UI for Rust

# maui_cli

The `maui` command creates apps, libraries and platform plugins, checks your development environment
and runs apps on connected devices. Install it with `cargo install maui_cli`,
then run `maui create hello_maui` to start a project.

In the app directory, use `maui devices` to list targets and `maui run` to start the app.
Select a browser or device with `maui run -d edge` or `maui run -d emulator-5554`.
From a library root, run the example with `maui run --manifest-path example/Cargo.toml`.

During a debug run, press `r` or `R` to rebuild and restart the app or refresh the same browser tab.
Both keys reset in-memory state. Press `h` for help or `q` to quit.
Use `maui build --watch` to rebuild on save without launching the app.

[Explore the MAUI project](https://github.com/maui-rs/maui): Multi-platform App UI for Rust

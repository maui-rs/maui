# maui_cli

The `maui` command creates apps, libraries and platform plugins, checks your development environment
and runs apps on connected devices. Install it with `cargo install maui_cli`,
then run `maui create hello_maui` to start a project.

## Development

Run these commands from an app directory. From a library root, add `--manifest-path example/Cargo.toml` to `run` or `build`.

```sh
maui run
maui devices
maui run -d edge
maui run -d emulator-5554
```

Use `-d edge` or `-d chrome` to open the preview in that browser. With `-d web` or `-d web-server`, open the printed URL yourself.

In a debug terminal, press `r` or `R` to rebuild and restart the app or refresh the same browser tab.
Both reset in-memory state. Press `h` for help or `q` to quit. The keys work without Enter.
Use `--no-hot` to leave standard input available to the app, or `--hot` to enable commands over a pipe.

Use `maui build --watch` to rebuild on save without launching an app.

[Explore the MAUI project](https://github.com/maui-rs/maui): Multi-platform App UI for Rust

# MAUI

English · [简体中文](https://github.com/rust-maui/maui/blob/main/README-ZH.md)

**Multi-platform App UI for Rust, built on GPUI**

- **High performance** — MAUI draws text, images and vector paths in batches on the GPU.
- **On-demand rendering** — MAUI redraws only when needed to reduce resource use at idle.
- **Native extensions** — Call native APIs through type-safe Rust plugins.
- **Cross-platform support** — One set of Rust views runs on desktop, mobile, the web and Mini Programs.

## Platform support

| Platform | Minimum OS version | Other requirements |
| --- | --- | --- |
| [macOS](https://github.com/rust-maui/maui/blob/main/docs/src/platforms/macos.md) | 12.0+ | Metal |
| [Windows](https://github.com/rust-maui/maui/blob/main/docs/src/platforms/windows.md) | 10+ | Direct3D 11 |
| [Linux](https://github.com/rust-maui/maui/blob/main/docs/src/platforms/linux.md) | — | Wayland or X11 |
| [FreeBSD](https://github.com/rust-maui/maui/blob/main/docs/src/platforms/freebsd.md) | — | Wayland or X11 |
| [iOS / iPadOS](https://github.com/rust-maui/maui/blob/main/docs/src/platforms/ios.md) | 15.0+ | Metal |
| [Android](https://github.com/rust-maui/maui/blob/main/docs/src/platforms/android.md) | API 21+ | Vulkan or OpenGL ES 3.0 |
| [HarmonyOS](https://github.com/rust-maui/maui/blob/main/docs/src/platforms/harmonyos.md) | API 22+ | Vulkan or OpenGL ES |
| [Web](https://github.com/rust-maui/maui/blob/main/docs/src/platforms/web.md) | — | WebGPU or WebGL2 |
| [WeChat Mini Program](https://github.com/rust-maui/maui/blob/main/docs/src/platforms/mp-wechat.md) | — | Base library 3.7.1+ |

## Quick start

Install [Rust 1.95+](https://rustup.rs/) and the [build tools for your OS](https://github.com/rust-maui/maui/blob/main/docs/src/quick-start.md).

```sh
cargo install maui_cli
maui create hello_maui
cd hello_maui
maui run
```

## A view in Rust

Try this simplified version of the counter in `src/ui.rs`.

```rust
use maui::{Window, div, prelude::*};

#[derive(Default)]
pub struct Counter(u32);

impl Render for Counter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("counter")
            .cursor_pointer()
            .child(format!("Count {}", self.0))
            .on_click(cx.listener(|counter, _, _, cx| {
                counter.0 += 1;
                cx.notify();
            }))
    }
}
```

## Plugins and language bindings

- [Build a platform plugin](https://github.com/rust-maui/maui/blob/main/docs/src/extensions.md)
- [Use MAUI from Python through the C API](https://github.com/rust-maui/maui/blob/main/docs/src/ffi.md)

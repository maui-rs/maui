# MAUI

English · [简体中文](https://github.com/maui-rs/maui/blob/main/README-ZH.md)

**Multi-platform App UI for Rust, built on GPUI**

- **High performance** — MAUI draws text, images and vector paths in batches on the GPU.
- **On-demand rendering** — MAUI redraws only when needed to reduce resource use at idle.
- **Native extensions** — Call native APIs through type-safe Rust plugins.
- **Cross-platform support** — One set of Rust views runs on desktop, mobile, the web and Mini Programs.

## Platform support

| Platform | Minimum OS version | Other requirements |
| --- | --- | --- |
| [macOS](https://maui.rs/docs/platforms/macos/) | 12.0+ | Metal |
| [Windows](https://maui.rs/docs/platforms/windows/) | 10+ | Direct3D |
| [Linux](https://maui.rs/docs/platforms/linux/) | — | X11 / Wayland |
| [FreeBSD](https://maui.rs/docs/platforms/freebsd/) | — | X11 / Wayland |
| [iOS / iPadOS](https://maui.rs/docs/platforms/ios/) | 15.0+ | Metal |
| [Android](https://maui.rs/docs/platforms/android/) | API 21+ | Vulkan / OpenGL ES |
| [HarmonyOS](https://maui.rs/docs/platforms/harmonyos/) | API 22+ | Vulkan / OpenGL ES |
| [Web](https://maui.rs/docs/platforms/web/) | — | WebGPU / WebGL |
| [WeChat Mini Program](https://maui.rs/docs/platforms/mp-wechat/) | Base library 3.7.1+ | WebGL / Canvas 2D |

## Quick start

Install [Rust 1.95+](https://rustup.rs/) and the [build tools for your OS](https://maui.rs/docs/).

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

- [Build a platform plugin](https://maui.rs/docs/extensions/)
- [Use MAUI from Python through the C API](https://maui.rs/docs/ffi/)

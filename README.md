# MAUI

English · [简体中文](https://github.com/maui-rs/maui/blob/main/README-ZH.md)

**Multi-platform App UI for Rust, built on GPUI**

- **High performance** — MAUI draws text, images and vector paths in batches on the GPU.
- **On-demand rendering** — MAUI redraws only when needed to reduce resource use at idle.
- **Native extensions** — Call native APIs through type-safe Rust plugins.
- **Cross-platform support** — Supports desktops, mobile devices, TVs, smartwatches, the web and Mini Programs.

## Platform support

<table>
  <thead>
    <tr>
      <th scope="col" colspan="2" align="center">Device / Platform</th>
      <th scope="col" align="center">Minimum OS version</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/platforms/windows">Windows</a></th>
      <td align="center">10+</td>
    </tr>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/platforms/linux">Linux</a></th>
      <td align="center">Any</td>
    </tr>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/platforms/freebsd">FreeBSD</a></th>
      <td align="center">Any</td>
    </tr>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/platforms/android">Android</a></th>
      <td align="center">API 21+</td>
    </tr>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/platforms/web">Web</a></th>
      <td align="center">Any</td>
    </tr>
  </tbody>
  <tbody>
    <tr>
      <th scope="rowgroup" rowspan="5" align="center">Apple</th>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/macos">macOS</a></th>
      <td align="center">12.0+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/ios">iOS</a></th>
      <td align="center">15.0+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/ios">iPadOS</a></th>
      <td align="center">15.0+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/tvos">tvOS</a></th>
      <td align="center">15.0+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/watchos">watchOS</a></th>
      <td align="center">26.0+</td>
    </tr>
  </tbody>
  <tbody>
    <tr>
      <th scope="rowgroup" rowspan="4" align="center">HarmonyOS</th>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/harmonyos">Phone</a></th>
      <td align="center">API 22+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/harmonyos">Tablet</a></th>
      <td align="center">API 22+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/harmonyos">PC</a></th>
      <td align="center">API 22+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/harmonyos#wearable">Smartwatch</a></th>
      <td align="center">API 20+</td>
    </tr>
  </tbody>
  <tbody>
    <tr>
      <th scope="rowgroup" rowspan="1" align="center">Mini Programs</th>
      <th scope="row" align="center"><a href="https://maui.rs/docs/platforms/mp-wechat">WeChat</a></th>
      <td align="center">Base library 3.7.1+</td>
    </tr>
  </tbody>
</table>

## Quick start

Install [Rust 1.95+](https://rustup.rs) and the [build tools for your OS](https://maui.rs/docs).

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

- [Build a platform plugin](https://maui.rs/docs/extensions)
- [Use MAUI from Python through the C API](https://maui.rs/docs/ffi)

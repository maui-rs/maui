# MAUI

[English](https://github.com/rust-maui/maui) · 简体中文

**Multi-platform App UI for Rust, built on GPUI**

- **超高性能**　采用 GPU 自绘，批量处理文字、图像和矢量路径。
- **按需渲染**　仅在界面需要更新时重绘，减少空闲时的资源占用。
- **原生扩展**　通过类型安全的 Rust 插件接口调用各平台的原生 API。
- **全平台支持**　一套 Rust 视图覆盖桌面、移动端、Web 和小程序。

## 平台支持

| 平台 | 最低系统版本 | 其他要求 |
| --- | --- | --- |
| [macOS](https://github.com/rust-maui/maui/blob/main/docs/zh/platforms/macos.md) | 12.0+ | Metal |
| [Windows](https://github.com/rust-maui/maui/blob/main/docs/zh/platforms/windows.md) | 10+ | Direct3D 11 |
| [Linux](https://github.com/rust-maui/maui/blob/main/docs/zh/platforms/linux.md) | — | Wayland 或 X11 |
| [FreeBSD](https://github.com/rust-maui/maui/blob/main/docs/zh/platforms/freebsd.md) | — | Wayland 或 X11 |
| [iOS / iPadOS](https://github.com/rust-maui/maui/blob/main/docs/zh/platforms/ios.md) | 15.0+ | Metal |
| [Android](https://github.com/rust-maui/maui/blob/main/docs/zh/platforms/android.md) | API 21+ | Vulkan 或 OpenGL ES 3.0 |
| [HarmonyOS](https://github.com/rust-maui/maui/blob/main/docs/zh/platforms/harmonyos.md) | API 22+ | Vulkan 或 OpenGL ES |
| [浏览器](https://github.com/rust-maui/maui/blob/main/docs/zh/platforms/web.md) | — | WebGPU 或 WebGL2 |
| [微信小程序](https://github.com/rust-maui/maui/blob/main/docs/zh/platforms/mp-wechat.md) | — | 基础库 3.7.1+ |

## 快速开始

安装 [Rust 1.95 或更高版本](https://rustup.rs/) 及[当前系统的构建工具](https://github.com/rust-maui/maui/blob/main/docs/zh/quick-start.md)。

```sh
cargo install maui_cli
maui create hello_maui
cd hello_maui
maui run
```

## 用 Rust 写一个视图

这是项目中计数器视图的简化版。修改 `src/ui.rs` 即可试用。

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

## 插件与其他语言

- [开发平台插件](https://github.com/rust-maui/maui/blob/main/docs/zh/extensions.md)
- [通过 C 接口从 Python 调用 MAUI](https://github.com/rust-maui/maui/blob/main/docs/zh/ffi.md)

# MAUI

[English](https://github.com/maui-rs/maui) · 简体中文

**Multi-platform App UI for Rust, built on GPUI**

- **超高性能**　采用 GPU 自绘，批量处理文字、图像和矢量路径。
- **按需渲染**　仅在界面需要更新时重绘，减少空闲时的资源占用。
- **原生扩展**　通过类型安全的 Rust 插件接口调用各平台的原生 API。
- **全平台支持**　一套 Rust 视图覆盖桌面、移动端、Web 和小程序。

## 平台支持

| 平台 | 最低系统版本 | 其他要求 |
| --- | --- | --- |
| [macOS](https://maui.rs/docs/zh/platforms/macos/) | 12.0+ | Metal |
| [Windows](https://maui.rs/docs/zh/platforms/windows/) | 10+ | Direct3D |
| [Linux](https://maui.rs/docs/zh/platforms/linux/) | — | X11 / Wayland |
| [FreeBSD](https://maui.rs/docs/zh/platforms/freebsd/) | — | X11 / Wayland |
| [iOS / iPadOS](https://maui.rs/docs/zh/platforms/ios/) | 15.0+ | Metal |
| [Android](https://maui.rs/docs/zh/platforms/android/) | API 21+ | Vulkan / OpenGL ES |
| [HarmonyOS](https://maui.rs/docs/zh/platforms/harmonyos/) | API 22+ | Vulkan / OpenGL ES |
| [浏览器](https://maui.rs/docs/zh/platforms/web/) | — | WebGPU / WebGL |
| [微信小程序](https://maui.rs/docs/zh/platforms/mp-wechat/) | 基础库 3.7.1+ | WebGL / Canvas 2D |

## 快速开始

安装 [Rust 1.95 或更高版本](https://rustup.rs/) 及[当前系统的构建工具](https://maui.rs/docs/zh/)。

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

- [开发平台插件](https://maui.rs/docs/zh/extensions/)
- [通过 C 接口从 Python 调用 MAUI](https://maui.rs/docs/zh/ffi/)

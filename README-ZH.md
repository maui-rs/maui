# MAUI

[English](https://github.com/maui-rs/maui) · 简体中文

**Multi-platform App UI for Rust, built on GPUI**

- **超高性能**　采用 GPU 自绘，批量处理文字、图像和矢量路径。
- **按需渲染**　仅在界面需要更新时重绘，减少空闲时的资源占用。
- **原生扩展**　通过类型安全的 Rust 插件接口调用各平台的原生 API。
- **全平台支持**　支持桌面端、移动端、电视、手表、Web 和小程序。

## 平台支持

<table>
  <thead>
    <tr>
      <th scope="col" colspan="2" align="center">设备 / 平台</th>
      <th scope="col" align="center">最低系统版本</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/zh/platforms/windows">Windows</a></th>
      <td align="center">10+</td>
    </tr>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/zh/platforms/linux">Linux</a></th>
      <td align="center">不限</td>
    </tr>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/zh/platforms/freebsd">FreeBSD</a></th>
      <td align="center">不限</td>
    </tr>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/zh/platforms/android">Android</a></th>
      <td align="center">API 21+</td>
    </tr>
    <tr>
      <th scope="row" colspan="2" align="center"><a href="https://maui.rs/docs/zh/platforms/web">浏览器</a></th>
      <td align="center">不限</td>
    </tr>
  </tbody>
  <tbody>
    <tr>
      <th scope="rowgroup" rowspan="5" align="center">Apple</th>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/macos">macOS</a></th>
      <td align="center">12.0+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/ios">iOS</a></th>
      <td align="center">15.0+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/ios">iPadOS</a></th>
      <td align="center">15.0+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/tvos">tvOS</a></th>
      <td align="center">15.0+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/watchos">watchOS</a></th>
      <td align="center">26.0+</td>
    </tr>
  </tbody>
  <tbody>
    <tr>
      <th scope="rowgroup" rowspan="4" align="center">HarmonyOS</th>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/harmonyos">手机</a></th>
      <td align="center">API 22+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/harmonyos">平板</a></th>
      <td align="center">API 22+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/harmonyos">电脑</a></th>
      <td align="center">API 22+</td>
    </tr>
    <tr>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/harmonyos#wearable">智能手表</a></th>
      <td align="center">API 20+</td>
    </tr>
  </tbody>
  <tbody>
    <tr>
      <th scope="rowgroup" rowspan="1" align="center">小程序</th>
      <th scope="row" align="center"><a href="https://maui.rs/docs/zh/platforms/mp-wechat">微信</a></th>
      <td align="center">基础库 3.7.1+</td>
    </tr>
  </tbody>
</table>

## 快速开始

安装 [Rust 1.95 或更高版本](https://rustup.rs) 及[当前系统的构建工具](https://maui.rs/docs/zh)。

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

- [开发平台插件](https://maui.rs/docs/zh/extensions)
- [通过 C 接口从 Python 调用 MAUI](https://maui.rs/docs/zh/ffi)

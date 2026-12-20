---
title: 基础配置
description: 查找各平台的配置文件，修改窗口、图标、权限和应用生命周期。
---

# 基础配置

[English](../../src/app/platform-projects.md) · 简体中文

`maui new` 和 `maui create` 为选中的平台生成可编辑的清单和启动文件。共享视图在 `src/ui.rs`，应用初始化在 `src/lib.rs` 的 `launch`。桌面、iOS、tvOS、watchOS 和 Web 从 `src/main.rs` 调用它。Android 和 HarmonyOS 从原生宿主启动。微信小程序有自己的页面入口。

## 添加平台或补回文件 {#init}

在应用根目录先预览，再执行。命令会更新 `Cargo.toml` 的平台列表，补齐缺失文件，保留已有文件。误删的文件会恢复为模板默认值，之前的修改请从版本控制找回。

```sh
maui platform init ios,android --dry-run
maui platform init ios,android
maui platform check android
```

## 设置名称和应用标识 {#identity}

在现有 `[package.metadata.maui]` 中按需添加 `name` 和 `identifier`，保留已有的 `platforms` 和 `icon`。平台专用值优先。未设置时保留原生文件中的值。

```toml
[package.metadata.maui]
name = "My App"
identifier = "com.example.myapp"

[package.metadata.maui.target.ios]
identifier = "com.example.myapp.ios"
```

`name` 设置应用显示名和默认桌面窗口标题，显式的 `window.title` 优先。`identifier` 用于 Apple、Android、HarmonyOS 和 Windows MSIX。更改标识时，请检查签名配置。微信 AppID 请在 `project.config.json` 中设置。

## 覆盖窗口和图标 {#overrides}

先设置[公共窗口和图标](../quick-start.md#app-settings)。假设窗口为 960 × 640，在应用的 `Cargo.toml` 加入以下设置，macOS 的初始窗口就会变成 1100 × 640。其他桌面平台保留原尺寸。

```toml
[package.metadata.maui.target.macos.window]
width = 1100

[package.metadata.maui.target.android]
icon = "assets/android.png"
```

- 窗口设置只作用于模板打开的首个桌面窗口。后续窗口在 `cx.open_window` 时传入各自的 `WindowOptions`。移动端和浏览器按宿主可用空间布局。
- 图标路径相对于应用根目录。请先放入正方形 PNG，边长不超过 4096 像素。Android 按屏幕密度生成位图，自适应图标的前景和背景需要另行提供原生资源。
- 在 macOS 上运行 `maui build macos` 检查应用包图标。Linux 和 FreeBSD 的启动器图标随安装包分发。Web 生成 `favicon.png`。微信小程序头像在微信公众平台设置。

## 各平台修改位置 {#files}

下表路径相对于应用的 `platforms/<平台>/`。系统要求运行时授权的功能还需要在代码中发起请求。配置文件负责声明用途或能力。

| 平台                        | 配置和资源                                          | 启动和事件                                               |
| --------------------------- | --------------------------------------------------- | -------------------------------------------------------- |
| macOS                       | `Info.plist`, `Entitlements.plist`                  | Rust 的 `launch`，见[示例](#macos-example)               |
| Windows                     | MSIX 用 `AppxManifest.xml`                          | Rust 的 `launch` 和窗口回调                              |
| Linux                       | `app.desktop`                                       | Rust 的 `launch` 和窗口回调                              |
| FreeBSD                     | `app.desktop`                                       | Rust 的 `launch` 和窗口回调                              |
| iOS / iPadOS、tvOS、watchOS | `Info.plist`，真机 IPA 可增加 `Entitlements.plist`  | 在 `launch` 中订阅 `cx.on_app_lifecycle`                 |
| Android                     | `app/src/main/AndroidManifest.xml`                  | `app/src/main/kotlin/dev/maui/MainActivity.kt`           |
| HarmonyOS                   | `AppScope/app.json5`、`entry/src/main/module.json5` | `entry/src/main/ets/entryability/EntryAbility.ets`       |
| Web                         | `index.html`                                        | 页面脚本和 Rust 的 `launch`                              |
| 微信小程序                  | `app.json`、`project.config.json`                   | `app.js`，页面事件由 `wasm/lib.rs` 的 `Page::event` 处理 |

签名密钥放在工程外。Web 和 MSIX 构建只复制支持的静态资源。Swift 服务可通过[原生插件](../native-plugins.md#apple)接入。

## 网络图片 {#remote-images}

用 `img("https://example.com/photo.png")` 加载网络图片。单张图片最多 32 MiB，请求超时为 60 秒。需要复用应用的网络配置时，通过 `Application::with_http_client` 设置资源下载客户端。

新项目已声明 Android 的 `android.permission.INTERNET` 和 HarmonyOS 的 `ohos.permission.INTERNET`。Web 跨域请求受浏览器的 CORS 策略限制。微信小程序需将图片域名加入 `request` 合法域名列表。

## 声明系统权限 {#permissions}

应用需要直接使用相机时，在 Android 清单的 `<manifest>` 下添加 `<uses-permission android:name="android.permission.CAMERA" />`。在 iOS 的 `Info.plist` 顶层 `<dict>` 中添加以下用途说明。

```xml
<key>NSCameraUsageDescription</key>
<string>用于扫描商品条码</string>
```

HarmonyOS 权限放在 `module.json5` 的 `module.requestPermissions` 中。运行 `maui platform check ios` 检查[已启用插件的要求](../extensions.md#permissions)。构建也会检查。需要运行时授权时，应用或插件应在使用功能时请求授权，并处理拒绝结果。

## 只在 macOS 上修改窗口 {#macos-example}

在 `src/lib.rs` 的 `launch` 中，将 `cx.open_window` 到 `.detach_and_log_err(cx);` 这一段替换为以下代码。保留前面的插件注册和后面的 `cx.activate(true)`。

```rust
let options = maui_window_options(cx);
#[cfg(target_os = "macos")]
let options = {
    let mut options = options;
    options.is_movable = false;
    cx.on_app_quit(|_| async { eprintln!("Closing the app") }).detach();
    options
};

cx.open_window(options, |_, cx| {
    cx.new(|_| ui::Counter::default())
})
.detach_and_log_err(cx);
```

运行 `maui run macos`。窗口将无法拖动，退出时终端会打印一条消息。其他平台继续使用原来的窗口配置。

应用无需为每个平台创建 `mod.rs`。如果 macOS 逻辑较多，可以将它移到 `src/macos.rs`，在 `src/lib.rs` 中用 `#[cfg(target_os = "macos")]` 标记 `mod macos;` 和对应的调用。可复用的系统能力可以写成[平台插件](../extensions.md)。

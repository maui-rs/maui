---
title: 基础配置
description: 查找各平台的配置文件，修改窗口、图标、权限和应用生命周期。
---

# 基础配置

[English](../../src/app/platform-projects.md) · 简体中文

`maui new` 和 `maui create` 为选中的平台生成可编辑的清单和启动文件。共享视图在 `src/ui.rs`，应用初始化在 `src/lib.rs` 的 `launch`。桌面、iOS、tvOS、watchOS 和 Web 从 `src/main.rs` 调用它。Android 和 HarmonyOS 从原生宿主启动。微信小程序有自己的页面入口。

将 `Cargo.lock`、`.cargo/config.toml` 和 `platforms/` 中的项目文件提交到版本库。应用根目录的 `.gitignore` 排除 `target/`、`build/` 和签名文件。各平台目录按需生成自己的 `.gitignore`，排除本地依赖和构建缓存。

## 添加平台或补回文件 {#init}

在应用根目录先预览，再执行。`maui platform init` 只补齐缺失文件。若 `Cargo.toml` 已有 `platforms` 列表，命令会追加新平台。省略该字段时，应用始终允许构建所有平台。误删的文件会恢复为模板默认值，之前的修改请从版本控制找回。

```sh
maui platform init ios,android --dry-run
maui platform init ios,android
maui platform check android
```

## 设置名称和应用标识 {#identity}

创建项目时用 `--org` 指定反向域名，默认值为 `rs.maui`。至少写两段，每段以英文字母开头，只含英文字母和数字。

```sh
maui new pocket_notes --org com.example
```

Android 和 HarmonyOS 使用 `com.example.pocket_notes`，Apple 平台和 Windows MSIX 使用 `com.example.pocket-notes`。`maui platform init` 从 `Cargo.toml` 读取 `org`，只补齐缺少的文件。已有项目可用 `identifier` 更改打包标识。

在现有 `[package.metadata.maui]` 中按需添加 `name` 和 `identifier`，保留其他已有字段。平台专用值优先。未设置时保留原生文件中的值。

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

## 启动配置与资源 {#startup}

新项目的 `src/lib.rs` 提供 `configure`，可在窗口创建前注册链接回调或设置图片解码器。将要随应用分发的文件逐个列在 `Cargo.toml` 中。

```toml
[package.metadata.maui]
assets = ["assets/logo.png", "assets/icon.svg"]
```

文件路径相对于项目根目录。构建时资源会嵌入应用，使用 `maui::img("assets/logo.png")` 加载。嵌入字体后，调用文本系统的 `add_fonts` 注册字体。

### 图片格式与 SVG 文字 {#image-formats}

`maui` 默认支持 PNG、JPEG、GIF 和 WebP。为处理剪贴板图片，macOS 还支持 TIFF，Windows 还支持 BMP。SVG 路径和图标默认可用。渲染 SVG 的 `<text>` 元素或调用 `SvgRenderer::measure_text_width` 时，请启用 `svg-text`。普通界面文字无需额外配置。

在应用现有的 `maui` 依赖中按需添加功能。例如，设置 `features = ["plugins", "image-tiff", "svg-text"]` 可在各平台读取 TIFF 和渲染 SVG 文字。也可运行 `maui build --release -F maui/image-tiff,maui/svg-text`，仅为本次构建启用这两项功能。

扩展格式包括 `image-bmp`、`image-dds`、`image-exr`、`image-ff`（Farbfeld）、`image-hdr`、`image-ico`、`image-pnm`、`image-qoi`、`image-tga` 和 `image-tiff`。需要全部格式时可启用 `image-all`。

### 发布构建 {#release-size}

新建应用和插件示例在发布时启用 ThinLTO 链接优化并移除符号，调试构建保留符号。已有应用可将以下配置合并到工作区根目录的 `Cargo.toml`。

```toml
[profile.release]
lto = "thin"
codegen-units = 1
strip = "symbols"
```

如果崩溃分析服务需要符号，构建前可设置 `strip = "none"` 和 `debug = "limited"`，并保存对应的调试信息。比较体积时，请使用相同平台和架构的发布产物。

## 窗口能力 {#capabilities}

```rust
use maui::WindowCapabilities as Caps;

if window.supports(Caps::BACK_INTERCEPTION) {
    window.set_back_enabled(can_go_back);
}
let visible = window.fully_visible_bounds();
let preferences = window.system_preferences();
```

在视图的 `render` 中按当前窗口查询。用 `on_back_gesture` 响应返回事件，在根页面关闭接管。`fully_visible_bounds()` 会扣除系统和键盘遮挡的区域。

`supports` 检查指定能力是否全部接入。需要决定何时允许操作时，使用 `capability_status`。

| 状态          | 含义                                 |
| ------------- | ------------------------------------ |
| `Pending`     | 正在等待宿主报告支持情况。           |
| `Unsupported` | 至少有一项能力不受支持。             |
| `Inactive`    | 应用或窗口的当前状态暂时不允许操作。 |
| `Available`   | 可以尝试调用，权限在实际操作时检查。 |

例如，读取 `preferences.reduce_motion` 前，先确认宿主支持 `Caps::REDUCE_MOTION`。剪贴板操作仍可能返回 `ClipboardError::Denied`。

## 文本编辑与焦点 {#text-input}

简单输入框用 `ui::input`。需要多行编辑、提交或指定焦点时，用 `ui::TextField`。为每个输入框提供稳定的 ID，并把编辑后的值写回视图。

下面的消息框按 `Enter` 调用视图的 `send` 方法，按 `Shift+Enter` 换行。

```rust
let edit = cx.entity().downgrade();
let submit = edit.clone();

maui::ui::TextField::new("message", self.message.clone(), move |value, cx| {
    let _ = edit.update(cx, |view, cx| {
        view.message = value;
        cx.notify();
    });
})
.configuration(maui::TextInputConfiguration {
    multiline: true,
    input_action: maui::TextInputAction::Send,
    ..Default::default()
})
.on_submit(move |_, window, cx| {
    let _ = submit.update(cx, |view, cx| view.send(window, cx));
})
```

- 多行框默认按 `Enter` 换行。`Send`、`Done`、`Search` 和 `Go` 会触发 `on_submit`。输入法正在选词时，回车不会同时提交表单。
- `Tab` 和 `Shift+Tab` 在可聚焦控件间前进和后退，跳过只读和禁用的输入框。软键盘可用 `Next` 或 `Previous` 执行相同操作。
- 要主动聚焦，请在视图中保存 `cx.focus_handle().tab_stop(true)`，用 `.track_focus(&handle)` 绑定输入框，再调用 `handle.focus(window, cx)`。要接管默认按键行为，在按键监听器中调用 `window.prevent_default()`。

`TEXT_ENTRY` 表示可以编辑文本，`TEXT_INPUT` 还支持组合输入。用 `TextInputConfiguration::purpose` 指定邮箱、数字或密码等输入用途。密码框始终为单行。

MAUI 默认让根布局避开键盘，并滚动到当前输入框。应用自行处理遮挡时，可调用 `window.set_keyboard_avoidance(false)`。`viewport_size()` 始终返回完整窗口尺寸。

## 唤醒已运行的应用 {#activation}

Windows、Linux 和 FreeBSD 可以将 `.run(my_app::launch)` 换成 `.run_single_instance("com.example.myapp", my_app::launch).expect("launch app")`，让每个用户只运行一个实例。为应用指定稳定且唯一的标识，并在启动前注册 `on_open_urls` 和 `on_reopen`。再次启动时，已有实例先接收传入的链接，再通过 `on_reopen` 选择要激活的窗口。自定义链接协议需要另行向系统注册。

## 各平台修改位置 {#files}

下表路径相对于应用的 `platforms/<平台>/`。系统要求运行时授权的功能还需要在代码中发起请求。配置文件负责声明用途或能力。

| 平台                        | 配置和资源                                          | 启动和事件                                               |
| --------------------------- | --------------------------------------------------- | -------------------------------------------------------- |
| macOS                       | `Info.plist`, `Entitlements.plist`                  | Rust 的 `launch`，见[示例](#macos-example)               |
| Windows                     | MSIX 用 `AppxManifest.xml`                          | Rust 的 `launch` 和窗口回调                              |
| Linux                       | `app.desktop`                                       | Rust 的 `launch` 和窗口回调                              |
| FreeBSD                     | `app.desktop`                                       | Rust 的 `launch` 和窗口回调                              |
| iOS / iPadOS、tvOS、watchOS | `Info.plist`，真机 IPA 可增加 `Entitlements.plist`  | 在 `launch` 中订阅 `cx.on_app_lifecycle`                 |
| Android                     | `app/src/main/AndroidManifest.xml`                  | `app/src/main/kotlin/…/MainActivity.kt`                  |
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
    cx.new(|_| RootView::default())
})
.detach_and_log_err(cx);
```

运行 `maui run macos`。窗口将无法拖动，退出时终端会打印一条消息。其他平台继续使用原来的窗口配置。

应用无需为每个平台创建 `mod.rs`。如果 macOS 逻辑较多，可以将它移到 `src/macos.rs`，在 `src/lib.rs` 中用 `#[cfg(target_os = "macos")]` 标记 `mod macos;` 和对应的调用。可复用的系统能力可以写成[平台插件](../extensions.md)。

---
title: "快速入门"
description: "运行第一个 MAUI 计数器，修改交互，再将应用部署到其他平台。"
---

# 快速入门

[English](../src/quick-start.md) · 简体中文

## 1. 运行计数器 {#create-a-project}

安装 [Rust 1.95 或更高版本](https://rustup.rs/) 和当前系统的构建工具（[macOS](./platforms/macos.md#system-dependencies)、[Windows](./platforms/windows.md#system-dependencies)、[Linux](./platforms/linux.md#system-dependencies)、[FreeBSD](./platforms/freebsd.md#system-dependencies)）。在项目目录中运行以下命令，第一行只需执行一次。

```sh
cargo install maui_cli
maui create hello_maui
cd hello_maui
maui run
```

点击蓝色按钮，每次点击计数加一。

![初始计数为零的 MAUI 窗口](../public/images/quick-start.png)

### 选择项目模板 {#templates}

`maui new` 和 `maui create` 等价。应用在根目录运行，组件库和插件在 `example/` 中运行示例。

| 命令                              | 创建内容                                             | 工作目录                 |
| --------------------------------- | ---------------------------------------------------- | ------------------------ |
| `maui new hello_maui`             | 计数器应用                                           | `cd hello_maui`          |
| `maui new -e hello_maui`          | 空白应用                                             | `cd hello_maui`          |
| `maui new -t package my_controls` | [可复用的 MAUI 组件库](./extensions.md#ui-libraries) | `cd my_controls/example` |
| `maui new -t plugin device_info`  | [平台服务插件](./extensions.md)                      | `cd device_info/example` |

进入对应目录后执行 `maui run`。`-e` 是 `--empty` 的简写，只精简初始视图。组件库和插件可加 `--no-example` 跳过示例。普通 Rust 库用 `cargo new --lib` 创建。

### 指定项目名称和示例 {#create-options}

```sh
maui new --list-samples
maui new notes --org com.example --name pocket_notes --description "随手记" --platforms android,ios -s uniform_list
```

`--name`（`--project-name`）指定 Rust 包名，`--description` 设置包描述。`--org` 设置[原生应用标识前缀](./app/platform-projects.md#identity)。`--platform` 和 `--platforms` 等价。

`-s`（`--sample`）可选 `counter`、`hello_world` 或 `uniform_list`。示例随 CLI 安装，可离线创建。`--empty` 和 `--sample` 不能同时使用。

## 2. 修改计数器 {#write-main}

关闭窗口，打开 `src/ui.rs`。在 `Counter::increment` 中将 `self.count += 1` 改为 `self.count += 2`，再执行 `maui run`。现在每次点击计数加二。

点击回调修改计数后会调用 `cx.notify()`。MAUI 再次调用 [`Render`](./concepts/views-elements.md#shared-view) 显示新值。所有平台共用这份视图。

### 窗口和图标 {#app-settings}

修改 `Cargo.toml` 中已有的窗口配置。桌面窗口的尺寸单位是逻辑像素。

```toml
[package.metadata.maui.window]
title = "Hello MAUI"
width = 960
height = 640
min-width = 480
min-height = 320
resizable = true
```

将 `assets/icon.png` 换成正方形 PNG，建议尺寸为 1024 × 1024。也可以[单独设置某个平台](./app/platform-projects.md#overrides)。微信小程序头像在微信公众平台设置。

## 3. 构建应用 {#build}

执行 `maui build --release` 构建优化后的桌面程序。要尝试其他平台，请先安装对应 SDK，再在 `hello_maui` 目录执行相应命令。

| 平台                                                    | 命令                       |
| ------------------------------------------------------- | -------------------------- |
| [Android](./platforms/android.md)                       | `maui run android`         |
| [iOS / iPadOS](./platforms/ios.md)                      | `maui run ios`             |
| [tvOS](./platforms/tvos.md)                             | `maui run tvos`            |
| [watchOS](./platforms/watchos.md)                       | `maui run watchos`         |
| [HarmonyOS](./platforms/harmonyos.md)                   | `maui run ohos`            |
| [HarmonyOS 智能手表](./platforms/harmonyos.md#wearable) | `maui run ohos --wearable` |
| [浏览器](./platforms/web.md)                            | `maui run web`             |
| [微信小程序](./platforms/mp-wechat.md)                  | `maui build mp-wechat`     |

用 `maui doctor android` 检查环境，将 `android` 换成你的目标平台。`run` 和 `build` 会通过 rustup 安装缺少的 Rust 编译目标。

## 4. 接下来做什么 {#make-it-interactive}

- [编写可复用视图](./concepts/views-elements.md)，处理用户输入。
- [添加插件](./extensions.md)，读取设备信息。
- [设置启动行为和系统权限](./app/platform-projects.md)，了解各平台的项目文件。

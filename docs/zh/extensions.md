---
title: Rust 库与平台插件
description: 创建 Rust 库和平台插件，在应用中调用并发布到 crates.io。
---

# Rust 库与平台插件

[English](../src/extensions.md) · 简体中文

共享逻辑、组件或 C 库绑定可以写成 [Rust 库](#libraries)。需要按平台注册系统服务时，使用平台插件。下面以读取系统名称为例。

## 创建插件 {#create-plugin}

在[快速入门](./quick-start.md)创建的 `hello_maui` 同级目录执行以下命令。

```sh
maui create -t plugin device_info
cd device_info
maui plugins
cargo test
cd example
maui run
cd ..
```

`example/` 是独立的 MAUI 应用，直接依赖本地插件。它与插件支持相同的平台，单独维护 `Cargo.lock`，不会随插件发布。可加 `--no-example` 跳过生成。

默认生成所有平台的 Rust 实现。用 `--platforms=ios,android,ohos` 限定范围。iOS 和 iPadOS 共用 `ios`。Apple TV 和 Apple Watch 分别使用 `tvos` 和 `watchos`。HarmonyOS 手机、平板、PC 和智能手表共用 `ohos`。微信小程序还会生成 TypeScript 适配器。接入原生能力请看[原生插件接入](./native-plugins.md)。

## 在应用中调用 {#services}

```sh
cd ../hello_maui
maui add --path ../device_info
maui plugins --platform ios --min-version 15.0
```

打开应用的 `src/ui.rs`，在点击回调的 `counter.increment();` 前插入以下代码。

```rust
if let Some(info) = cx.service::<dyn device_info::DeviceInfo>() {
    println!("{}", info.operating_system());
}
```

在桌面端运行 `maui run`，点击计数器，终端会打印操作系统名称。当前目标未注册对应服务时，`cx.service()` 返回 `None`。

## 插件声明与注册 {#declaration}

平台插件直接依赖 `maui_plugin`。省略 `platforms` 时默认支持所有平台。若只支持部分平台，在 `[package.metadata.maui]` 下添加 `platforms = ["android", "ios"]` 等平台列表。

没有额外配置时，保留空的 `[package.metadata.maui.plugin]` 表来注册服务。已有 `[package.metadata.maui.plugin.android]` 等平台配置时，可省略空表。

```toml
[package.metadata.maui]
org = "rs.maui"

[package.metadata.maui.plugin]
```

`maui_plugin` 与 MAUI 使用相同版本号。`maui new -t plugin` 默认将当前 SDK 版本设为最低依赖版本。调用框架 API 时再依赖 `maui`。
`maui new` 创建的应用通过 `maui::plugin` 访问 SDK，无需单独添加 `maui_plugin`。

在 `src/lib.rs` 定义公共接口，在 `platforms/<平台>/mod.rs` 编写各端实现。Rust 库需要导出 `pub fn register(services: &mut maui_plugin::Services) -> Result<(), &'static str>`，并至少注册一项类型化服务。

应用模板在创建视图前调用 `maui_services()`。微信小程序的每个页面都有独立的服务注册表。

### 在 Rust 库中转发插件 {#export-plugins}

如果一个库依赖 `path_provider`，希望应用只添加这个库就能注册插件，在库的 `src/lib.rs` 中写入 `pub use path_provider;`，并在已有的 `[package.metadata.maui]` 中声明要转发的依赖名。

```toml
[package.metadata.maui]
export-plugins = ["path_provider"]
```

如果依赖已重命名，两处都用 Rust 代码中的别名。应用直接依赖同一个插件时只注册一次。MAUI 只沿声明的依赖查找插件，遵循 Cargo 的目标平台和功能开关。

### 生命周期与测试 {#plugin-lifecycle}

在 `register` 中通过 `services.on_lifecycle` 监听应用状态，通过 `services.events()` 建立随插件关闭的事件源。`emit` 返回未收到事件的订阅数，`emit_latest` 在队列满时用最新状态替换最早的一条。注册失败会回滚该插件创建的服务和监听器，`RegistrationError` 保留插件名与原因。

通过 `adapter.release_on_drop` 绑定原生资源的释放方法，并在 UI 执行器上运行传入的任务。保留返回的句柄，直到资源不再使用。显式释放成功后调用 `disarm()`，避免重复释放。Android 和 HarmonyOS 宿主重建时，旧句柄不会向新宿主发送清理请求。

在开发依赖中启用 `maui_plugin` 的 `test-support` 功能，可用 `host::testing::MockHost` 模拟平台调用。应用启用 `maui` 的 `plugin-host` 功能后，`cx.plugin_diagnostics()` 可查看每个插件的请求数、耗时、订阅数、排队和丢弃的事件数。

## 声明插件要求 {#permissions}

在上例插件的 `Cargo.toml` 中，为需要相机的目标添加以下声明。已有平台表时，在原表中添加字段。分包插件在实现包中声明。

```toml
[package.metadata.maui.plugin.android]
permissions = ["android.permission.CAMERA"]

[package.metadata.maui.plugin.ios]
permissions = ["NSCameraUsageDescription"]

[package.metadata.maui.plugin.ohos]
permissions = ["ohos.permission.CAMERA"]
```

应用开发者在[原生清单](./app/platform-projects.md#permissions)中填写权限和用途说明。在应用目录运行 `maui platform check android`，可加 `--features=功能名`。检查只针对该目标启用的实现，构建时也会执行。

Apple 平台还可用 `entitlements` 列出 `Entitlements.plist` 中需要启用的键。Windows 的 `permissions` 填写 MSIX 能力名，微信小程序填写 `app.json` 中的 `permission` 作用域或 `requiredPrivateInfos` 接口名。检查只读取项目中的声明。运行时授权和签名仍由应用和平台处理。

## 按平台拆分依赖 {#platform-dependencies}

要让各端共用接口、只编译匹配的平台实现，可在应用目录中执行以下命令，创建并添加联邦插件。

```sh
maui new -t plugin ../phone_info --federated --native --platforms=android,ios,ohos,mp-wechat
maui add --path ../phone_info
```

应用只需添加 `phone_info`。在 `api/` 中定义接口，在 `platforms/` 中维护实现。Windows 上仍可引用 `phone_info::DeviceInfo`，查询服务会返回 `None`。

如果应用只在特定平台引用该包，可用 `maui add --path ../phone_info --platforms=android,ios,ohos`。其他平台会排除整个依赖，公共接口也不可用。

### 替换平台实现 {#override}

每个 `platforms/<平台>/` 都是独立的 Cargo 包。入口包通过 `default-package` 指定默认实现。第三方实现声明 `implements = "phone_info"` 和支持的平台。包括微信小程序在内的每个实现包都要直接依赖同一份 `phone_info_api` 和 `maui_plugin`，并导出 `register`。

应用直接添加一个实现包时，它会在支持的平台上替换默认实现。如果同一平台有多个实现，用应用的 `Cargo.toml` 指定依赖名。下面假设应用将第三方包命名为 `custom_info`。

```toml
[package.metadata.maui.overrides.android]
phone_info = "custom_info"
```

替换只影响注册和宿主导出。要让 Cargo 跳过默认 Android 实现，可在添加入口包时用 `--no-default-features --features default-ios,default-ohos,default-mp-wechat`。

### 发布插件 {#publish}

新插件的初始版本为 `0.1.0`。在插件根目录更新版本并检查发布顺序。

```sh
maui version 0.1.1
maui publish --plan
```

补齐描述和许可证。确认可以公开后，将根目录 `Cargo.toml` 中的 `publish` 设为 `true`。单包插件修改 `[package]`，联邦插件修改 `[workspace.package]`。运行 `maui publish --dry-run` 验证打包。只有 `maui publish --execute` 会上传。应用通过 `maui add phone_info` 添加入口包。

`maui publish` 会核对 Cargo 打包清单中的原生源码和资源。若有遗漏，先检查 `include`、`exclude` 和忽略规则。

## 检查平台支持 {#support}

```sh
maui plugins
maui plugins --platform ohos --json
maui plugins --platform ohos --wearable --json
```

| 结果          | 含义                                      |
| ------------- | ----------------------------------------- |
| `supported`   | 插件声明支持这个目标和版本                |
| `unsupported` | 当前目标没有声明实现，构建时跳过注册      |
| `disabled`    | 可选插件的 Cargo 特性尚未启用             |
| `overridden`  | 当前平台选用了其他实现                    |
| `excluded`    | 插件支持该目标，但 Cargo 条件排除了此依赖 |
| `requires …`  | 需要更高版本，构建时报告错误              |

JSON 中的 `implementations` 列出各平台选中的实现包。可选插件可用 `--features` 启用。查询范围是当前项目的依赖。运行时还应检查服务返回值和设备权限。

## Rust 库 {#libraries}

用 `maui new -t package my_controls` 创建 Rust 库。在同级应用目录执行 `maui add --path ../my_controls` 即可直接导入。`--org` 只设置 `example/` 中示例应用的标识前缀。

模板会在 `Cargo.toml` 中写入以下内容。

```toml
[package]
keywords = ["maui"]

[package.metadata.maui]
```

[插件目录](https://maui.rs/zh/plugins)每天从 crates.io 收录两类包。

- **Rust 库**直接依赖 `maui` 或包含完整的 `maui` 关键词即可。状态管理库、C 语言绑定等通用库只需添加关键词，元数据表可以留空。
- **平台插件**需要填写[插件声明](#declaration)并直接依赖 `maui_plugin`。

依赖只统计非可选的运行时依赖。官网将 Cargo 的[分类](https://crates.io/category_slugs)和关键词合并在一起筛选。组件库可在 `[package]` 中填写 `categories = ["gui"]`。

普通库和平台插件未声明平台时，官网默认按全平台展示。若库只支持部分平台，用 `maui new -t package my_controls --platforms=android,ios` 创建，或在已有 `Cargo.toml` 中设置以下字段。

```toml
[package.metadata.maui]
platforms = ["android", "ios"]
```

普通库无需声明 `plugin` 或依赖 `maui_plugin`。`platforms` 不会改变 Cargo 的依赖解析。若只想在指定平台引入这个库，可在应用中执行 `maui add my_controls --platforms=android,ios`。

发布模板生成的库前，补齐描述和许可证，将 `publish` 设为 `true`，再执行 `cargo publish`。

## 其他语言 {#validate}

要从 Python 或 C 创建界面和接收事件，请参阅[外部语言与 FFI](./ffi.md)。

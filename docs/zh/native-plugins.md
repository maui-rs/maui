---
title: 原生插件接入
description: 在 Swift、Kotlin、HarmonyOS NDK 或微信小程序中接入设备信息插件。
---

# 原生插件接入

[English](../src/native-plugins.md) · 简体中文

在 MAUI 应用目录创建并添加读取设备信息的插件。可按需调整目标平台。

```sh
maui create -t plugin ../phone_info --native --platforms=ios,macos,tvos,watchos,android,ohos,mp-wechat
maui add --path ../phone_info
maui plugins
```

按[调用服务](./extensions.md#services)的示例查询 `dyn phone_info::DeviceInfo`。Rust 服务的 `system_level()` 返回 Apple 系统主版本或移动系统 API 级别。平台未提供该信息时返回 `None`。

下文的路径默认相对于**插件工程**。应用自身的启动代码和权限见[基础配置](./app/platform-projects.md)。
使用 [`--federated`](./extensions.md#platform-dependencies) 时，每个平台目录有独立的 `Cargo.toml`，原生文件随对应的实现包发布。

MAUI 自动识别各平台目录中的 `Package.swift`、`PlatformPlugin.kt` 和 `PlatformPlugin.ets`，分别使用 SwiftPM、Kotlin 和 ArkTS。微信小程序默认使用 `index.ts`。其他情况默认使用 Rust。平台配置中的 `backend` 优先于自动识别，`entry` 指定相对于插件包根目录的入口路径。

## Apple 平台 {#apple}

在 `platforms/ios/`、`platforms/macos/`、`platforms/tvos/` 或 `platforms/watchos/` 的 `Sources/` 中编写 Swift 代码，用各自的 `Package.swift` 管理依赖。也可在 `platforms/apple/` 下共用一个 Swift 包，确保 `build.rs` 指向该目录。`maui build` 只编译和链接当前目标的实现。使用仅部分设备提供的系统 API 时，先检查设备能力。

## Android {#android}

创建原生插件时加上 `--org com.example`，`phone_info` 的 Kotlin 包名为 `com.example.phone_info`。联邦插件使用实现包名，生成 `com.example.phone_info_android`。插件保留自己的组织前缀，可在不同组织的应用中使用。

在 `platforms/android/PlatformPlugin.kt` 中调用 Android API。执行 `maui build android` 会编译 Kotlin 和 Rust 库。Activity 加载动态库后自动调用 `MauiPlugins.attach()`，销毁时调用 `detach()`。在自有 Android 宿主中接入时才需要单独导出模块。

在新模板的 Kotlin 插件中导入 `rs.maui.generated.MauiPluginHost`。在主线程调用 `withActivity { activity -> … }` 临时访问当前 Activity。使用 `requestPermissions(arrayOf("android.permission.CAMERA")) { result -> … }` 请求已声明的权限。结果按权限名给出布尔值。没有可用的 Activity、请求被取消或另一个请求尚未结束时返回 `null`。详见[权限声明](./extensions.md#permissions)。

```sh
maui plugins --platform android --export mauiAndroid
```

Kotlin 插件可在 Cargo.toml 中声明固定版本的 Maven 依赖。MAUI 会将依赖加入应用构建和导出的 Gradle 模块。

```toml
[package.metadata.maui.plugin.android]
dependencies = ["androidx.browser:browser:1.9.0"]
```

使用 `MauiPluginHost.register` 注册处理函数。使用 `MauiPluginHost.launch` 打开文件选择器等系统界面并接收返回结果。一次请求只应调用一次完成回调。

Android 插件可把辅助 `.kt` 和 `.java` 文件放在入口文件所在目录或其子目录。MAUI 按语言将源码加入 Gradle 模块。

将 `AndroidManifest.xml`、`res/`、`assets/` 和 `jniLibs/` 放在 Kotlin 入口旁。MAUI 为插件生成独立的 Android 资源模块，可在 Kotlin 中使用本包的 `R`。自建宿主需要在 Gradle 设置中包含导出目录 `android/` 下的各个模块。

## 异步调用和原生视图 {#host}

Android 和 HarmonyOS 的原生模板已启用 `maui_plugin` 的 `host` 功能。注册时取得 `services.adapter()?`。通过 `adapter.call` 调用异步方法，`adapter.transfer` 将字节作为最后一个参数传递，Kotlin 收到 `ByteArray`，ArkTS 收到 `ArrayBuffer`。

`adapter.subscribe` 为每位订阅者建立有容量上限的队列。Kotlin 使用 `MauiPluginHost.emit`，ArkTS 从生成的 `../Plugins` 导入 `emit`，传入插件名、主题和事件值。在异步任务启动时通过 `onCancel` 注册清理操作。

用 `maui::NativeOverlay::new` 创建原生视图并保存句柄，在布局中渲染其副本。回调收到的 `NativePlacement` 包含完整边界、可见矩形、缩放、层级和焦点状态。收到 `None` 时隐藏视图。

## HarmonyOS {#ohos}

手机、平板、PC 和[智能手表](./platforms/harmonyos.md#wearable)共用 `ohos`。模板在 `platforms/ohos/mod.rs` 中通过 NDK 读取系统 API 级别。

省略 `devices` 时，插件默认支持手机、平板、PC（API 22+）和智能手表（API 20+）。要限定设备，可列出设备类型及各自的**最低兼容 API**。例如只支持手机和手表时可这样声明。

```toml
[package.metadata.maui.plugin.ohos]
devices = { phone = "22", wearable = "20" }
```

同一安装包在手机上会注册该插件，在平板和 PC 上会跳过它。应用可以通过 `cx.service` 判断服务是否可用。插件代码可用 `maui_plugin::ohos::device_type()` 查询设备类型。平板用 `tablet`，PC 用 `2in1`。

MAUI 按安装包检查权限和最低兼容版本（`compatibleSdkVersion`），不会改变目标版本（`targetSdkVersion`）。手表单独打包，手表专用插件的权限不影响普通包。四类设备要求相同时可用 `min-version` 代替 `devices`。

原生模板还会生成 `platforms/ohos/PlatformPlugin.ets`，可在异步方法中使用 UIAbility 上下文。把资源放在同目录的 `resources/` 中，在 `oh-package.json5` 的 `dependencies` 中声明依赖。MAUI 在构建目录中合并依赖和资源，遇到版本或路径冲突会提示错误。要嵌入 ArkUI 组件或清理原生资源，可按需启用以下选项。

```toml
[package.metadata.maui.plugin.ohos]
view = true
detach = true
```

在 `platforms/ohos/PlatformPlugin.ets` 导出异步函数 `invoke(method, args, context, ui)`。返回值需能序列化为 JSON。MAUI 一起打包子目录中的 `.ts` 和 `.ets` 文件。`view` 和 `detach` 为可选项，启用后需分别导出 `@Builder MauiPluginView()` 和 `detach()`。

Android 和 HarmonyOS 插件在 Rust 注册期间调用 `services.adapter()?` 取得当前插件的通信句柄，再调用 `adapter.call(method, args).await`。宿主断开时，未完成的调用返回 `Error::Disconnected`。

## 微信小程序 {#mp-wechat}

应用在 `src/ui.rs` 中通过 Rust 服务读取设备平台。在 `cx.listener` 的点击回调中调用异步方法。

```rust
if let Some(info) = cx.service::<dyn phone_info::DeviceInfo>() {
    cx.spawn(async move |_, _| {
        match info.device_platform().await {
            Ok(platform) => println!("{platform}"),
            Err(error) => eprintln!("{error}"),
        }
    })
    .detach();
}
```

在插件的 `platforms/mp-wechat/mod.rs` 中实现 Rust 接口。注册时用 `services.adapter()?` 获取当前插件的适配器，模板通过 `self.0.call("operatingSystem", vec![]).await` 调用同目录 `index.ts` 的导出函数。返回值或 Promise 的结果应能序列化为 JSON。MAUI 按请求匹配结果并检查 Rust 返回类型。

用 `adapter.transfer` 传输文件时，最后一个参数为 `ArrayBuffer`。方法可返回 `ArrayBuffer` 或类型化数组，字节不经过 JSON。

需要按页面持有资源时，从 `index.ts` 导出 `createPagePlugin(page, { emit })`，返回包含方法和可选 `dispose()` 的对象。调用 `emit(topic, value)` 向 Rust 的 `adapter.subscribe` 订阅者推送事件。返回的 Promise 如有 `abort()` 方法，MAUI 会在请求取消或页面卸载时调用它。卸载时 MAUI 会释放实例并忽略迟到的结果。

只用 Rust 的实现可在 `[package.metadata.maui.plugin.mp-wechat]` 中设置 `backend = "rust"`，省去 TypeScript 文件和适配器。

使用 TypeScript 时，在应用目录安装编译器，然后按[微信小程序指南](./platforms/mp-wechat.md#build)构建。

```sh
npm install --prefix platforms/mp-wechat
maui build mp-wechat
```

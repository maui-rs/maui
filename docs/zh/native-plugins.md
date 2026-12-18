---
title: 原生插件接入
description: 在 Swift、Kotlin、HarmonyOS NDK 或微信小程序中接入设备信息插件。
---

# 原生插件接入

[English](../src/native-plugins.md) · 简体中文

在 MAUI 应用目录创建并添加读取设备信息的插件。可按需调整目标平台。

```sh
maui create -t plugin ../phone_info --native --platforms=ios,macos,android,ohos,mp-wechat
maui add --path ../phone_info
maui plugins
```

按[调用服务](./extensions.md#services)的示例查询 `dyn phone_info::DeviceInfo`。Rust 服务的 `system_level()` 返回 Apple 系统主版本或移动系统 API 级别。平台未提供该信息时返回 `None`。

下文的路径默认相对于**插件工程**。应用自身的启动代码和权限见[基础配置](./app/platform-projects.md)。
使用 [`--federated`](./extensions.md#platform-dependencies) 时，每个平台目录有独立的 `Cargo.toml`，原生文件随对应的实现包发布。

## iOS / iPadOS 与 macOS {#apple}

在 `platforms/ios/` 或 `platforms/macos/` 下的 `Sources/` 编写 Swift 代码，用同目录的 `Package.swift` 管理依赖。安装 Xcode 后，`maui build` 和 [`maui build ios`](./platforms/ios.md#build) 会自动编译、链接目标架构的 Swift 静态库。

## Android {#android}

在 `platforms/android/PlatformPlugin.kt` 中调用 Android API。执行 `maui build android` 会编译 Kotlin 和 Rust 库。Activity 加载动态库后自动调用 `MauiPlugins.attach()`，销毁时调用 `detach()`。在自有 Android 宿主中接入时才需要单独导出模块。

在新模板的 Kotlin 插件中导入 `dev.maui.generated.MauiPluginHost`。在主线程调用 `withActivity { activity -> … }` 临时访问当前 Activity。使用 `requestPermissions(arrayOf("android.permission.CAMERA")) { result -> … }` 请求已声明的权限。结果按权限名给出布尔值。没有可用的 Activity、请求被取消或另一个请求尚未结束时返回 `null`。详见[权限声明](./extensions.md#permissions)。

```sh
maui plugins --platform android --export mauiAndroid
```

## HarmonyOS {#ohos}

`maui build ohos` 将 Rust 插件链接进应用动态库，并使用 Hvigor 打包。模板的 `platforms/ohos/mod.rs` 通过 NDK 读取系统 API 级别。MAUI 支持 HarmonyOS API 22+。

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

需要按页面持有资源时，从 `index.ts` 导出 `createPagePlugin(page)`，返回包含方法和可选 `dispose()` 的对象。卸载时 MAUI 会释放实例并忽略迟到的结果。只用 Rust 的实现可在 `[package.metadata.maui.plugin.mp-wechat]` 中设置 `backend = "rust"`，省去 TypeScript 文件和适配器。

使用 TypeScript 时，在应用目录安装编译器，然后按[微信小程序指南](./platforms/mp-wechat.md#build)构建。

```sh
npm install --prefix platforms/mp-wechat
maui build mp-wechat
```

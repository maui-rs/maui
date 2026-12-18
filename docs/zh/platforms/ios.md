---
title: "iOS / iPadOS"
description: "构建模拟器应用，或为 iPhone 和 iPad 签名并导出 IPA。"
---

# iOS / iPadOS

[English](../../src/platforms/ios.md) · 简体中文

iOS 和 iPadOS 的最低部署版本为 **15.0**。安装 Xcode 和模拟器运行时。MAUI 会根据模拟器或真机选择 Rust 编译目标并按需安装。SwiftPM 插件会自动构建。

## 构建应用 {#build}

```sh
maui doctor ios
maui build ios
```

Intel Mac 的模拟器目标为 `x86_64-apple-ios`。

## 在模拟器上运行 {#run}

通过 `maui emulators ios` 查看模拟器，运行 `maui run ios -d 设备ID`。已有启动的设备时可以直接执行 `maui run ios`。

## 真机签名 {#signing}

在 `Cargo.toml` 设置 [`identifier`](../app/platform-projects.md#identity)，也可以使用 `platforms/ios/Info.plist` 中的应用标识。用 `MAUI_IOS_SIGN_IDENTITY` 指定已安装的签名身份，用 `MAUI_IOS_PROFILE` 指定匹配的描述文件。额外的应用能力可以写入 `platforms/ios/Entitlements.plist`。

```sh
maui run ios --physical -d DEVICE_ID
maui build ios --format ipa --release
```

IPA 的分发范围由签名描述文件决定。App Store 的校验和上传需单独进行。

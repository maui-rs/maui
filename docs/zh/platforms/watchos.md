---
title: "watchOS"
description: "为 Apple Watch 构建应用，在模拟器和真机上运行。"
---

# watchOS

[English](../../src/platforms/watchos.md) · 简体中文

最低版本为 **watchOS 26.0**。在 Apple 芯片 Mac 上安装 Xcode、watchOS SDK 和对应的模拟器运行时。

MAUI 在系统画布上用 Core Graphics 绘制同一套 Rust 视图。点击和拖动产生触摸事件，数码表冠转动产生滚动事件。模板生成可独立运行的手表应用。

## 模拟器 {#build}

新建项目时用 `maui new my_app --platforms watchos` 只生成 Apple Watch 所需的文件。已有项目可运行 `maui platform init watchos` 补齐文件。

```sh
maui doctor watchos
maui emulators watchos
maui build watchos
maui run watchos
```

要指定模拟器，运行 `maui run watchos -d SIMULATOR_ID`。

## 真机签名 {#signing}

在 `platforms/watchos/Info.plist` 或 [Cargo.toml](../app/platform-projects.md#identity) 中设置应用标识。将 `MAUI_WATCHOS_SIGN_IDENTITY` 设为签名身份，`MAUI_WATCHOS_PROFILE` 设为匹配的描述文件路径。

```sh
maui devices watchos
maui run watchos --physical -d DEVICE_ID
maui build watchos --format ipa --release
```

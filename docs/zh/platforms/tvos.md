---
title: "tvOS"
description: "为 Apple TV 构建应用，在模拟器和真机上运行。"
---

# tvOS

[English](../../src/platforms/tvos.md) · 简体中文

最低版本为 **tvOS 15.0**。在 Apple 芯片 Mac 上安装 Xcode、tvOS SDK 和对应的模拟器运行时。

MAUI 使用 Metal 绘制界面。遥控器方向键映射到 `left`、`right`、`up`、`down`，确认键映射到 `enter`，播放/暂停键映射到 `space`。用 `track_focus` 为元素关联焦点句柄，首次渲染时调用 `window.focus(&focus, cx)` 设置初始焦点。

## 模拟器 {#build}

新建项目时用 `maui new my_app --platforms tvos` 只生成 Apple TV 所需的文件。已有项目可运行 `maui platform init tvos` 补齐文件。

```sh
maui doctor tvos
maui emulators tvos
maui build tvos
maui run tvos
```

要指定模拟器，运行 `maui run tvos -d SIMULATOR_ID`。

## 真机签名 {#signing}

在 `platforms/tvos/Info.plist` 或 [Cargo.toml](../app/platform-projects.md#identity) 中设置应用标识。将 `MAUI_TVOS_SIGN_IDENTITY` 设为签名身份，`MAUI_TVOS_PROFILE` 设为匹配的描述文件路径。

```sh
maui devices tvos
maui run tvos --physical -d DEVICE_ID
maui build tvos --format ipa --release
```

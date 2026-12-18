---
title: "HarmonyOS"
description: "使用 MAUI CLI 生成 HarmonyOS HAP 和上架用的 APP 包。"
---

# HarmonyOS

[English](../../src/platforms/harmonyos.md) · 简体中文

MAUI 支持 **API 22+**，当前 CLI 仅打包 **arm64**（64 位 ARM）应用。安装 HarmonyOS SDK 与 DevEco 工具链。自定义安装时把 `DEVECO_HOME` 指向包含 `tools/` 和 `sdk/` 的目录，可用 `DEVECO_SDK_HOME` 单独指定 SDK 目录。

## 构建与运行 {#window}

```sh
maui doctor ohos
maui build ohos --format hap
maui build ohos --format app --release
maui devices ohos
maui run ohos
```

在 `platforms/ohos/AppScope/app.json5` 修改应用包名。在 `entry/src/main/module.json5` 中修改权限和启动 Ability。`maui run ohos` 读取 `mainElement`。MAUI 调用 OHPM 和 Hvigor，产物位于 `build/ohos/`。HAP 用于通过 HDC 安装，APP 用于提交至 AppGallery Connect。

## 签名 {#signing}

将 `MAUI_OHOS_SIGNING_CONFIG` 指向工程外的 JSON 文件。文件内容为一个包含 `name`、`type` 和 `material` 的 DevEco 签名配置对象。请使用绝对路径，并将签名文件排除在版本控制之外。真机需要匹配的已签名 HAP，可用 `-d 设备ID` 选择设备。

## 图形要求 {#graphics}

HarmonyOS 端目前支持单窗口。ArkTS 宿主通过 XComponent 显示 Rust 视图，优先使用 Vulkan，不可用时回退到 OpenGL ES。

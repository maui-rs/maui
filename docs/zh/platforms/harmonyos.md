---
title: "HarmonyOS"
description: "使用 MAUI CLI 生成 HarmonyOS HAP 和上架用的 APP 包。"
---

# HarmonyOS

[English](../../src/platforms/harmonyos.md) · 简体中文

手机、平板和 PC 支持 **API 22+**，[智能手表](#wearable)支持 **API 20+**。CLI 目前打包 **arm64** 应用。

安装 HarmonyOS SDK 与 DevEco 工具链。自定义安装时把 `DEVECO_HOME` 指向包含 `tools/` 和 `sdk/` 的目录，可用 `DEVECO_SDK_HOME` 单独指定 SDK 目录。

## 构建与运行 {#window}

```sh
maui doctor ohos
maui build ohos --format hap
maui build ohos --format app --release
maui devices ohos
maui run ohos
```

在 `platforms/ohos/AppScope/app.json5` 修改应用包名。在 `entry/src/main/module.json5` 中修改权限和启动 Ability。`maui run ohos` 读取 `mainElement`。MAUI 调用 OHPM 和 Hvigor，产物位于 `build/ohos/`。HAP 用于通过 HDC 安装，APP 用于提交至 AppGallery Connect。

默认的 `module.deviceTypes` 为 `["phone", "tablet", "2in1"]`，其中 `2in1` 对应 PC。可在 `platforms/ohos/entry/src/main/module.json5` 中缩小设备范围。电脑支持设置窗口标题、调整大小、最小化、最大化、全屏和关闭前确认。

## 智能手表 {#wearable}

使用 `--wearable` 为搭载完整 HarmonyOS 的智能手表（**API 20+**）单独打包。轻量设备 `liteWearable` 不在支持范围内。

```sh
maui build ohos --wearable
maui run ohos --wearable -d DEVICE_ID
```

产物位于 `build/ohos/wearable/`。构建时仅在临时工程中将 `deviceTypes` 设为 `["wearable"]`。应用和插件共用 `ohos`。运行 `maui platform check ohos --wearable` 检查[插件要求](../native-plugins.md#ohos)。

圆屏默认将内容放在内接正方形中。需要铺满屏幕时，调用 `window.set_round_screen_avoidance(false)`，再用 `window.visible_bounds_for_band(px(40.)..px(80.))` 获取这一行的可见区域。转动表冠可滚动列表。

## 签名 {#signing}

将 `MAUI_OHOS_SIGNING_CONFIG` 指向工程外的 JSON 文件。文件内容为一个包含 `name`、`type` 和 `material` 的 DevEco 签名配置对象。请使用绝对路径，并将签名文件排除在版本控制之外。真机需要匹配的已签名 HAP，可用 `-d 设备ID` 选择设备。

## 图形要求 {#graphics}

HarmonyOS 端目前支持单窗口。ArkTS 宿主通过 XComponent 显示 Rust 视图，优先使用 Vulkan，不可用时回退到 OpenGL ES。

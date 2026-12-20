---
title: "认识 MAUI"
description: "了解哪些界面和逻辑可以复用，哪些功能需要单独适配平台。"
---

# 认识 MAUI

[English](../src/introduction.md) · 简体中文

**MAUI** 是 **Multi-platform App UI** 的缩写。你用 Rust 描述视图、处理输入和更新状态。MAUI 在桌面、移动端、电视、手表、浏览器和微信小程序中为同一个视图完成布局与绘制。

## 哪些代码可以共用 {#start-here}

| 需求                       | 在哪里实现                                                 |
| -------------------------- | ---------------------------------------------------------- |
| 布局、样式、手势和状态     | [`src/ui.rs` 中的 Rust 视图](./concepts/views-elements.md) |
| 窗口大小、应用名称和图标   | [`Cargo.toml` 中的应用配置](./app/platform-projects.md)    |
| 权限和生命周期回调         | [各平台的项目文件](./app/platform-projects.md#files)       |
| 多个视图都要调用的设备能力 | [提供统一 Rust 接口的平台插件](./extensions.md)            |

## 当前支持范围 {#status}

MAUI 正在持续开发，1.0 之前公开 API 可能调整。

- **桌面端**支持多窗口、文本编辑和键盘快捷键。
- **移动端**按屏幕可用空间布局。Android 和 HarmonyOS 目前支持单窗口，系统输入和设备权限需要逐个平台验证。
- **[HarmonyOS PC](./platforms/harmonyos.md)** 支持调整窗口大小、键盘和鼠标操作。
- **[Apple TV](./platforms/tvos.md)** 通过遥控器方向键和确认键操作有焦点的元素。
- **[Apple Watch](./platforms/watchos.md)** 和 **[HarmonyOS 智能手表](./platforms/harmonyos.md#wearable)** 支持触控和表冠滚动。
- **浏览器**使用画布绘制。**微信小程序**的每个页面都有独立的 MAUI 窗口。
- **其他语言**可以通过 [C 接口](./ffi.md)操作纵向容器、文本和按钮。

先[运行计数器](./quick-start.md)，再学习[视图如何管理状态](./concepts/overview.md)。

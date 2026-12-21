---
title: "无障碍"
description: "提供稳定的无障碍标识、角色、名称、状态和动作。"
---

# 无障碍

[English](../../src/app/accessibility.md) · 简体中文

用 [AccessKit](https://accesskit.dev/) 把原生绘制的界面描述给辅助技术。在 MAUI 仓库根目录运行 `a11y` 示例。

```sh
cargo run -p maui --example a11y
```

## 描述界面 {#describe-your-interface}

通过无障碍树描述控件，允许读屏软件朗读焦点按钮的名称、状态并触发动作。运行示例后用键盘检查焦点顺序。

### 使用稳定 ID {#give-elements-stable-ids}

用 `.id("reset")` 提供局部 `ElementId`。框架将其与祖先标识组合为 `GlobalElementId`。在列表中优先使用条目的稳定身份。

### 设置角色、名称和状态 {#set-roles-names-and-state}

控件先用 `.id()` 声明身份，再用 `.role()` 指定角色。为图标按钮设置可读名称，为可选或可切换的控件暴露当前状态。单独设置 ID 无法表达完整语义。

```rust
{{#include ../../../crates/core/maui/examples/a11y.rs:139:154}}
```

### 为重复文本指定唯一标识 {#give-repeated-text-unique-ids}

循环内使用 `text!(id = item_id, label)`，或为每项文本提供带稳定标识的父元素，避免多个节点共用同一个标识。

## 处理无障碍动作 {#handle-accessible-actions}

`AccessibleAction` 指向某个元素。键盘动作则沿焦点路径分发。让鼠标、键盘和无障碍入口调用相同的业务逻辑，检查激活后的焦点和反馈。

```rust
{{#include ../../../crates/core/maui/examples/a11y.rs:106:129}}
```

## 合成子节点 {#synthetic-children}

若一个自定义元素绘制多个可操作区域，实现 `Element::a11y_synthetic_children`，分别提供稳定 ID、位置、角色、名称及可用操作。

## 平台支持 {#platform-support}

用 `window.supports(WindowCapabilities::ACCESSIBILITY)` 检查宿主是否提供无障碍接口。`window.is_a11y_active()` 表示当前正在构建语义树。部分宿主需要持续提供语义信息，不能据此判断用户是否开启了读屏软件。

Apple 平台使用系统无障碍接口，Android 和 HarmonyOS 将控件映射为原生无障碍元素。Web 和微信小程序通过 ARIA 暴露语义。请在目标设备上验证名称、焦点和激活操作，不同宿主支持的角色和操作会有差异。

macOS 对接原生无障碍，Windows 使用 UI Automation，Linux 的 Wayland 和 X11 后端使用 AT-SPI。用 VoiceOver、讲述人或 Orca 分别检查名称、状态、操作和焦点。

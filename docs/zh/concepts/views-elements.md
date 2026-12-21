---
title: "视图与元素"
description: "用实体、一次性组件和元素组合界面。"
---

# 视图与元素

[English](../../src/concepts/views-elements.md) · 简体中文

## 跨平台共享视图 {#shared-view}

在 `maui new` 生成的 `src/ui.rs` 中实现 `Render`。`render` 返回元素树，`cx.listener` 处理事件，状态变化后调用 `cx.notify()`。桌面、移动端、电视、手表、浏览器和[微信小程序](../platforms/mp-wechat.md#shared-view)复用这段代码。

用 `div().flex().flex_col()` 纵向排列子元素。可重排的行使用稳定的 `.id(...)`。长列表用 `uniform_list` 按可见范围构建元素。

## 渲染视图 {#render-a-view}

为实体实现 `Render`，在 `render` 中构造并返回元素树。`input` 示例组合了文本区域、事件处理和焦点跟踪。

```rust
{{#include ../../../crates/core/maui/examples/input.rs:687:723}}
```

## 构建一次性组件 {#render-once}

把可复用的界面片段写成 `RenderOnce` 并派生 `IntoElement`。组件在构建本帧元素树时被消费。例如 `data_table` 的 `TableRow` 接收行号和共享数据。

```rust
{{#include ../../../crates/core/maui/examples/data_table.rs:143:147}}
```

```rust
{{#include ../../../crates/core/maui/examples/data_table.rs:239:256}}
```

## 设置容器样式 {#style-a-div}

`div()` 是通用容器。用 `.flex()`、`.flex_row()`、`.px_2()` 等设置布局与间距，通过 `.child()` 和 `.children()` 添加子元素。

线性渐变的角度不随容器宽高比变化。若要平滑过渡，请将第二个色标放在第一个之后。两个色标位置相同或顺序相反时，`linear_gradient` 会在第一个色标处直接切换到第二种颜色。

## 处理输入 {#handle-input}

处理函数接收事件、窗口和应用。用 `cx.listener` 访问当前实体及其上下文，为可点击元素设置稳定 ID，修改状态后调用 `cx.notify()`。

## 自定义元素 {#custom-element}

先用现有元素和一次性组件组合界面。需要定制布局、预绘制和绘制行为时再实现 `Element`，参见 `crates/core/maui/examples/input.rs`。

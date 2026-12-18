---
title: "焦点"
description: "跟踪键盘焦点和焦点路径。"
---

# 焦点

[English](../../src/concepts/focus.md) · 简体中文

用户按下按键时，窗口根据当前焦点和祖先元素确定将事件交给谁。可运行 `input`、`focus_visible` 和 `tab_stop` 示例。

## 焦点句柄 {#focus-handles}

用 `cx.focus_handle()` 创建稳定的 `FocusHandle`，存入视图，在渲染时用 `.track_focus(&handle)` 绑定到元素。每次渲染都重新创建句柄会失去原来的焦点身份。

```rust
let text_input = cx.new(|cx| TextInput {
    focus_handle: cx.focus_handle(),
    // ...other fields
});
```

```rust
{{#include ../../../crates/core/maui/examples/input.rs:677:681}}
```

## 焦点路径 {#focus-path}

窗口根元素到当前焦点元素之间的链决定输入分发顺序，也决定哪些按键上下文生效。父容器可以观察后代是否获得焦点。参见[动作和快捷键](./actions.md)。

## 移动焦点 {#move-focus}

使用 `window.focus(&handle, cx)` 或 `handle.focus(window, cx)`。鼠标按下时可显式设置焦点，也可在窗口中配置 Tab 顺序。焦点元素移除后，应为键盘用户安排合理的新焦点。

## 检查与观察焦点 {#check-focus}

通过 `is_focused` 判断元素自身，通过 `contains_focused` 判断包含后代的区域。需要在进入或离开焦点时响应，可保存相应的订阅，避免过早丢弃。

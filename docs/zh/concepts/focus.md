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
{{#include ../../../crates/core/maui/examples/input.rs:725:729}}
```

## 焦点路径 {#focus-path}

窗口根元素到当前焦点元素之间的链决定输入分发顺序，也决定哪些按键上下文生效。父容器可以观察后代是否获得焦点。参见[动作和快捷键](./actions.md)。

## 移动焦点 {#move-focus}

使用 `window.focus(&handle, cx)` 或 `handle.focus(window, cx)`。鼠标按下时可显式设置焦点，也可在窗口中配置 Tab 顺序。焦点元素移除后，应为键盘用户安排合理的新焦点。

## 检查与观察焦点 {#check-focus}

通过 `is_focused` 判断元素自身，通过 `contains_focused` 判断包含后代的区域。需要在进入或离开焦点时响应，可保存相应的订阅，避免过早丢弃。

## 文本剪贴板 {#clipboard}

`maui::ui::input` 内置复制、剪切和粘贴。自定义编辑器可调用 `cx.read_from_clipboard_async()` 和 `cx.write_to_clipboard_async(item)`。剪切时先等待写入成功，再确认焦点、选区和内容没有变化，最后删除选中的文字。

```rust
use maui::{App, ClipboardError, ClipboardItem, Task};

fn copy_text(cx: &App, text: String) -> Task<Result<(), ClipboardError>> {
    cx.write_to_clipboard_async(ClipboardItem::new_string(text))
}
```

- 读取返回 `Ok(None)` 表示没有可读取的内容。`ClipboardError` 区分服务不可用、访问被拒、格式不支持和操作失败。
- Web 上的自定义编辑器应在 `cx.uses_native_clipboard_events()` 为真时放行剪贴板快捷键，让浏览器发送原生事件。主动读写受浏览器安全策略限制。
- Android、HarmonyOS 和微信小程序通过宿主异步读写文本。HarmonyOS 按需在 `platforms/ohos/entry/src/main/module.json5` 的 `requestPermissions` 中声明 `ohos.permission.READ_PASTEBOARD`，并取得系统授权。默认项目不申请读取权限。
- tvOS 和 watchOS 返回 `ClipboardError::Unavailable`。

---
title: MAUI 基础
description: 通过可运行示例学习视图、状态和事件。
---

# MAUI 基础

[English](../src/patterns.md) · 简体中文

## 视图与状态 {#views}

视图持有跨帧状态。每次执行 `Render::render` 都会构建本帧显示的元素。下面的计数器在点击时更新值。

```rust
impl Render for Counter {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .child(format!("Count: {}", self.count))
            .child(
                div()
                    .id("increment")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.count += 1;
                        cx.notify();
                    }))
                    .child("Add"),
            )
    }
}
```

## 布局与样式 {#layout}

使用容器方法设置弹性布局、间距和边框。下面两段 Rust 与 CSS 描述对应的布局。

```rust
div()
    .flex()
    .flex_col()
    .gap_3()
    .justify_center()
    .items_center()
```

```css
.stack {
  display: flex;
  flex-direction: column;
  justify-content: center;
  align-items: center;
  gap: 12px;
}
```

需要对齐多行多列时使用网格。`grid_layout` 示例通过容器查询在宽度减小时切换成堆叠布局。

```rust
div()
    .grid()
    .grid_cols(5)
    .child(header.col_span_full())
    .child(sidebar.col_span(1))
    .child(content.col_span(3))
```

## 事件和应用逻辑 {#events}

为视图设置焦点句柄和按键上下文。监听动作、更新状态，然后调用 `cx.notify()`。

```rust
actions!(counter, [Increment]);

struct Counter {
    count: i32,
    focus_handle: FocusHandle,
}

impl Counter {
    fn increment(&mut self, _action: &Increment, _window: &mut Window, cx: &mut Context<Self>) {
        self.count += 1;
        cx.notify();
    }
}

impl Render for Counter {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .track_focus(&self.focus_handle)
            .key_context("Counter")
            .on_action(cx.listener(Self::increment))
            .child(self.count.to_string())
    }
}

fn build_counter(window: &mut Window, cx: &mut App) -> Entity<Counter> {
    let focus_handle = cx.focus_handle();
    window.focus(&focus_handle, cx);
    cx.new(|_| Counter { count: 0, focus_handle })
}
```

启动时注册一次快捷键，参见[动作和快捷键](./concepts/actions.md)。

```rust
cx.bind_keys([KeyBinding::new("up", Increment, Some("Counter"))]);
cx.open_window(WindowOptions::default(), build_counter)
    .detach_and_log_err(cx);
```

## 无障碍 {#accessibility}

保持元素 ID 稳定。自定义控件需声明角色、名称、状态和动作。参见[无障碍](./app/accessibility.md)。

## 运行示例 {#try}

从仓库根目录运行 `cargo run -p maui --example hello_world`，再尝试 `input` 或浏览[示例代码](./examples.md)。

---
title: MAUI basics
description: Connect views, state and events in Rust.
---

# MAUI basics

English · [简体中文](../zh/patterns.md)

## Views and state {#views}

A view owns persistent state. Each call to `Render::render` builds the elements to display. This counter changes its value when clicked.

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

## Layout and styling {#layout}

Use container methods to combine flex layout, spacing and borders. The two examples describe corresponding Rust and CSS layouts.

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

Use a grid when elements should line up in rows and columns. See `grid_layout` for a container query that switches to a stacked layout as width decreases.

```rust
div()
    .grid()
    .grid_cols(5)
    .child(header.col_span_full())
    .child(sidebar.col_span(1))
    .child(content.col_span(3))
```

## Events and application logic {#events}

Give the view a focus handle and a key context. Connect the action to a listener that updates state and calls `cx.notify()`.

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

Register the shortcut once at startup. See [actions and key bindings](./concepts/actions.md).

```rust
cx.bind_keys([KeyBinding::new("up", Increment, Some("Counter"))]);
cx.open_window(WindowOptions::default(), build_counter)
    .detach_and_log_err(cx);
```

## Accessibility {#accessibility}

Keep element IDs stable. Provide roles, accessible names, states and actions for custom controls. See [accessibility](./app/accessibility.md).

## Try it out {#try}

Run `cargo run -p maui --example hello_world` in the checkout, then try `input` or [browse the examples](./examples.md).

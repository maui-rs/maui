---
title: "上下文"
description: "在同步更新、窗口回调和异步任务中选择上下文。"
---

# 上下文

[English](../../src/concepts/contexts.md) · 简体中文

上下文通常写作 `cx`，使用完成当前工作所需的最小范围。

## `App` {#app}

根上下文管理应用级状态和服务，可创建实体、打开窗口和绑定快捷键。只读访问使用 `&App`，写入使用 `&mut App`。

## `Context<T>` {#entity-context}

在创建和更新实体时获得 `&mut Context<T>`。用它调用 `notify`、`emit`、`listener` 等方法，也可访问 `App` 上的操作。

## `Window` {#window}

通过窗口访问焦点、布局和输入状态。需要应用状态时另传 `cx`，需要同时操作视图与窗口时通过窗口句柄更新。

## `AsyncApp` 与 `AsyncWindowContext` {#async-contexts}

`cx.spawn` 向异步闭包提供 `&mut AsyncApp`，`cx.spawn_in(window, …)` 同时保留窗口上下文。跨过 `.await` 后重新进入更新闭包，并处理目标已经销毁的情况。

## 选择参数 {#choose-a-context}

读取实体用 `&App`，更新应用用 `&mut App`，操作当前实体用 `&mut Context<T>`，访问焦点再传 `&mut Window`。异步代码见[后台工作](./async.md)。

## 使用闭包传入的 `cx` {#use-the-inner-cx}

`entity.update` 和 `window_handle.update` 已经借用外部上下文。闭包中使用新的 `cx`，避免同时借用同一个应用。

```rust
{{#include ../../../crates/core/maui/examples/input.rs:817:820}}
```

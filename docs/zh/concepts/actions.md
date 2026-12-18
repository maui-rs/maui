---
title: "动作和快捷键"
description: "将按键绑定到动作，并控制焦点路径上的分发顺序。"
---

# 动作和快捷键

[English](../../src/concepts/actions.md) · 简体中文

把用户意图表达为有类型的动作，按键、菜单和代码可以触发同一逻辑。示例来自 `input` 和 `testing`。

```sh
cargo run -p maui --example input
```

## 定义动作 {#define-actions}

用 `actions!` 声明无数据动作。每个名称生成一个单元结构体并注册在命名空间中。动作需要参数时，在结构体上派生 `Action`。

```rust
{{#include ../../../crates/core/maui/examples/input.rs:19:37}}
```

```rust
#[derive(Clone, PartialEq, serde::Deserialize, schemars::JsonSchema, Action)]
#[action(namespace = editor)]
pub struct SelectNext {
    pub replace_newest: bool,
}
```

## 处理动作 {#handle-actions}

在元素上调用 `.on_action(...)`。闭包参数的类型决定要响应的动作。使用 `cx.listener` 修改实体并在需要时通知重绘。

```rust
{{#include ../../../crates/core/maui/examples/input.rs:639:675}}
```

## 绑定按键 {#bind-keys}

在 `App` 上调用 `cx.bind_keys(...)`。`KeyBinding::new` 接收按键或以空格分隔的序列、动作和可选上下文。macOS 常用 `cmd`，其他桌面系统常用 `ctrl`。为实际支持的组合分别绑定。

```rust
{{#include ../../../crates/core/maui/examples/input.rs:757:771}}
```

### 按键上下文 {#key-contexts}

`.key_context("Counter")` 声明局部上下文，绑定使用 `Some("Counter")` 后只在焦点路径包含该上下文时匹配。相同按键可在不同区域执行不同操作。

## 分发顺序 {#dispatch-order}

先根据上下文选择按键绑定，再沿焦点路径分发动作。

### 绑定优先级 {#binding-precedence}

越接近焦点的上下文优先，无上下文绑定按最深层处理。同一深度后注册的优先。若没有处理器接受动作，继续尝试下一个匹配项。按键可能是更长序列的前缀时，框架会短暂等待下一次按键。

### 捕获与冒泡 {#capture-and-bubble}

`.capture_action` 从根到焦点执行，默认继续传播，调用 `cx.stop_propagation()` 可拦截。`.on_action` 从焦点向根冒泡，默认停止，调用 `cx.propagate()` 可继续。到达根后才会交给全局处理器。

## 从代码分发动作 {#dispatch-from-code}

`window.dispatch_action(Backspace.boxed_clone(), cx)` 通过当前窗口分发动作。把界面操作与键盘处理复用到同一个动作中。

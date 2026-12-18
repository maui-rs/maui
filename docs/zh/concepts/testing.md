---
title: "测试"
description: "使用确定性调度器测试实体、窗口、键盘和异步操作。"
---

# 测试

[English](../../src/concepts/testing.md) · 简体中文

把 `test-support` 放在开发依赖中。`#[maui::test]` 使用测试平台和可复现的调度器。本章代码来自 `crates/core/maui/examples/testing.rs`。

## 编写 MAUI 测试 {#write-a-maui-test}

以下命令运行示例测试。用 `cx.new` 创建实体，`update` 修改状态，`read` 或 `read_with` 读取结果。

```sh
cargo test --manifest-path crates/core/maui/Cargo.toml --example testing --features test-support
```

下例演示一次状态变化。

```rust
{{#include ../../../crates/core/maui/examples/testing.rs:233:255}}
```

## 选择测试上下文 {#choose-a-test-context}

同步测试可用 `&mut App` 检查实体逻辑。需要窗口、模拟输入或控制调度时使用 `&mut TestAppContext`。异步测试还可接收 `BackgroundExecutor`。

## 模拟输入 {#simulate-input}

使用测试窗口渲染视图并设置焦点，再模拟按键、点击或动作。通过真实输入路径验证绑定和状态更新。以下片段来自示例的输入测试。

```rust
{{#include ../../../crates/core/maui/examples/testing.rs:260:282}}
```

## 运行已排队的工作 {#run-queued-work}

任务入队时结果未必已生效。用 `cx.run_until_parked()` 驱动就绪任务，再读取状态。依赖外部唤醒源时才使用 `cx.executor().allow_parking()`。

```rust
{{#include ../../../crates/core/maui/examples/testing.rs:287:308}}
```

## 使用执行器定时器 {#use-executor-timers}

在 `TestAppContext` 使用 `cx.executor().timer(duration)`，在 `App` 使用 `cx.background_executor().timer(duration)`。先运行到等待状态，再用 `advance_clock` 推进虚拟时间并继续执行。

## 根据种子复现失败 {#reproduce-a-failure-by-seed}

`SEED` 固定调度顺序，`ITERATIONS` 控制连续运行次数。记录失败种子和测试名。先复现一个种子，再扩展覆盖范围。遇到任务无法推进时可启用 `PENDING_TRACES=1`。

```sh
ITERATIONS=20 cargo test --manifest-path crates/core/maui/Cargo.toml \
  --example testing --features test-support test_counter_random_operations
```

```sh
SEED=7 ITERATIONS=1 cargo test --manifest-path crates/core/maui/Cargo.toml \
  --example testing --features test-support test_counter_random_operations -- --nocapture
```

## 检查实体泄漏 {#check-for-leaked-entities}

为测试依赖 `maui` 启用 `leak-detection` 功能。在窗口关闭、任务完成或取消后检查实体已释放。若仍存活，检查回调是否捕获了强句柄，并用快照定位额外的实体。

```rust
let snapshot = cx.update(|cx| cx.leak_detector_snapshot());
// Open and close the view under test.
cx.update(|cx| cx.assert_no_new_leaks(&snapshot));
```

## 属性测试 {#property-tests}

由输入生成器提供多组数据，在每次执行后检查相同的不变量。保留最小失败样本或种子作为回归测试。

```rust
#[maui::property_test]
fn take_respects_limit(#[strategy = 0..10usize] max: usize, text: String) {
    let truncated: String = text.chars().take(max).collect();
    assert!(truncated.chars().count() <= max);
}
```

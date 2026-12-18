---
title: "异步与后台工作"
description: "分配前后台任务并管理任务和定时器的生命周期。"
---

# 异步与后台工作

[English](../../src/concepts/async.md) · 简体中文

把界面更新留在前台执行器，将计算或阻塞工作交给后台执行器。`testing` 示例展示从任务返回后更新实体。在 MAUI 仓库根目录运行以下命令。

```sh
cargo run -p maui --example testing
```

```rust
{{#include ../../../crates/core/maui/examples/testing.rs:56:77}}
```

## 等待后台工作 {#await-background-work}

`cx.spawn` 在前台执行异步闭包，等待期间可处理其他工作。用 `cx.background_executor().spawn` 执行后台计算，只传递后台线程可拥有的数据。返回前台后通过弱引用更新实体。跨越 `.await` 时，实体和窗口可能已销毁。

```rust
{{#include ../../../crates/core/maui/examples/testing.rs:455:465}}
```

## 任务生命周期 {#task-lifetime}

`Task<T>` 表示已启动的工作。等待它取得结果，丢弃句柄通常会取消任务。需要与实体同寿命时把任务保存在实体中。需要独立完成时显式分离并处理错误。

## 定时器 {#timers}

使用 `cx.background_executor().timer(duration).await` 等待，不阻塞前台线程。测试执行器可以驱动这类定时器。参见[测试](./testing.md#use-executor-timers)。

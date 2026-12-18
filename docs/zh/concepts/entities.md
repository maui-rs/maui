---
title: "实体与数据流"
description: "创建和更新实体，观察状态变化并发送事件。"
---

# 实体与数据流

[English](../../src/concepts/entities.md) · 简体中文

`Entity<T>` 是对应用内状态的强引用。视图也由实体管理。参考 `ownership_post` 和 `testing` 示例。

```rust
{{#include ../../../crates/core/maui/examples/ownership_post.rs:24:42}}
```

## 创建实体 {#create-an-entity}

调用 `cx.new`，构造闭包接收新实体的 `Context<T>`。保存返回的 `Entity<T>` 以便后续访问。克隆句柄会保留同一个实体，最后一个强引用释放时实体销毁。

## 读取和更新状态 {#read-and-update-state}

`counter.read(cx)` 通过 `&App` 获得只读借用。需要闭包时使用 `read_with`。写入时使用 `counter.update(cx, |counter, cx| ...)`，并在修改影响界面时调用 `cx.notify()`。同一实体正在更新时避免再次借用它。

## 用 `WeakEntity` 避免引用环 {#weak-entity}

子实体指回父实体或保存回调时，用 `entity.downgrade()` 创建弱引用。访问前通过 `upgrade()` 检查实体是否仍存在。回调结束或实体销毁时允许任务退出。

## 监听其他实体 {#observe-state-changes}

在监听方的上下文中注册订阅，由框架在被观察方发生变化时调用。

### 观察状态变化 {#notifications}

`cx.observe` 注册观察者。被观察方调用 `cx.notify()` 后，框架会使相关视图失效并通知观察者。观察者重新读取当前状态。

### 发送带类型的事件 {#send-typed-events}

在发送方实现 `EventEmitter<Event>` 并调用 `cx.emit(event)`。监听方通过 `cx.subscribe` 接收事件及其数据，适合表达具体操作。

### 选择订阅的生命周期 {#keep-subscriptions-alive}

保存 `Subscription`，丢弃时停止订阅。若需要在两个实体都存活期间持续监听，可调用 `detach()`。避免回调持有强引用形成循环。

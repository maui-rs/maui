---
title: "概览"
description: "从状态所有权和渲染流程入手学习 MAUI。"
---

# 概览

[English](../../src/concepts/overview.md) · 简体中文

`App` 持有实体状态，通过 `App` 或 `Context<T>` 访问。实现 `Render` 的实体就是视图。每一帧从窗口根视图开始，视图构造元素树，框架计算布局并绘制。

## 按目标阅读 {#find-the-concept-you-need}

先了解[实体与数据流](./entities.md)和[上下文](./contexts.md)，再学习[视图和元素](./views-elements.md)。键盘交互涉及[焦点](./focus.md)与[动作和快捷键](./actions.md)。需要后台工作时阅读[异步任务](./async.md)，最后用[测试](./testing.md)验证行为。

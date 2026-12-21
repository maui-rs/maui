---
title: 外部语言与 FFI
description: 从 Python 或 C 提交 MAUI 界面，接收按钮事件和释放窗口。
---

# 外部语言与 FFI

[English](../src/ffi.md) · 简体中文

通过 C 接口提交视图树、更新单个节点并接收 MAUI 事件。

## 运行 Python 计数器 {#counter}

安装[桌面构建工具](./quick-start.md#create-a-project)和 Python 3。在 [MAUI 仓库](https://github.com/maui-rs/maui)根目录构建动态库并运行示例。

```sh
cargo build -p maui_ffi --features native
python3 crates/interop/maui_ffi/examples/counter.py target/debug/libmaui_ffi.dylib
```

上例使用 macOS。Linux 和 FreeBSD 使用 `libmaui_ffi.so`，Windows 使用 `maui_ffi.dll`。点击按钮更新计数。默认构建只维护界面状态，`native` 启用桌面窗口。

## 提交界面 {#submit}

1. 用 `maui_window_create` 创建独立的界面状态，初始修订号为 0。
2. 参照 [`maui.h`](https://github.com/maui-rs/maui/blob/main/crates/interop/maui_ffi/include/maui.h) 组织指令批次。每批包含窗口、请求编号、预期修订号、指令和 UTF-8 数据。
3. 调用 `maui_submit`。整批成功后修订号递增一次，失败时界面保持原样。返回后即可复用输入缓冲区。
4. 在进程主线程调用 `maui_window_run` 打开桌面窗口，每个进程限一次。

调用返回前，请保持输入缓冲区可读且内容不变。输出缓冲区必须可写、满足对齐要求且互不重叠。

## 接收事件 {#events}

在外部工作线程上用 `maui_wait_event` 等待事件，或用 `maui_poll_event` 非阻塞读取。WebAssembly 端使用轮询。按钮事件包含节点、绑定、请求和修订号。

收到 `MAUI_CAPABILITIES_CHANGED` 后调用 `maui_window_capability_state`。首次绘制前 `mounted` 为 0。用 `maui.h` 的 `MAUI_CAP_*` 标志检查 `supported`、`pending` 和 `inactive`。`maui_window_capabilities` 只返回 `supported`。

通过 `MAUI_BIND` 绑定 `MAUI_FOCUS`、`MAUI_KEY_DOWN`、`MAUI_KEY_UP` 或 `MAUI_PINCH`，再用 `maui_next_event(window, 0, &event)` 读取按键、修饰键、位置和阶段。所有读取函数共用同一队列，每个窗口应由一处统一消费事件。

给 `MAUI_LIST` 设置高度并添加等高行。MAUI 会测量样本行，按可见范围创建元素。

`MAUI_ROW` 横向排列子节点，`MAUI_SCROLL` 在限定高度内纵向滚动。用 `MAUI_SET_TEXT` 设置 `MAUI_IMAGE` 的图片路径或 `MAUI_INPUT` 的初始值。为输入框绑定 `MAUI_CHANGE` 后即可编辑。收到变更事件时使用 `maui_read_text` 读取最新值，后续提交使用新的修订号。

窗口关闭后，等待函数返回 `MAUI_CLOSED`。调用 `maui_window_destroy` 释放句柄。

## 容量限制与错误恢复 {#limits}

| 资源       | 上限                                        |
| ---------- | ------------------------------------------- |
| 单次提交   | 24 MiB，最多 262,144 条指令                 |
| 界面树     | 65,536 个节点，最大深度 64                  |
| UTF-8 文本 | 每个窗口保留的文本和每批复制的文本各 16 MiB |
| 事件队列   | 每个窗口 256 条                             |

- `MAUI_REVISION_CONFLICT` 表示界面已更新。用 `maui_window_revision` 和 `maui_read_text` 读取最新状态，重新生成指令批次。
- `maui_activate` 返回 `MAUI_QUEUE_FULL` 时，先读取待处理事件再重试。收到 `MAUI_OVERFLOW` 表示原生事件可能丢失，请重新同步状态。

## iOS / iPadOS、tvOS 和 watchOS {#ios}

启用 `native`，静态链接 `maui_ffi`，并使用 MAUI 对应平台模板中的 `Info.plist`。应用启动时在主线程调用一次 `maui_window_run`。它会在 iOS 和 tvOS 上启动 UIKit，在 watchOS 上启动手表应用。已有事件循环的应用可[嵌入视图](#embed)。

## 嵌入已有 MAUI 应用 {#embed}

在 Rust 应用的 `maui_ffi` 依赖中启用 `view`，即可在桌面、iOS、tvOS、watchOS、Android、HarmonyOS 和 Web 中显示外部 UI。用 `maui_window_create` 获取句柄，在应用的 UI 线程上绑定一次。

```rust
fn external_ui(id: u64, cx: &mut maui::App) -> maui::Entity<maui_ffi::ForeignView> {
    maui_ffi::bind_view(id, cx).expect("bind MAUI view")
}
```

将返回的实体用作窗口根视图或子视图。在同一份库实例中调用 `maui_submit`，连续提交会合并刷新通知。Web 端需从同一个 Wasm 实例调用。收到 `MAUI_READY` 后视图已绑定。移除并释放视图会关闭事件队列，句柄所有者仍需调用 `maui_window_destroy`。

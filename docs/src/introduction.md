---
title: "About MAUI"
description: "What you can share across platforms and what still needs platform-specific work."
---

# About MAUI

English · [简体中文](../zh/introduction.md)

**MAUI** stands for **Multi-platform App UI**. You describe a view in Rust, handle input and update its state. MAUI lays out and draws that view on desktop, mobile, TVs, watches, the web and WeChat Mini Programs.

## What can I share? {#start-here}

| Task                                      | Where it belongs                                          |
| ----------------------------------------- | --------------------------------------------------------- |
| Layout, styling, gestures and state       | [Rust views in `src/ui.rs`](./concepts/views-elements.md) |
| Window size, app name and icons           | [Settings in `Cargo.toml`](./app/platform-projects.md)    |
| Permissions and lifecycle callbacks       | [Platform files](./app/platform-projects.md#files)        |
| A device capability used by several views | [A plugin with a typed Rust API](./extensions.md)         |

## Current scope {#status}

MAUI is under active development. Public APIs can change before 1.0.

- **Desktop** supports multiple windows, text editing and keyboard shortcuts.
- **Mobile** uses the available screen area. Android and HarmonyOS currently support one window. Test system input and device permissions on each target.
- **[HarmonyOS PCs](./platforms/harmonyos.md)** support a resizable window, keyboard input and mouse events.
- **[Apple TV](./platforms/tvos.md)** sends remote arrow and Select key events to the focused element.
- **[Apple Watch](./platforms/watchos.md)** and **[HarmonyOS smartwatches](./platforms/harmonyos.md#wearable)** support touch and crown scrolling.
- **Web** draws into a browser canvas. Each WeChat page opens its own MAUI window.
- **Other languages** can control columns, text and buttons through the [C API](./ffi.md).

Start with [the counter](./quick-start.md), then learn [how a view manages state](./concepts/overview.md).

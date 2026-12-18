---
title: "FreeBSD"
description: "安装 FreeBSD 依赖并在 Wayland 或 X11 会话中运行 MAUI 应用。"
---

# FreeBSD

[English](../../src/platforms/freebsd.md) · 简体中文

使用 Wayland 或 X11 图形会话和兼容的显卡驱动。MAUI 尚未限定最低 FreeBSD 版本。

## 系统依赖 {#system-dependencies}

使用系统自带的编译器。以管理员身份安装以下软件包。

```sh
pkg install pkgconf fontconfig wayland libxkbcommon libxcb vulkan-loader
```

## 运行桌面应用 {#run}

在图形会话中按[快速入门](../quick-start.md)创建应用。模板默认启用 `wayland` 和 `x11`。手动配置项目时，请为 `maui_platform` 至少启用其中一项。

## 构建与打包 {#package}

在 FreeBSD 上运行 `maui build freebsd --release`。安装 FPM 和 pkg 后，使用 `--format pkg` 打包可执行文件和启动项。

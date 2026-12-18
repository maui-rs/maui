---
title: "Linux"
description: "为 X11 和 Wayland 安装系统依赖并选择后端。"
---

# Linux

[English](../../src/platforms/linux.md) · 简体中文

按发行版安装系统依赖，在 Wayland 或 X11 图形会话中运行应用。

## 支持的版本 {#supported-versions}

使用[稳定版 Rust](../quick-start.md#create-a-project) 和支持 Vulkan 或 OpenGL 的图形驱动。项目没有统一规定最低发行版，请在目标系统上验证。

## 系统依赖 {#system-dependencies}

先安装编译工具、Fontconfig、显示协议开发包和 Vulkan 加载器。另行安装 GPU 驱动。

### Debian 与 Ubuntu（apt） {#apt}

```sh
sudo apt update
sudo apt install build-essential pkg-config libfontconfig-dev \
  libwayland-dev libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1
```

### Fedora（dnf） {#dnf}

```sh
sudo dnf install gcc pkgconf-pkg-config fontconfig-devel \
  wayland-devel libxkbcommon-devel libxcb-devel libxkbcommon-x11-devel \
  vulkan-loader
```

### Arch Linux（pacman） {#pacman}

```sh
sudo pacman -Syu --needed gcc pkgconf fontconfig \
  wayland libxkbcommon libxcb libxkbcommon-x11 vulkan-icd-loader
```

## `maui_platform` 功能 {#maui-platform-features}

`maui_platform` 默认启用 `wayland` 和 `x11`。前者连接 Wayland 合成器，后者连接 X 服务器或 XWayland。如果关闭默认功能，请至少保留其中一项以创建可见窗口。

## 平台说明 {#platform-notes}

从图形会话运行。启用两种后端时优先检查 `WAYLAND_DISPLAY`，再检查 `DISPLAY`。若只希望应用连接指定后端，单独启用它并分别测试。

## 构建与打包 {#package}

在 Linux 上运行 `maui build linux --release`。如需 `--format deb` 或 `--format rpm`，请安装 FPM 和发行版打包工具。在 `platforms/linux/app.desktop` 中调整启动项。

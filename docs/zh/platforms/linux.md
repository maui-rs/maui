---
title: "Linux"
description: "在 Linux 上使用 X11 或 Wayland 构建并运行 MAUI 应用。"
---

# Linux

[English](../../src/platforms/linux.md) · 简体中文

按发行版安装系统依赖，在 X11 或 Wayland 图形会话中运行应用。

## 支持的版本 {#supported-versions}

使用 [MAUI 所需的 Rust 工具链](../quick-start.md#create-a-project) 和支持 Vulkan 或 OpenGL 的图形驱动。

MAUI 不限定 Linux 发行版的最低版本。发布二进制文件前，请在计划支持的最早版本上测试。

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

`maui_platform` 默认启用两种后端。如果关闭默认功能，请至少启用其中一项以创建窗口。

- `wayland` 连接 Wayland 合成器。
- `x11` 连接 X 服务器，包括 XWayland。

## 平台说明 {#platform-notes}

- 同时启用两种后端时，若 `WAYLAND_DISPLAY` 非空，MAUI 会选择 Wayland。否则，若 `DISPLAY` 非空，则选择 X11。连接失败时不会自动切换后端。
- Wayland 合成器需支持 `xdg-shell`。分数缩放还需要额外的协议支持。
- 如需系统文件对话框，请安装 `xdg-desktop-portal` 和适用于当前桌面环境、支持文件选择的后端。创建普通窗口无需安装这些组件。

## 构建与打包 {#package}

在 Linux 上运行 `maui build linux --release`。如需 `--format deb` 或 `--format rpm`，请安装 FPM 和发行版打包工具。在 `platforms/linux/app.desktop` 中调整启动项。

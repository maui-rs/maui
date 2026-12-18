---
title: Linux
description: Build and run MAUI apps on Linux with Wayland or X11.
---

# Linux

English · [简体中文](../../zh/platforms/linux.md)

Install the packages for your distribution and run your app in a Wayland or X11 session.

## Supported versions {#supported-versions}

Use the [Rust toolchain for MAUI](../quick-start.md#create-a-project) and a graphics
driver that provides a compatible Vulkan or OpenGL adapter.

If you distribute a binary, test it on the oldest systems you plan to support.
MAUI does not require a specific Linux distribution or release.

## System dependencies {#system-dependencies}

Install native build tools, Fontconfig, libraries for both backends, and the
Vulkan loader. Install your GPU's driver separately.

### Debian and Ubuntu (apt) {#apt}

```sh
sudo apt update
sudo apt install build-essential pkg-config libfontconfig-dev \
  libwayland-dev libxkbcommon-dev libxcb1-dev libxkbcommon-x11-dev libvulkan1
```

### Fedora (dnf) {#dnf}

```sh
sudo dnf install gcc pkgconf-pkg-config fontconfig-devel \
  wayland-devel libxkbcommon-devel libxcb-devel libxkbcommon-x11-devel \
  vulkan-loader
```

### Arch Linux (pacman) {#pacman}

```sh
sudo pacman -Syu --needed gcc pkgconf fontconfig \
  wayland libxkbcommon libxcb libxkbcommon-x11 vulkan-icd-loader
```

## `maui_platform` features {#maui-platform-features}

`maui_platform` enables both backends by default. If you disable default
features, keep at least one backend enabled to open a window.

- `wayland` connects to a Wayland compositor.
- `x11` connects to an X server, including XWayland when available.

Each backend brings in the renderer and text
system, so you don't need `font-kit` on Linux or FreeBSD.

## Platform notes {#platform-notes}

- Run your app from a graphical session. With both backends enabled, MAUI
  selects Wayland when `WAYLAND_DISPLAY` is set and nonempty. Otherwise, it
  selects X11 when `DISPLAY` is set and nonempty. If the selected display is
  unreachable, MAUI does not retry with the other backend.
- Use a Wayland compositor that supports `xdg-shell`. Features such as
  fractional scaling need additional protocols that not all compositors support.
- For native file dialogs, install `xdg-desktop-portal` and a portal backend with
  a file chooser for your desktop session. A basic MAUI window doesn't need a
  portal.

## Build and package {#package}

Run `maui build linux --release` on Linux. Install FPM and the distribution packaging tools for `--format deb` or `--format rpm`. Edit `platforms/linux/app.desktop` to customize the launcher.

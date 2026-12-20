---
title: Linux
description: Build and run MAUI apps on Linux with X11 or Wayland.
---

# Linux

English · [简体中文](../../zh/platforms/linux.md)

Install the packages for your distribution and run your app in an X11 or Wayland session.

## Supported versions {#supported-versions}

Use the [Rust toolchain for MAUI](../quick-start.md#create-a-project) and a graphics driver that supports Vulkan or OpenGL.

MAUI has no minimum Linux distribution version. Test your binaries on the oldest release you support.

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

## Platform notes {#platform-notes}

- With both backends enabled, MAUI selects Wayland if `WAYLAND_DISPLAY` is nonempty. Otherwise, it selects X11 if `DISPLAY` is nonempty. If the connection fails, MAUI does not switch backends.
- Wayland requires a compositor that supports `xdg-shell`. Fractional scaling requires additional protocol support.
- For native file dialogs, install `xdg-desktop-portal` and a portal backend that provides a file chooser for your desktop. Basic windows work without a portal.

## Build and package {#package}

Run `maui build linux --release` on Linux. Install FPM and the distribution packaging tools for `--format deb` or `--format rpm`. Edit `platforms/linux/app.desktop` to customize the launcher.

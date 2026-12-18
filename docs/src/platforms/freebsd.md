---
title: "FreeBSD"
description: "Install FreeBSD packages and run a MAUI app on Wayland or X11."
---

# FreeBSD

English · [简体中文](../../zh/platforms/freebsd.md)

Use a graphical session with Wayland or X11 and a compatible graphics driver. MAUI does not specify a minimum FreeBSD release.

## System dependencies {#system-dependencies}

Use the system compiler. As root, install the required packages.

```sh
pkg install pkgconf fontconfig wayland libxkbcommon libxcb vulkan-loader
```

## Run a desktop app {#run}

Follow the [Quick Start](../quick-start.md) from your desktop session. The template enables both `wayland` and `x11`. If you configure a project by hand, enable at least one of them on `maui_platform`.

## Build and package {#package}

Run `maui build freebsd --release` on FreeBSD. Install FPM and pkg to package the binary and desktop entry with `--format pkg`.

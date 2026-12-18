---
title: macOS
description: Set up Xcode and Metal to build and run a MAUI app on macOS.
---

# macOS

English · [简体中文](../../zh/platforms/macos.md)

## System requirements {#supported-versions}

MAUI runs on macOS 12.0 or later on a Mac with Metal support.

## System dependencies {#system-dependencies}

[Install Rust and the MAUI CLI](../quick-start.md#create-a-project). Open [Xcode](https://developer.apple.com/xcode/) and install the macOS components when prompted. Check your setup and launch the app from its project directory.

```sh
maui doctor macos
maui run macos
```

## Default features {#maui-platform-features}

The app template uses the `maui_platform` defaults. The `font-kit` feature renders text and `runtime_shaders` compiles Metal shaders when the renderer starts.

## Compile shaders at build time {#platform-notes}

If you disable `runtime_shaders`, install the Metal toolchain in Xcode and verify both tools.

```sh
xcrun --sdk macosx metal --version
xcrun --sdk macosx --find metallib
```

## Build and package {#package}

Use `maui build macos --release` for an app bundle or add `--format dmg` to create a disk image. Set `MAUI_MACOS_SIGN_IDENTITY` for signing. The default is ad hoc. Notarization is separate.

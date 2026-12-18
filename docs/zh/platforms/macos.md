---
title: "macOS"
description: "配置 Xcode，在 macOS 上运行和打包 MAUI 应用。"
---

# macOS

[English](../../src/platforms/macos.md) · 简体中文

## 系统要求 {#supported-versions}

MAUI 支持 macOS 12.0 及以上版本，需要支持 Metal 的 Mac。

## 系统依赖 {#system-dependencies}

[安装 Rust 和 MAUI CLI](../quick-start.md#create-a-project)，打开 [Xcode](https://developer.apple.com/xcode/)，按提示安装 macOS 组件。在应用目录检查开发环境并启动应用。

```sh
maui doctor macos
maui run macos
```

## 默认功能 {#maui-platform-features}

`maui_platform` 默认启用 `font-kit` 渲染文字，启用 `runtime_shaders` 在渲染器启动时编译 Metal 着色器。新建项目可直接使用。

## 离线编译着色器 {#platform-notes}

如果手动禁用了 `runtime_shaders`，请在 Xcode 中安装 Metal 工具链，并确认以下命令都能找到对应工具。

```sh
xcrun --sdk macosx metal --version
xcrun --sdk macosx --find metallib
```

## 构建与打包 {#package}

运行 `maui build macos --release` 构建应用包，加 `--format dmg` 生成磁盘映像。设置 `MAUI_MACOS_SIGN_IDENTITY` 指定签名身份，默认使用临时签名。公证需单独完成。

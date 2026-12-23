---
title: "Android"
description: "构建 APK 或 Android App Bundle，在 Android 设备上运行 Rust 界面。"
---

# Android

[English](../../src/platforms/android.md) · 简体中文

MAUI 支持 **API 21+**，当前 CLI 仅打包 **arm64**（64 位 ARM）应用。安装 Android SDK 36、NDK、含 `jlink` 的完整 JDK 和 Gradle 9.3.1。工程采用 AGP 9.1.1 和内置 Kotlin。设置 `ANDROID_HOME`，自定义安装位置可通过 `ANDROID_NDK_HOME`、`GRADLE_HOME` 和 `MAUI_JAVA_HOME` 指定。

## 构建与运行 {#window}

```sh
maui doctor android
maui devices android
maui run android
maui build android --format apk
maui build android --format aab --release
```

`maui run` 通过 ADB 安装和启动，可加 `-d 设备ID` 选择设备。MAUI 会打包 Rust 动态库，在 Activity 启动时接入插件。产物位于 `build/android/`。

## 修改 Android 应用 {#host}

在 `platforms/android/app/src/main/AndroidManifest.xml` 声明权限和启动类。在 `kotlin/` 下按包名查找 `MainActivity.kt`。例如，`maui new notes --org com.example` 生成 `kotlin/com/example/notes/MainActivity.kt`。覆盖生命周期方法时调用对应的 `super` 方法。MAUI 在构建时提供 `MauiActivity` 基类。`maui run android` 通过 APK 识别启动类。

## 签名 {#signing}

调试 APK 使用调试密钥。发布签名需要将 `MAUI_ANDROID_KEYSTORE` 设为密钥库绝对路径，通过密钥管理工具提供 `MAUI_ANDROID_KEY_ALIAS`、`MAUI_ANDROID_STORE_PASSWORD` 和 `MAUI_ANDROID_KEY_PASSWORD`。未设置密钥库时生成未签名的发布包。测试安装使用 APK，Google Play 分发使用 AAB。

## 图形要求 {#graphics}

单窗口宿主转发触控、显示帧和生命周期事件。Vulkan 需要 API 24 及以上和兼容驱动。不可用时 MAUI 会尝试 OpenGL ES 3.0。

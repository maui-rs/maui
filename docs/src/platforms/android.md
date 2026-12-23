---
title: "Android"
description: "Build an APK or Android App Bundle and run the Rust UI on an Android device."
---

# Android

English · [简体中文](../../zh/platforms/android.md)

MAUI requires **API 21+**. The CLI currently builds for **arm64** (64-bit ARM) only. Install Android SDK 36, the NDK, a full JDK with `jlink` and Gradle 9.3.1. The project uses AGP 9.1.1 and built-in Kotlin. Set `ANDROID_HOME` and, for custom installations, `ANDROID_NDK_HOME`, `GRADLE_HOME` and `MAUI_JAVA_HOME`.

## Build and run {#window}

```sh
maui doctor android
maui devices android
maui run android
maui build android --format apk
maui build android --format aab --release
```

`maui run` uses ADB. Add `-d ID` to select a device. MAUI packages the Rust library and attaches plugins when the Activity starts. Artifacts are under `build/android/`.

## Customize the Android app {#host}

Declare permissions and the launcher in `platforms/android/app/src/main/AndroidManifest.xml`. Look for `MainActivity.kt` under `kotlin/` using the package path. For example, `maui new notes --org com.example` creates `kotlin/com/example/notes/MainActivity.kt`. Call the corresponding `super` method when overriding lifecycle callbacks. MAUI supplies the `MauiActivity` base class at build time. `maui run android` reads the launcher from the APK.

## Signing {#signing}

Debug APKs use a debug key. To sign release builds, set `MAUI_ANDROID_KEYSTORE` to an absolute path and provide `MAUI_ANDROID_KEY_ALIAS`, `MAUI_ANDROID_STORE_PASSWORD` and `MAUI_ANDROID_KEY_PASSWORD` through your secret store. Without a keystore the release is unsigned. Install APKs for testing and use AABs for Play delivery.

## Graphics {#graphics}

The single-window host forwards touch events, display frames and lifecycle changes. Vulkan requires API 24+ and a compatible driver. MAUI falls back to OpenGL ES 3.0 when Vulkan is unavailable.

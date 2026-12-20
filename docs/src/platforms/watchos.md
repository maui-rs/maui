---
title: "watchOS"
description: "Build and run an app for Apple Watch in Simulator or on a device."
---

# watchOS

English · [简体中文](../../zh/platforms/watchos.md)

MAUI targets **watchOS 26.0+**. Use an Apple silicon Mac with Xcode, the watchOS SDK and its simulator runtime.

MAUI draws the same Rust views with Core Graphics on a system canvas. Taps and drags produce touch events. Digital Crown rotation produces scroll events. The template creates a standalone watch app.

## Simulator {#build}

Use `maui new my_app --platforms watchos` to create a project for Apple Watch only. To add support to an existing project, run `maui platform init watchos`.

```sh
maui doctor watchos
maui emulators watchos
maui build watchos
maui run watchos
```

To choose a simulator, run `maui run watchos -d SIMULATOR_ID`.

## Device signing {#signing}

Set the bundle ID in `platforms/watchos/Info.plist` or [Cargo.toml](../app/platform-projects.md#identity). Set `MAUI_WATCHOS_SIGN_IDENTITY` to the signing identity and `MAUI_WATCHOS_PROFILE` to the path of the matching provisioning profile.

```sh
maui devices watchos
maui run watchos --physical -d DEVICE_ID
maui build watchos --format ipa --release
```

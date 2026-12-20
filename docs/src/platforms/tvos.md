---
title: "tvOS"
description: "Build and run an app for Apple TV in Simulator or on a device."
---

# tvOS

English · [简体中文](../../zh/platforms/tvos.md)

MAUI targets **tvOS 15.0+**. Use an Apple silicon Mac with Xcode, the tvOS SDK and its simulator runtime.

MAUI draws with Metal. Remote arrows produce `left`, `right`, `up` and `down` key events. Select produces `enter` and Play/Pause produces `space`. Use `track_focus` to associate a focus handle with an element. Call `window.focus(&focus, cx)` once to give it initial focus.

## Simulator {#build}

Use `maui new my_app --platforms tvos` to create a project for Apple TV only. To add support to an existing project, run `maui platform init tvos`.

```sh
maui doctor tvos
maui emulators tvos
maui build tvos
maui run tvos
```

To choose a simulator, run `maui run tvos -d SIMULATOR_ID`.

## Device signing {#signing}

Set the bundle ID in `platforms/tvos/Info.plist` or [Cargo.toml](../app/platform-projects.md#identity). Set `MAUI_TVOS_SIGN_IDENTITY` to the signing identity and `MAUI_TVOS_PROFILE` to the path of the matching provisioning profile.

```sh
maui devices tvos
maui run tvos --physical -d DEVICE_ID
maui build tvos --format ipa --release
```

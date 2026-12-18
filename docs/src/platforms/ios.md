---
title: "iOS / iPadOS"
description: "Build a simulator app or sign an IPA for an iPhone or iPad."
---

# iOS / iPadOS

English · [简体中文](../../zh/platforms/ios.md)

The minimum deployment target for iOS and iPadOS is **15.0**. Install Xcode and the simulator runtime. MAUI selects the Rust target for the simulator or device and installs it if needed. SwiftPM plugins build automatically.

## Build the app {#build}

```sh
maui doctor ios
maui build ios
```

On Intel Macs the simulator target is `x86_64-apple-ios`.

## Run in Simulator {#run}

Select a simulator from `maui emulators ios`. Run `maui run ios -d ID` or use `maui run ios` for an already booted device.

## Device signing {#signing}

Set [`identifier`](../app/platform-projects.md#identity) in `Cargo.toml` or use the bundle ID from `platforms/ios/Info.plist`. Set `MAUI_IOS_SIGN_IDENTITY` to your installed signing identity and `MAUI_IOS_PROFILE` to the matching provisioning profile. Put optional capabilities in `platforms/ios/Entitlements.plist`.

```sh
maui run ios --physical -d DEVICE_ID
maui build ios --format ipa --release
```

An IPA is a signed archive for the distribution method in your profile. App Store validation and upload are separate steps.

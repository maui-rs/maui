---
title: Native Plugin Integration
description: Connect a device information plugin to Swift, Kotlin, the OpenHarmony NDK or a WeChat Mini Program.
---

# Native Plugin Integration

English · [简体中文](../zh/native-plugins.md)

From your MAUI app directory, create and add a device information plugin. Select the targets you need.

```sh
maui create -t plugin ../phone_info --native --platforms=ios,macos,tvos,watchos,android,ohos,mp-wechat
maui add --path ../phone_info
maui plugins
```

Use [service lookup](./extensions.md#services) with `dyn phone_info::DeviceInfo`. The Rust service's `system_level()` returns the Apple OS major version or the mobile SDK API level. It returns `None` when this information is unavailable.

The paths below refer to the **plugin project** unless marked as app files.
For the app's own startup code and permissions, see
[Basic Configuration](./app/platform-projects.md).
With [`--federated`](./extensions.md#platform-dependencies), each platform directory has its own `Cargo.toml` and ships its native files in that crate.

MAUI detects `Package.swift`, `PlatformPlugin.kt` and `PlatformPlugin.ets` in the platform directories and selects SwiftPM, Kotlin and ArkTS respectively. WeChat Mini Programs default to `index.ts`. Other implementations default to Rust. Set `backend` to override detection or `entry` to specify an adapter path relative to the crate root.

## Apple platforms {#apple}

Edit the Swift files in `Sources/` under `platforms/ios/`, `platforms/macos/`, `platforms/tvos/` or `platforms/watchos/`. Each directory has its own `Package.swift`. To share a Swift package, place it under `platforms/apple/` and point `build.rs` to that directory. MAUI builds and links the Swift package for the selected target. Check availability before calling device-specific APIs.

## Android {#android}

With `--org com.example`, the Kotlin package for `phone_info` is `com.example.phone_info`. A federated plugin uses the implementation crate name, giving `com.example.phone_info_android`. The plugin keeps its own prefix in apps from other organizations.

Call Android APIs in `platforms/android/PlatformPlugin.kt`. Run `maui build android` to compile the Kotlin sources and Rust library. The Activity loads the library and calls `MauiPlugins.attach()` and `detach()` automatically. Only export a module when integrating with your own Android host.

In Kotlin plugins for new apps, import `rs.maui.generated.MauiPluginHost`. Call `withActivity { activity -> … }` on the main thread to access the current Activity during the callback. Use `requestPermissions(arrayOf("android.permission.CAMERA")) { result -> … }` for a [declared permission](./extensions.md#permissions). Results map permission names to booleans. A missing Activity, a cancelled request or another pending request gives `null`.

```sh
maui plugins --platform android --export mauiAndroid
```

Declare fixed Maven coordinates in the Kotlin plugin’s Cargo.toml. MAUI includes them in the application build and the exported Gradle module.

```toml
[package.metadata.maui.plugin.android]
dependencies = ["androidx.browser:browser:1.9.0"]
```

Register handlers with `MauiPluginHost.register`. Use `MauiPluginHost.launch` to start a picker or another system activity and receive its result. Complete each request once.

Place helper `.kt` and `.java` files alongside the Android entry point or in its subdirectories. MAUI exports each language to its Gradle source set.

## HarmonyOS {#ohos}

Phones, tablets, PCs and [smartwatches](./platforms/harmonyos.md#wearable) share `ohos`. The template reads the API level through the NDK in `platforms/ohos/mod.rs`.

Omit `devices` to support phones, tablets and PCs (API 22+) and smartwatches (API 20+). To restrict support, list each device type and its **minimum compatible API level**. This plugin supports phones and smartwatches.

```toml
[package.metadata.maui.plugin.ohos]
devices = { phone = "22", wearable = "20" }
```

The same package registers this plugin on phones and skips it on tablets and PCs. Apps can check availability with `cx.service`. Plugins can call `maui_plugin::ohos::device_type()` to identify the device. Use `tablet` for tablets and `2in1` for PCs.

MAUI checks permissions and the minimum compatible version (`compatibleSdkVersion`) per package. Plugin requirements leave `targetSdkVersion` unchanged. A watch-only plugin adds no permission requirements to the regular package. Use `min-version` instead of `devices` when all four types share one minimum.

For UIAbility access or ArkUI components, add `platforms/ohos/PlatformPlugin.ets` and remove `backend = "ndk"` from the native template. Enable the following options as needed.

```toml
[package.metadata.maui.plugin.ohos]
view = true
detach = true
```

Export an asynchronous `invoke(method, args, context, ui)` from `platforms/ohos/PlatformPlugin.ets`. Return a JSON-serializable value. MAUI packages nested `.ts` and `.ets` modules. The optional `view` and `detach` flags require the exports `@Builder MauiPluginView()` and `detach()` respectively.

For Android and HarmonyOS, obtain `services.adapter()?` during Rust registration and use `adapter.call(method, args).await`. Pending requests return `Error::Disconnected` when the host disconnects.

## WeChat Mini Programs {#mp-wechat}

Use the Rust service in `src/ui.rs` to read the device platform. Call the asynchronous method in a `cx.listener` click handler.

```rust
if let Some(info) = cx.service::<dyn phone_info::DeviceInfo>() {
    cx.spawn(async move |_, _| {
        match info.device_platform().await {
            Ok(platform) => println!("{platform}"),
            Err(error) => eprintln!("{error}"),
        }
    })
    .detach();
}
```

Implement the Rust interface in `platforms/mp-wechat/mod.rs`. During registration, `services.adapter()?` binds the adapter to the selected plugin. The template calls `self.0.call("operatingSystem", vec![]).await` to invoke the function exported by `index.ts` in that directory. Return a JSON-serializable value or a Promise of one. MAUI matches each request to its reply and checks the Rust return type.

For per-page state, export `createPagePlugin(page)` from `index.ts` and return an object with methods and an optional `dispose()`. MAUI disposes the instance on unload and ignores late results. For a Rust-only implementation set `backend = "rust"` under `[package.metadata.maui.plugin.mp-wechat]` and omit the TypeScript file and adapter.

For TypeScript adapters, install the compiler in the app directory and follow the [Mini Program guide](./platforms/mp-wechat.md#build).

```sh
npm install --prefix platforms/mp-wechat
maui build mp-wechat
```

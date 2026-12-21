---
title: "HarmonyOS"
description: "Build a HarmonyOS HAP or App Pack with the MAUI CLI."
---

# HarmonyOS

English · [简体中文](../../zh/platforms/harmonyos.md)

Phones, tablets and PCs require **API 22+**. [Smartwatches](#wearable) require **API 20+**. The CLI builds **arm64** packages.

Install the HarmonyOS SDK and DevEco tools. On custom installations set `DEVECO_HOME` to the directory containing `tools/` and `sdk/`. The SDK path can be overridden with `DEVECO_SDK_HOME`.

## Build and run {#window}

```sh
maui doctor ohos
maui build ohos --format hap
maui build ohos --format app --release
maui devices ohos
maui run ohos
```

Edit `platforms/ohos/AppScope/app.json5` to set your bundle name. Edit permissions and the launch Ability in `entry/src/main/module.json5`. `maui run ohos` reads `mainElement`. MAUI invokes OHPM and Hvigor and writes packages to `build/ohos/`. A HAP is installable via HDC. The App Pack is for AppGallery Connect.

The default `module.deviceTypes` list is `["phone", "tablet", "2in1"]`. Use `2in1` for PCs. Edit `platforms/ohos/entry/src/main/module.json5` to narrow the list. PC windows support titles, resizing, minimize, maximize, fullscreen and close confirmation.

## Smartwatches {#wearable}

Use `--wearable` to build a separate package for HarmonyOS smartwatches (**API 20+**). The lightweight `liteWearable` profile is unsupported.

```sh
maui build ohos --wearable
maui run ohos --wearable -d DEVICE_ID
```

The package goes to `build/ohos/wearable/`. MAUI sets `deviceTypes` to `["wearable"]` in the staging directory only. Apps and plugins share the `ohos` platform. Run `maui platform check ohos --wearable` to check [plugin requirements](../native-plugins.md#ohos).

Round displays use an inscribed square by default. For an edge-to-edge layout, call `window.set_round_screen_avoidance(false)` and use `window.visible_bounds_for_band(px(40.)..px(80.))` to fit a row inside the curved edges. Turn the crown to scroll a list.

## Signing {#signing}

Set `MAUI_OHOS_SIGNING_CONFIG` to an external JSON file containing one DevEco signing configuration object with `name`, `type` and `material`. Use absolute paths and keep the file outside version control. Physical devices need a matching signed HAP. Use `-d ID` to select a target.

## Graphics {#graphics}

The ArkTS host displays the Rust view in one window using an XComponent. MAUI tries Vulkan first and falls back to OpenGL ES.

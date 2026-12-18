---
title: "HarmonyOS"
description: "Build a HarmonyOS HAP or App Pack with the MAUI CLI."
---

# HarmonyOS

English · [简体中文](../../zh/platforms/harmonyos.md)

MAUI requires **API 22+**. The CLI currently builds for **arm64** (64-bit ARM) only. Install the HarmonyOS SDK and DevEco tools. On custom installations set `DEVECO_HOME` to the directory containing `tools/` and `sdk/`. The SDK path can be overridden with `DEVECO_SDK_HOME`.

## Build and run {#window}

```sh
maui doctor ohos
maui build ohos --format hap
maui build ohos --format app --release
maui devices ohos
maui run ohos
```

Edit `platforms/ohos/AppScope/app.json5` to set your bundle name. Edit permissions and the launch Ability in `entry/src/main/module.json5`. `maui run ohos` reads `mainElement`. MAUI invokes OHPM and Hvigor and writes packages to `build/ohos/`. A HAP is installable via HDC. The App Pack is for AppGallery Connect.

## Signing {#signing}

Set `MAUI_OHOS_SIGNING_CONFIG` to an external JSON file containing one DevEco signing configuration object with `name`, `type` and `material`. Use absolute paths and keep the file outside version control. Physical devices need a matching signed HAP. Use `-d ID` to select a target.

## Graphics {#graphics}

The ArkTS host displays the Rust view in one window using an XComponent. MAUI tries Vulkan first and falls back to OpenGL ES.

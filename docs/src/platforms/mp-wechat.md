---
title: WeChat Mini Programs
description: Build a Mini Program from the shared Rust view and preview it in WeChat.
---

# WeChat Mini Programs

English · [简体中文](../../zh/platforms/mp-wechat.md)

Use **WeChat base library 3.7.1 or later**. Select 3.7.1 in WeChat DevTools to check the minimum version. MAUI checks the base library on the device when the page loads. If a plugin requires a newer library, set `MAUI_MIN_VERSION` to that version before building.

## Build the project {#build}

Run these commands in a [new MAUI app](../quick-start.md#create-a-project). MAUI installs `wasm32-wasip1` through `rustup` on the first build if needed.

Before building, set `MAUI_MP_WECHAT_APPID` to an AppID you have permission to develop for.

```sh
maui doctor mp-wechat
maui build mp-wechat --release
```

Import `build/mp-wechat/` into WeChat DevTools. Edit files under `platforms/mp-wechat/` because each build replaces the output directory.

To open a project with `maui run mp-wechat`, enable the service port under Settings → Security Settings in DevTools. Use `MAUI_MP_WECHAT` to specify the [CLI executable](https://developers.weixin.qq.com/miniprogram/dev/devtools/cli.html). Set `WECHAT_DEVTOOLS_CLI_TOKEN` if you configured a CLI token.

`maui build mp-wechat --release` uses Node.js to compress the module to `maui/app.wasm.br`. WXWebAssembly loads it directly. Debug builds use `maui/app.wasm`.

## Share a view {#shared-view}

Import `maui::prelude::*` and implement [`Render`](../concepts/views-elements.md#shared-view) in `src/ui.rs`. Each page owns a MAUI window. Layout, `cx.listener`, animation frames and `uniform_list` use the same window implementation as other platforms.

The host tries WebGL 2 and then WebGL 1. If WebGL is unavailable or the context is lost, Canvas 2D continues presenting the same scene. WXML hosts the canvas, text input and error messages.

Images, SVG, gradients, patterns, paths, borders and shadows work by default.
Use `img` for images and `svg().data(…)` for tinted icons. Register shared
assets in `Page::configure` with `Application::with_assets`. Use `cx.text_system().add_fonts(…)` to register embedded TTF or OTF fonts. WeChat loads them asynchronously. MAUI uses the fallback font until loading succeeds, then measures and redraws the text. Look up Rust plugin services with `cx.service()` in each page.

[Remote images](../app/platform-projects.md#remote-images) load through `wx.request`. Unloading a page cancels its pending downloads.

## Pages and subpackages {#pages}

Declare routes in `pages` or `subPackages` in `platforms/mp-wechat/app.json`. MAUI generates an entry for each page without host files. For custom pages provide both JS and WXML. Independent subpackages need their own pages and runtime.

```json
{
  "pages": ["pages/index/index"],
  "subPackages": [{ "root": "catalog", "pages": ["detail/index"] }]
}
```

In `Page::event` in `platforms/mp-wechat/wasm/lib.rs`, read `catalog/detail/index` from `host.route().as_str()` and query parameters from `Event::Loaded`. In a click listener, get the host with `let host = cx.global_mut::<Host>();` and call `host.navigate(Navigation::Push("/catalog/detail/index?name=MAUI"))` to open a detail page. Use `Navigation::Back` to return. Each page keeps its own state. Navigation results arrive as `Event::Reply`. Await [plugin calls](../native-plugins.md#mp-wechat) on the Rust service.

## Preview and upload {#ci}

Run `npm install --prefix platforms/mp-wechat`. Set `MAUI_MP_WECHAT_APPID` and point `MAUI_MP_WECHAT_PRIVATE_KEY` to an upload key outside the source and build directories. Configure the IP allowlist in WeChat.

```sh
maui preview mp-wechat
maui upload mp-wechat --version 0.1.0
```

[Official miniprogram-ci](https://www.npmjs.com/package/miniprogram-ci) runs without a GUI. Preview writes `build/preview.png`. Upload creates a development version. Submit it for review and publish separately.

## File picker {#file-picker}

The `examples/file-picker` adapter in `maui_platform_mp_wechat` selects a file from a chat. Create one adapter per page and dispose it in `onUnload`.

---
title: "浏览器"
description: "构建 WebAssembly 示例并配置多线程所需的响应头。"
---

# 浏览器

[English](../../src/platforms/web.md) · 简体中文

浏览器后端使用画布，优先选择 WebGPU，也可以使用 WebGL 2。默认使用稳定版 Rust 和单线程。多线程构建需要带有 `rust-src` 的 nightly Rust。

## 构建应用 {#build}

安装与应用 `Cargo.lock` 中 `wasm-bindgen` 版本一致的 `wasm-bindgen-cli`。本地预览需要 Python 3。部署时上传整个 `build/web/` 目录。

```sh
maui doctor web
maui build web --release
maui run web
```

切换到 nightly Rust 后，运行 `maui run web --threads`。CLI 会配置共享内存和本地预览的跨源隔离响应头。发布时运行 `maui build web --threads --release`，并部署完整的 `build/web/` 目录。

浏览器无法创建 Worker 时，已加载的应用会在主线程协作执行异步任务。共享内存模块本身仍需跨源隔离。无法设置响应头时，请构建默认的单线程版本。

## 运行示例集 {#run-the-gallery}

Web 示例集是独立的 [Trunk](https://trunk-rs.github.io/trunk/) 项目。在 MAUI 源码的 `crates/platforms/maui_platform_web/examples/hello_web` 目录运行 `trunk serve`。

首次运行时，rustup 会安装示例所需的 nightly 工具链。打开[本地页面](http://localhost:8080/)并选择 Hello world。

## 部署多线程构建 {#serve-a-multithreaded-build}

工作线程通过 `SharedArrayBuffer` 共享 Wasm 内存，需要安全上下文和跨源隔离。Trunk 在本机发送相应响应头。自行部署时使用 HTTPS 并配置下列响应头。

```text
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Embedder-Policy: require-corp
```

若线程未启动，先在浏览器控制台确认 `window.crossOriginIsolated` 为 `true`。

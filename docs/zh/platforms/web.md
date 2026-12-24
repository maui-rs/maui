---
title: "浏览器"
description: "构建 WebAssembly 示例并配置多线程所需的响应头。"
---

# 浏览器

[English](../../src/platforms/web.md) · 简体中文

浏览器后端使用画布，优先选择 WebGPU，也可以使用 WebGL 2。默认使用稳定版 Rust 和单线程。多线程构建需要带有 `rust-src` 的 nightly Rust。

## 构建应用 {#build}

用 `maui devices web` 查看已安装的浏览器。`maui run -d edge` 和 `maui run -d chrome` 会自动打开预览地址。`maui run web`、`-d web` 和 `-d web-server` 只启动预览服务，可以在任意浏览器打开终端显示的地址。

如果浏览器安装在自定义目录，可用 `MAUI_EDGE` 或 `MAUI_CHROME` 指定浏览器可执行文件的路径。

首次构建时，MAUI 会安装缺少的 Rust 编译目标，并为当前项目选择匹配的 `wasm-bindgen-cli`。找不到匹配版本时，MAUI 会通过 Cargo 按版本缓存该工具。也可以用 `MAUI_WASM_BINDGEN` 指定可执行文件。

```sh
maui doctor web
maui devices web
maui run -d edge
maui run -d chrome
maui build web --release
```

调试时，保存改动后在运行 `maui run` 的终端按 `r` 或 `R`，无需回车。构建成功后，浏览器在原标签页刷新，页面状态会重置。刷新脚本只由本地预览提供，不写入发布目录。

默认预览地址为 `http://127.0.0.1:8080`。如果端口已占用，MAUI 会选择空闲端口。用 `--web-port 9000` 固定端口，用 `--web-hostname` 指定监听的 IP 地址。

## 下载体积 {#download-size}

`maui build web --release` 会移除 Wasm 函数名表。需要查看带函数名的调用栈时，请使用调试构建。部署时可在服务器上为 `.wasm` 和 `.js` 启用 Brotli 或 gzip，在浏览器网络面板中比较实际传输量。

MAUI 默认优先使用 WebGPU，不可用时自动回退到 WebGL 2。如果目标浏览器都支持 WebGPU，可省去 WebGL 2 及其着色器转换代码。在应用的 `maui_platform` 依赖中设置 `default-features = false`，保留 `features = ["image", "wayland", "x11", "runtime_shaders"]` 以维持其他平台的配置。重新添加 `"webgl"` 即可恢复回退能力。关闭回退后，应用需要可用的 WebGPU 适配器才能启动。

## 部署到子目录 {#base-href}

部署到网站根目录时，上传 `build/web/` 中的全部文件即可。部署到子目录时，用相同的路径预览和构建。

```sh
maui run web --base-href /examples/material_ui/
maui build web --release --base-href /examples/material_ui/ --output-dir dist/examples/material_ui
```

`--base-href` 是以 `/` 开头和结尾的网站路径。它只影响构建产物，省略时保留 `platforms/web/index.html` 原有的基准路径。`--output-dir` 指定本地输出目录，默认是 `build/web`。请使用新目录或 MAUI 生成的目录。

## 多线程 {#threads}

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

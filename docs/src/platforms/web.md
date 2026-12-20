---
title: Web
description: Run MAUI examples in a browser and serve a threaded WebAssembly build.
---

# Web

English · [简体中文](../../zh/platforms/web.md)

MAUI apps run in the browser as WebAssembly. Use a browser with WebGPU or
WebGL 2 support. The default runs on stable Rust with one thread. Threaded builds require nightly Rust with `rust-src`.

## Build the app {#build}

Install the version of `wasm-bindgen-cli` that matches `wasm-bindgen` in your app’s `Cargo.lock`. Local preview uses Python 3. Deploy the complete `build/web/` directory.

```sh
maui doctor web
maui build web --release
maui run web
```

With nightly Rust active, run `maui run web --threads`. MAUI configures shared memory and the isolation headers for local preview. For deployment, run `maui build web --threads --release` and publish the entire `build/web/` directory.

If a worker fails to start after the module loads, tasks run cooperatively on the main thread. Shared-memory modules still require cross-origin isolation to load. Use the default single-threaded build on hosts that cannot set these headers.

## Run the gallery {#run-the-gallery}

The gallery is a separate [Trunk](https://trunk-rs.github.io/trunk/) project. Run `trunk serve` in `crates/platforms/maui_platform_web/examples/hello_web` in the MAUI checkout.

On the first run, rustup installs the nightly toolchain the examples require.

Open the [local gallery](http://localhost:8080/) and choose **Hello world**.
Trunk rebuilds the example and reloads the page when you edit its source.

## Serve a multithreaded build {#serve-a-multithreaded-build}

The gallery's workers share WebAssembly memory through `SharedArrayBuffer`.
Browsers require a secure context and cross-origin isolation for this. Trunk
sets the required response headers on localhost. When hosting the gallery
yourself, serve it over HTTPS and configure your server to send:

```text
Cross-Origin-Opener-Policy: same-origin
Cross-Origin-Embedder-Policy: require-corp
```

If workers fail to start, check `window.crossOriginIsolated` in the browser
console. It should be `true`. If not, inspect the page's response headers
before debugging your Rust code.

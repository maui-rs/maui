---
title: Rust Libraries and Platform Plugins
description: Create a Rust library or platform plugin, use it in an app and publish it on crates.io.
---

# Rust Libraries and Platform Plugins

English · [简体中文](../zh/extensions.md)

Use a [Rust library](#libraries) for shared logic, components or C bindings. Use a platform plugin to register a system service on each target. The example below reads the operating system name.

## Create a plugin {#create-plugin}

Run these commands next to the `hello_maui` directory from the [Quick Start](./quick-start.md).

```sh
maui create -t plugin device_info
cd device_info
maui plugins
cargo test
cd example
maui run
cd ..
```

The app in `example/` uses the local plugin and targets the same platforms. It has its own `Cargo.lock` and stays out of the published plugin. Pass `--no-example` to skip it.

The template generates Rust implementations for all targets. Use `--platforms=ios,android,ohos` to select a subset. iOS and iPadOS share `ios`. Apple TV and Apple Watch use `tvos` and `watchos`. HarmonyOS phones, tablets, PCs and smartwatches share `ohos`. WeChat Mini Programs also get a TypeScript adapter. See [native plugins](./native-plugins.md) for platform APIs.

## Use the plugin {#services}

```sh
cd ../hello_maui
maui add --path ../device_info
maui plugins --platform ios --min-version 15.0
```

In the app's `src/ui.rs`, paste this inside the click handler just before `counter.increment();`.

```rust
if let Some(info) = cx.service::<dyn device_info::DeviceInfo>() {
    println!("{}", info.operating_system());
}
```

Run `maui run` on desktop and click the counter. The terminal prints the OS name. If no implementation is registered for this target, `cx.service()` returns `None`.

## Plugin manifest and registration {#declaration}

Platform plugins depend directly on `maui_plugin` and target all platforms by default. To support a subset, add a list such as `platforms = ["android", "ios"]` under `[package.metadata.maui]`.

Keep an empty `[package.metadata.maui.plugin]` table to register the service. A platform table such as `[package.metadata.maui.plugin.android]` already declares its parent, so you can omit the empty table.

```toml
[package.metadata.maui]
org = "rs.maui"

[package.metadata.maui.plugin]
```

`maui_plugin` shares MAUI’s version number. `maui new -t plugin` sets the
current SDK version as the minimum dependency. You only need a `maui`
dependency if you use framework APIs. An app created with `maui new` uses
`maui::plugin` and needs no direct SDK dependency.

Define the public API in `src/lib.rs` and the implementations in `platforms/<platform>/mod.rs`. Export `pub fn register(services: &mut maui_plugin::Services) -> Result<(), &'static str>` from the library and register at least one typed service.

The app template calls `maui_services()` before creating views. Each WeChat page has its own service registry.

### Re-export plugins from a Rust library {#export-plugins}

To register `path_provider` when an app adds your library, write `pub use path_provider;` in the library’s `src/lib.rs`. List the dependency in the library’s existing `[package.metadata.maui]` table.

```toml
[package.metadata.maui]
export-plugins = ["path_provider"]
```

Use the Rust alias in both places if you rename the dependency. A direct dependency on the same plugin takes precedence and the app registers it once. MAUI follows explicit exports and respects Cargo targets and features.

### Lifecycle and tests {#plugin-lifecycle}

During registration, use `services.on_lifecycle` to observe app transitions and `services.events()` to create an event source that closes on unload. `emit` counts missed deliveries. `emit_latest` replaces the oldest item when a subscriber queue is full. Failed registration rolls back the plugin’s services and listeners. `RegistrationError` identifies the plugin and cause.

Bind a native release method with `adapter.release_on_drop` and schedule the supplied future on the UI executor. Keep the guard for the lifetime of the resource. After a successful explicit release, call `disarm()` to prevent duplicate cleanup. On Android and HarmonyOS, a guard from a previous host cannot send cleanup requests to its replacement.

Enable `test-support` on the `maui_plugin` development dependency to simulate platform requests with `host::testing::MockHost`. Enable `plugin-host` on `maui` to inspect per-plugin request counts, durations, active subscriptions, queued events and dropped events with `cx.plugin_diagnostics()`.

## Declare plugin requirements {#permissions}

For a plugin that uses the camera, add the following fields to the matching platform tables in the plugin's `Cargo.toml`. For a federated plugin, declare each requirement in its implementation package.

```toml
[package.metadata.maui.plugin.android]
permissions = ["android.permission.CAMERA"]

[package.metadata.maui.plugin.ios]
permissions = ["NSCameraUsageDescription"]

[package.metadata.maui.plugin.ohos]
permissions = ["ohos.permission.CAMERA"]
```

The app supplies [native declarations and usage descriptions](./app/platform-projects.md#permissions). Run `maui platform check android` in the app, adding `--features=feature_name` as needed. Builds also check requirements for the selected implementations.

On Apple platforms, `entitlements` lists keys to enable in `Entitlements.plist`. On Windows, use MSIX capability names for `permissions`. For WeChat use `permission` scopes or `requiredPrivateInfos` entries from `app.json`. The check reads project declarations. Your app and the platform still handle runtime authorization and signing.

## Separate platform dependencies {#platform-dependencies}

To keep a shared API while compiling only the matching implementation, run these commands from the app directory.

```sh
maui new -t plugin ../phone_info --federated --native --platforms=android,ios,ohos,mp-wechat
maui add --path ../phone_info
```

Add only `phone_info` to the app. Edit the interface in `api/` and the implementations in `platforms/`. On Windows, the app can still refer to `phone_info::DeviceInfo` and the lookup returns `None`.

Use `maui add --path ../phone_info --platforms=android,ios,ohos` only if all references to the crate are also platform-specific. Cargo excludes the entire dependency, including the API, on other targets.

### Replace a platform implementation {#override}

Each `platforms/<platform>/` directory is a Cargo package. The public package selects a `default-package` for each platform. A third-party implementation declares `implements = "phone_info"` and its supported platforms. Each implementation, including WeChat, must depend directly on `maui_plugin` and the same `phone_info_api` crate and export `register`.

Adding one implementation directly to the app replaces the default on its supported platforms. If several match, select the dependency by its local name in the app's `Cargo.toml`. Here the app names the replacement `custom_info`.

```toml
[package.metadata.maui.overrides.android]
phone_info = "custom_info"
```

Selection controls registration and host export. To skip compilation of the default Android crate, add the public package with `--no-default-features --features default-ios,default-ohos,default-mp-wechat`.

### Publish a plugin {#publish}

New plugins start at `0.1.0`. From the plugin root, update the package versions and check the publication order.

```sh
maui version 0.1.1
maui publish --plan
```

Add descriptions and licenses. When ready, set `publish = true` in the root `Cargo.toml` under `[package]` for a single crate or `[workspace.package]` for a federated plugin. Run `maui publish --dry-run` to check packaging. Only `maui publish --execute` uploads packages. Apps install the public package with `maui add phone_info`.

`maui publish` checks the native sources and resources in Cargo’s package list. If files are missing, check `include`, `exclude` and ignore rules.

## Check platform support {#support}

```sh
maui plugins
maui plugins --platform ohos --json
maui plugins --platform ohos --wearable --json
```

| Result        | Meaning                                                         |
| ------------- | --------------------------------------------------------------- |
| `supported`   | The plugin declares support for this target and version         |
| `unsupported` | No declared implementation, so registration is skipped          |
| `disabled`    | The Cargo feature for this optional plugin is off               |
| `overridden`  | Another implementation was selected for this target             |
| `excluded`    | Cargo excludes the dependency on this target                    |
| `requires …`  | The deployment target is too low and the build reports an error |

The JSON field `implementations` lists the selected package for each platform. Use `--features` to enable optional plugins. The report covers local project dependencies. Check service results and device permissions at runtime.

## Rust libraries {#libraries}

Run `maui new -t package my_controls` to create a Rust library with a runnable app in `example/`. In a sibling app, run `maui add --path ../my_controls` and import the library directly. The `--org` option applies to the example app.

The template adds these entries to `Cargo.toml`.

```toml
[package]
keywords = ["maui"]

[package.metadata.maui]
```

The [plugin directory](https://maui.rs/plugins) scans crates.io daily.

- **Rust libraries** qualify through a direct dependency on `maui` or the exact keyword `maui`. The keyword works on its own for libraries such as state containers and C bindings. The metadata table can stay empty.
- **Platform plugins** need a [plugin declaration](#declaration) and a direct dependency on `maui_plugin`.

Only required runtime dependencies count. The keyword filter includes Cargo [categories](https://crates.io/category_slugs). For example, a component library can set `categories = ["gui"]` under `[package]`.

The directory shows libraries and plugins on all platforms by default. To limit support, run `maui new -t package my_controls --platforms=android,ios` or set the following field in an existing `Cargo.toml`.

```toml
[package.metadata.maui]
platforms = ["android", "ios"]
```

Libraries need neither a `plugin` table nor a `maui_plugin` dependency. The `platforms` field leaves Cargo dependency resolution unchanged. To include a library only on selected targets, run `maui add my_controls --platforms=android,ios` in the app.

Before publishing a generated library, add a description and license, set `publish = true` and run `cargo publish`.

## Other languages {#validate}

To build UI and receive events from Python or C, see [External Languages and FFI](./ffi.md).

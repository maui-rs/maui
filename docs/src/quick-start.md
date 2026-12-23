---
title: "Quick Start"
description: "Build your first MAUI counter, change its behavior and try a second platform."
---

# Quick Start

English · [简体中文](../zh/quick-start.md)

## 1. Run the counter {#create-a-project}

Install [Rust 1.95+](https://rustup.rs/) and the build tools for [macOS](./platforms/macos.md#system-dependencies), [Windows](./platforms/windows.md#system-dependencies), [Linux](./platforms/linux.md#system-dependencies), or [FreeBSD](./platforms/freebsd.md#system-dependencies). Run these commands in your projects directory. You only need to install the CLI once.

```sh
cargo install maui_cli
maui create hello_maui
cd hello_maui
maui run
```

Click the blue button. Each click adds one to the count.

![The MAUI counter showing zero](../public/images/quick-start.png)

### Choose a project template {#templates}

`maui new` and `maui create` are equivalent. Apps run from the project root. Libraries and plugins come with an app in `example/`.

| Command                           | Project                                            | Working directory        |
| --------------------------------- | -------------------------------------------------- | ------------------------ |
| `maui new hello_maui`             | Counter app                                        | `cd hello_maui`          |
| `maui new -e hello_maui`          | Blank app                                          | `cd hello_maui`          |
| `maui new -t package my_controls` | [Reusable Rust library](./extensions.md#libraries) | `cd my_controls/example` |
| `maui new -t plugin device_info`  | [Platform service plugin](./extensions.md)         | `cd device_info/example` |

Run `maui run` from the indicated directory. The `-e` flag is short for `--empty` and only changes the initial view. Use `--no-example` to skip the app for a package or plugin.

### Set the project name and choose a sample {#create-options}

```sh
maui new --list-samples
maui new notes --org com.example --name pocket_notes --description "Quick notes" --platforms android,ios -s uniform_list
```

`--name` (`--project-name`) sets the Rust crate name. `--description` sets the package description. `--org` sets the [native app ID prefix](./app/platform-projects.md#identity).

Projects target all platforms by default. Apps, libraries and example apps omit `platforms`. Platform plugins list each target they implement. Use `--platforms` (or `--platform`) to select a comma-separated list of targets for the project and its example.

Choose `counter`, `hello_world` or `uniform_list` with `-s` (`--sample`). The CLI bundles these samples for offline use. Use either `--empty` or `--sample`.

## 2. Change the counter {#write-main}

Close the window and open `src/ui.rs`. Change `self.count += 1` to `self.count += 2` in `Counter::increment`, then run `maui run` again. Each click now adds two.

The click handler calls `cx.notify()` after updating the count. MAUI runs [`Render`](./concepts/views-elements.md#shared-view) again to display the new value. The same view runs on every target.

### Window and icon {#app-settings}

Edit the existing window table in `Cargo.toml`. Desktop sizes use logical pixels.

```toml
[package.metadata.maui.window]
title = "Hello MAUI"
width = 960
height = 640
min-width = 480
min-height = 320
resizable = true
```

Replace `assets/icon.png` with a square PNG, preferably 1024 × 1024. You can [override settings for one platform](./app/platform-projects.md#overrides). Set the WeChat profile image in its management console.

## 3. Build the app {#build}

Use `maui build --release` for an optimized desktop build. To try another platform, install its SDK and run one of these commands from `hello_maui`.

| Target                                                      | Command                    |
| ----------------------------------------------------------- | -------------------------- |
| [Android](./platforms/android.md)                           | `maui run android`         |
| [iOS / iPadOS](./platforms/ios.md)                          | `maui run ios`             |
| [tvOS](./platforms/tvos.md)                                 | `maui run tvos`            |
| [watchOS](./platforms/watchos.md)                           | `maui run watchos`         |
| [HarmonyOS](./platforms/harmonyos.md)                       | `maui run ohos`            |
| [HarmonyOS smartwatches](./platforms/harmonyos.md#wearable) | `maui run ohos --wearable` |
| [Browser](./platforms/web.md)                               | `maui run web`             |
| [WeChat Mini Program](./platforms/mp-wechat.md)             | `maui build mp-wechat`     |

Check your setup with `maui doctor android`, substituting the target you want. `run` and `build` use rustup to install missing Rust targets.

## 4. Choose your next step {#make-it-interactive}

- [Create a reusable view](./concepts/views-elements.md) and handle input.
- [Add a plugin](./extensions.md) to read device information.
- [Customize startup and permissions](./app/platform-projects.md) in your project files.

---
title: Basic Configuration
description: Find the files that control each platform's window, icon, permissions and app lifecycle.
---

# Basic Configuration

English · [简体中文](../../zh/app/platform-projects.md)

`maui new` and `maui create` generate editable manifests and entry points for your chosen platforms. Edit the shared view in `src/ui.rs` and app initialization in `launch` in `src/lib.rs`. Desktop, iOS, tvOS, watchOS and Web call it from `src/main.rs`. Android and HarmonyOS use native hosts. WeChat has its own page entry point.

Commit `Cargo.lock`, `.cargo/config.toml` and the project files under `platforms/`. The app’s root `.gitignore` excludes `target/`, `build/` and signing files. Platform directories include their own `.gitignore` when needed for local dependencies and build caches.

## Add a platform or restore missing files {#init}

Preview the changes from the app root, then apply them. `maui platform init` fills in missing files and adds new targets to an existing `platforms` list in `Cargo.toml`. If the field is absent, it stays absent and all targets remain available. Restored files contain template defaults. Use version control to recover previous edits.

```sh
maui platform init ios,android --dry-run
maui platform init ios,android
maui platform check android
```

## Set the name and application ID {#identity}

Use `--org` to set a reverse-domain prefix. The default is `rs.maui`. Supply at least two dot-separated segments. Each must start with an ASCII letter and contain only ASCII letters and digits.

```sh
maui new pocket_notes --org com.example
```

Android and HarmonyOS use `com.example.pocket_notes`. Apple platforms and Windows MSIX use `com.example.pocket-notes`. `maui platform init` reads `org` from `Cargo.toml` when adding missing files. To change the packaged ID of an existing app, set `identifier`.

Add optional `name` and `identifier` fields to the existing `[package.metadata.maui]` table. Keep any other fields already present. Target settings take priority over shared settings. Omit a field to keep the value in the native file.

```toml
[package.metadata.maui]
name = "My App"
identifier = "com.example.myapp"

[package.metadata.maui.target.ios]
identifier = "com.example.myapp.ios"
```

`name` sets the display name and the default desktop window title. An explicit `window.title` takes priority. `identifier` applies to Apple, Android, HarmonyOS and Windows MSIX packages. Check signing settings when changing it. Set your WeChat AppID in `project.config.json`.

## Override window settings and icons {#overrides}

Start with the [shared settings](../quick-start.md#app-settings). For a
960 × 640 window, these additions to the app's `Cargo.toml` give macOS an
initial size of 1100 × 640. Other desktop targets keep the original size.

```toml
[package.metadata.maui.target.macos.window]
width = 1100

[package.metadata.maui.target.android]
icon = "assets/android.png"
```

- Window settings apply to the template's first desktop window. Pass
  `WindowOptions` to `cx.open_window` for each additional window. Mobile and
  browser apps use the space their hosts provide.
- Icon paths are relative to the app root. Supply a square PNG up to
  4096 pixels wide. Android generates density-specific bitmaps. Adaptive
  icons need separate foreground and background resources in the Android project.
- On macOS, use `maui build macos` to inspect the app bundle icon. Linux and
  FreeBSD install launcher icons with the package. Web builds include
  `favicon.png`. Set the Mini Program profile image in WeChat's management console.

## Startup and assets {#startup}

New apps use `configure` in `src/lib.rs` to register incoming URL handlers or set an image decoder before opening a window. List individual files in `Cargo.toml` to include them in the app.

```toml
[package.metadata.maui]
assets = ["assets/logo.png", "assets/icon.svg"]
```

Paths are relative to the project root. Load bundled files with `maui::img("assets/logo.png")`. Register embedded fonts with the text system using `add_fonts`.

### Image formats and SVG text {#image-formats}

The default `maui` decoder reads PNG, JPEG, GIF and WebP. macOS also includes TIFF and Windows includes BMP for clipboard images. SVG paths and icons work by default. Enable `svg-text` to render SVG `<text>` elements or call `SvgRenderer::measure_text_width`. Ordinary UI text needs no extra feature.

Add just the features your app needs to the existing `maui` dependency. For example, use `features = ["plugins", "image-tiff", "svg-text"]` for TIFF files and SVG text across platforms. To try the same configuration for one build, run `maui build --release -F maui/image-tiff,maui/svg-text`.

Additional readers are available as `image-bmp`, `image-dds`, `image-exr`, `image-ff` (Farbfeld), `image-hdr`, `image-ico`, `image-pnm`, `image-qoi`, `image-tga` and `image-tiff`. Use `image-all` to include all of them.

### Release builds {#release-size}

New apps and plugin examples enable ThinLTO and strip symbols from release binaries. Debug builds keep their symbols. To use the same settings in an existing app, merge the following entries into the workspace root `Cargo.toml`.

```toml
[profile.release]
lto = "thin"
codegen-units = 1
strip = "symbols"
```

If your crash reporting service needs symbols, set `strip = "none"` and `debug = "limited"` before building and archive the matching debug information. Compare release builds for the same target and architecture.

## Window capabilities {#capabilities}

```rust
use maui::WindowCapabilities as Caps;

if window.supports(Caps::BACK_INTERCEPTION) {
    window.set_back_enabled(can_go_back);
}
let visible = window.fully_visible_bounds();
let preferences = window.system_preferences();
```

Check the current window in `render`. Handle back events with `on_back_gesture` and disable interception at the root of the navigation stack. `fully_visible_bounds()` accounts for system UI and the keyboard.

`supports` checks every requested flag. Use `capability_status` to decide when to offer an action.

| Status        | Meaning                                                     |
| ------------- | ----------------------------------------------------------- |
| `Pending`     | The host has yet to report support.                         |
| `Unsupported` | The host lacks at least one requested feature.              |
| `Inactive`    | The current window or app state prevents use.               |
| `Available`   | You can try the operation. Permission checks happen on use. |

For example, check `Caps::REDUCE_MOTION` before interpreting `preferences.reduce_motion`. A clipboard request can still return `ClipboardError::Denied`.

## Text editing and focus {#text-input}

Use `ui::input` for a simple field or `ui::TextField` for multiline editing, submission and explicit focus. Give each field a stable ID and save edits back to the view.

In this message field, `Enter` calls the view's `send` method and `Shift+Enter` inserts a line break.

```rust
let edit = cx.entity().downgrade();
let submit = edit.clone();

maui::ui::TextField::new("message", self.message.clone(), move |value, cx| {
    let _ = edit.update(cx, |view, cx| {
        view.message = value;
        cx.notify();
    });
})
.configuration(maui::TextInputConfiguration {
    multiline: true,
    input_action: maui::TextInputAction::Send,
    ..Default::default()
})
.on_submit(move |_, window, cx| {
    let _ = submit.update(cx, |view, cx| view.send(window, cx));
})
```

- In a multiline field, `Enter` inserts a line break by default. `Send`, `Done`, `Search` and `Go` trigger `on_submit`. Confirming an IME candidate never submits the form in the same keystroke.
- `Tab` and `Shift+Tab` move between controls, skipping read-only and disabled fields. Set `Next` or `Previous` for the same behavior on a software keyboard.
- For programmatic focus, store `cx.focus_handle().tab_stop(true)` in the view, attach it with `.track_focus(&handle)` and call `handle.focus(window, cx)`. To override the default key behavior, call `window.prevent_default()` inside a key listener.

`TEXT_ENTRY` covers basic editing. `TEXT_INPUT` also supports marked text. Set `TextInputConfiguration::purpose` for email, numeric or password fields. Password fields are always single-line.

MAUI fits the root layout above the keyboard and scrolls the focused field into view. Use `window.set_keyboard_avoidance(false)` if your layout handles the overlap itself. `viewport_size()` still reports the full window.

## Opening an existing instance {#activation}

On Windows, Linux and FreeBSD, replace `.run(my_app::launch)` with `.run_single_instance("com.example.myapp", my_app::launch).expect("launch app")` to share one instance per user. Use a stable, unique ID. Register `on_open_urls` and `on_reopen` on the application before starting it. Later launches forward incoming URLs first, then call `on_reopen` so you can focus a window. Register URL schemes with the operating system separately.

## Files by platform {#files}

Paths are relative to the app's `platforms/<platform>/` folder. Declare the
capability or usage description in the manifest. Request runtime permissions
in code when the platform requires it.

| Platform                    | Configuration and resources                                 | Startup and events                                 |
| --------------------------- | ----------------------------------------------------------- | -------------------------------------------------- |
| macOS                       | `Info.plist`, `Entitlements.plist`                          | Rust `launch`, as in the [example](#macos-example) |
| Windows                     | `AppxManifest.xml` for MSIX                                 | Rust `launch` and window callbacks                 |
| Linux                       | `app.desktop`                                               | Rust `launch` and window callbacks                 |
| FreeBSD                     | `app.desktop`                                               | Rust `launch` and window callbacks                 |
| iOS / iPadOS, tvOS, watchOS | `Info.plist`, optional `Entitlements.plist` for device IPAs | Subscribe to `cx.on_app_lifecycle` in `launch`     |
| Android                     | `app/src/main/AndroidManifest.xml`                          | `app/src/main/kotlin/…/MainActivity.kt`            |
| HarmonyOS                   | `AppScope/app.json5` and `entry/src/main/module.json5`      | `entry/src/main/ets/entryability/EntryAbility.ets` |
| Web                         | `index.html`                                                | Page scripts and Rust `launch`                     |
| WeChat Mini Programs        | `app.json` and `project.config.json`                        | `app.js` and `Page::event` in `wasm/lib.rs`        |

Keep signing keys outside your project. Web and MSIX packages include only supported static resources. Use a [native plugin](../native-plugins.md#apple) to add a Swift service.

## Remote images {#remote-images}

Use `img("https://example.com/photo.png")` to load a remote image. Downloads have a 32 MiB size limit and a 60-second timeout. To reuse your app’s network settings, supply a client with `Application::with_http_client`.

New projects declare `android.permission.INTERNET` on Android and `ohos.permission.INTERNET` on HarmonyOS. Browsers enforce CORS for cross-origin images. In WeChat, add the image host to the list of allowed `request` domains.

## Declare permissions {#permissions}

For direct camera access on Android, add `<uses-permission android:name="android.permission.CAMERA" />` under `<manifest>`. On iOS put the following usage description in the top-level `<dict>` in `Info.plist`.

```xml
<key>NSCameraUsageDescription</key>
<string>Scan product barcodes</string>
```

On HarmonyOS, edit `module.requestPermissions` in `module.json5`. Use `maui platform check ios` to check [active plugin requirements](../extensions.md#permissions) before building. Builds also run these checks. When runtime authorization is required, your app or plugin requests access when the user needs the feature and handles a denial.

## Customize a window on macOS only {#macos-example}

In `launch` in `src/lib.rs`, replace the block from `cx.open_window` through
`.detach_and_log_err(cx);` with the following code. Keep service registration
and `cx.activate(true)`.

```rust
let options = maui_window_options(cx);
#[cfg(target_os = "macos")]
let options = {
    let mut options = options;
    options.is_movable = false;
    cx.on_app_quit(|_| async { eprintln!("Closing the app") }).detach();
    options
};

cx.open_window(options, |_, cx| {
    cx.new(|_| RootView::default())
})
.detach_and_log_err(cx);
```

Run `maui run macos`. The window stays in place when you drag it, and the
terminal prints a message when you quit. Other platforms keep their original
window settings.

Apps need no per-platform `mod.rs` files. As your macOS code grows, you can
move it to `src/macos.rs` and put `#[cfg(target_os = "macos")]` on both
`mod macos;` and its call sites in `src/lib.rs`. To share a system capability
across apps, consider a [platform plugin](../extensions.md).

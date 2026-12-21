## 0.9.4

- New projects share a startup hook and can embed assets on all targets.
- Rust and C can now query window capabilities and their current availability.
- Added window titles, close confirmation, fullscreen and cursor support on HarmonyOS PCs.
- Added layout support for round HarmonyOS watch displays.
- Added single-instance launch and URL forwarding on Windows, Linux and FreeBSD.
- The UI protocol now supports rows, scrolling, images, text fields and virtual lists.
- The UI protocol now reports focus, key and pinch events.
- Isolated concurrent clipboard tests on macOS.
- Added pinch gestures across touch platforms and directional focus navigation on tvOS.
- Extended accessibility support to mobile, TV, watch, web and WeChat Mini Program hosts.
- Added system preferences for text size, layout direction, contrast and reduced motion.
- Text fields now support keyboard types, password masking, drag selection, touch editing, undo and redo.
- Added multiline editing, form submission and keyboard focus navigation.
- Scroll containers and virtual lists keep the focused field in view when the keyboard opens.
- Added native text input on Android, HarmonyOS, tvOS and watchOS.
- Android now supports predictive back, safe areas, keyboard avoidance, incoming URLs and on-demand rendering.
- HarmonyOS now supports system back navigation, safe areas, keyboard avoidance, incoming URLs and on-demand rendering.
- WeChat Mini Programs now load custom fonts and track app and page visibility separately.
- Fixed multi-touch handling, cursor updates and edits reaching the wrong field in WeChat Mini Programs.

## 0.9.3

- Fixed copy and paste on the web.
- Fixed clipboard write failures on Windows.
- Added text clipboard support on Android, HarmonyOS and WeChat Mini Programs.
- Added support for tvOS, watchOS, HarmonyOS PCs and smartwatches.
- Renamed `ClipboardReadError` to `ClipboardError`.
- Fixed file picker errors being reported as cancellations on Linux and FreeBSD.
- Remote images now load by default. Removed `maui_http_client`.
- Fixed stale hover styles after layout changes and prevented hidden views from handling actions.
- Fixed warnings about module versions and digital crown events when building new HarmonyOS projects.
- Unified task scheduling and execution in `maui_scheduler` and removed `wasm_thread`.
- Added `--threads` to `maui build web` and `maui run web`.
- `maui run` now automatically selects a compatible Apple simulator when none is running.
- Fixed linking against FreeBSD libraries installed under `LOCALBASE`.
- Updated macOS window restoration tests to account for Dock size changes.
- Fixed default font fallback on Linux and FreeBSD.

## 0.9.2

- Switched the X11 backend on Linux to `xim` 0.6.0.
- Unified font matching across Core Text and cosmic-text.
- Replaced `zed-font-kit` with Core Text on macOS and iOS.
- Fixed window creation on Windows systems without Direct Manipulation.

## 0.9.1

- Restructured the GPUI codebase and renamed the project MAUI.
- Added platform plugins, language bindings, and the `maui` CLI for managing projects.
- Added support for Android, HarmonyOS, and WeChat Mini Programs.

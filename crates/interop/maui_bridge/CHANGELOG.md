## 0.9.15

- Observe app and window state and release native resources when plugins unload.
- Resume interrupted event reads and cancel pending calls when a plugin unloads.
- Keep Android and HarmonyOS error codes and clean up callbacks on cancellation.
- Send events and transfer binary data on Android, HarmonyOS and WeChat Mini Programs.
- Keep native views in sync with layout, clipping and focus, and hide them on unmount.
- Re-export plugins with `export-plugins`. MAUI lists and registers each plugin once.
- Refresh plugin registration when a local library changes its exports.
- Include asynchronous calls in the native Android and HarmonyOS plugin templates.
- Package Android plugin manifests and resources, plus HarmonyOS dependencies and resources.
- Merge named HarmonyOS elements when plugins share a resource filename.
- Build shared Swift packages for Apple targets with the SwiftPM helper.
- Validate plugin entry points and SDK settings with `maui platform check`.
- Detect missing native sources and resources before publishing with `maui publish`.
- Report the plugin name and cause on registration failure.
- Mock host calls and inspect timings, subscriptions, queued events and dropped events.

## 0.9.14

- Expose link destinations to assistive technology and browsers.
- Android plugins use `<org>.<package>`.
- Android plugins can receive results from system activities such as the file picker.
- Call asynchronous Kotlin, Swift and HarmonyOS ArkTS services from Rust.
- HarmonyOS plugins can embed ArkUI views and bundle nested ArkTS modules.
- Android plugins can include additional Kotlin and Java source files.
- Fixed `cargo fmt` in new projects without a WeChat Mini Program target.

## 0.9.13

- Fixed `PageView` skipping its transition after sitting idle.

## 0.9.12

- Screen readers activate the intended control even when a list item is partially clipped.
- Expose read-only fields, slider orientation and table sorting to assistive technology.
- Sliders support vertical tracks and leave perpendicular touch gestures to scroll views.
- Steppers can use `ValueRange::step_by` to reach either endpoint.
- Read the system Reduce Transparency setting on macOS, iOS and supported browsers.

## 0.9.11

- Rendering text in SVGs now requires `svg-text`.
- Web releases omit the Wasm function name table.
- WebGPU-only apps can disable `webgl` to reduce bundle size.
- Limited the default cross-platform image formats to PNG, JPEG, GIF and WebP.
- Enable extra image formats individually or all at once with `image-all`.
- Web initialization preserves the application's panic hook.
- Web previews now serve files concurrently so large downloads no longer block reload checks.
- `CursorStyle` and `ImageFormat` now provide `iter()` directly.
- Accessibility snapshots use Unix milliseconds for `frame.rendered_at`.
- `TestScheduler` now requires `test-support`.
- Example and test logs now omit timestamps by default.
- Fixed standalone Web builds of `maui_scheduler`.
- Fixed a leak of queued tasks when dropping a `DedicatedExecutor`.
- Fixed a hang in `Entity::condition` during event bursts.

## 0.9.10

- Dialogs and queued notices inherit local settings from the control that opens them.
- Routes can veto dismissal. Nested navigators can save and restore their history.
- Page views support vertical swipes, reverse order, disabled pages and continuous progress.
- Animated page changes now work over any distance. Explicit jumps remain instant.
- Text fields report selection changes and wrapped line counts. Edit filters receive the full value.
- Fixed pasting combining marks at the character limit.
- Select and copy text across nested paragraphs with a mouse, keyboard or long press.
- Grids mirror columns in right-to-left layouts and support arrow keys.
- Dragging near an edge keeps scrolling. Scrollbars support horizontal and variable-height lists.
- Sliders report drag start and release and can announce formatted values.
- Changing the text scale in a test now updates open windows.

## 0.9.9

- Added `PageView` with swipe navigation, custom page widths and momentum snapping.
- Headers and nested lists can share a gesture without scrolling twice.
- Idle scrollbars fade by default. Adjust visibility and fade duration.
- Tables scroll in both directions and build only visible cells.
- Screen readers can announce the sort order of table columns.
- Go back several pages or swipe to preview the previous page.
- Overlays animate in and out. Closing an overlay returns its result immediately.
- Hit targets and accessibility bounds move with the overlay.
- Expand and collapse content smoothly. Block input and focus during exit animations.
- Springs can carry over drag velocity. Sliders can animate value changes.
- Repeating animations can stop requesting frames when offscreen.
- Set text selections, format edits and limit input by visible character count.
- Added autofill hints on Web, iOS, Android and HarmonyOS.
- Style controls by state and handle long presses on individual controls.
- Set menu width and direction. Submenus switch sides near window edges.
- Added path clipping and fixed images and backgrounds spilling past rounded corners.
- Fixed dialogs missing the first drag while a list was scrolling.
- Fixed draggable areas shifting inside padded containers.
- Fixed drawer height in safe areas and menu placement in right-to-left layouts.
- During `maui run`, press `r` or `R` to rebuild and restart. Both reset in-memory state.
- Reloading no longer needs `dx`. Removed `hot-reload` and the `subsecond` export.
- Use `-d` with `maui run` or `maui logs` to select a platform or device.
- `maui devices web` lists browsers. Open previews with `-d edge` or `-d chrome`.
- `maui build --watch` rebuilds when source files or assets change.
- Select a project with `--manifest-path` for `run` and `build`.
- Added `check`, `test`, `fmt`, `clippy` and `clean` commands.
- Preview cleanup with `maui clean --dry-run`.
- Preview or deploy Web apps under a subpath and choose the output directory.
- Web builds cache the matching version of `wasm-bindgen-cli`.

## 0.9.8

- All project types now use `package.metadata.maui.platforms` to declare supported platforms.
- New apps, libraries and example apps omit `platforms` by default and support all platforms.

## 0.9.7

- The `package` template now includes the `maui` keyword by default.

## 0.9.6

- Added shared interaction handling for buttons, toggles, choice groups and sliders.
- Added draggable scrollbars for scroll views and virtual lists.
- Autocomplete can filter large lists in the background and limit the number of results.
- Dialogs can return a value and restore focus when closed.
- Dropdowns follow their anchor and open above or below it to fit the available space.
- Windows can queue notifications and show them one at a time.
- Added `scope` for sharing values within a view subtree.
- Added spring animations for layout values and morphing between vector shapes.
- Touch controls can claim a drag in one direction without blocking scrolling in others.
- Added `letter_spacing` for text and input fields.
- Text fields support custom caret and selection colors and localized editing menus.
- Changing a selection reuses the text layout and redraws only visible highlights.
- Selecting IME candidates no longer triggers menu or dialog shortcuts.
- Screen readers now receive validation errors, mixed checkbox states and expanded states.
- Fixed screen reader order on the web after elements move.
- Added safe area padding that accounts for keyboard and round-screen insets.
- Android 15 and later can switch between light and dark system bar icons.
- Fixed duplicate IDs for single-line and multiline text fields on HarmonyOS.
- `maui new` now supports more project templates.
- Use `maui new --org` to set the package name prefix.

## 0.9.5

- Fixed inconsistent updates when a view appears in multiple places.
- Reduced allocations and mouse move listeners for interactive elements.
- Limited the size of glyph and text layout caches.
- Loading new fonts now refreshes glyph bounds and font metrics.
- Fixed dropped scroll events during fast scrolling.
- Fixed scroll range jumps when inserting fixed-height rows.
- Fixed scroll ranges for containers with percentage padding.
- Fixed linear gradient angles in non-square areas.
- If gradient stops coincide or are reversed, the color changes at the first stop.
- The accessibility root now spans the entire window.
- Accessibility bounds now align with device pixels on scaled displays.
- Added `Styled::styled` for reusable styles.
- Added `degrees`, `gradians` and `turns` for constructing angles.
- Removed `percentage` and `Percentage`. Rotations now take `Radians`.
- Image frames now use `ImageFrame` with explicit RGBA or BGRA input.
- Fixed text input reaching a field after it lost focus.
- Added `BackgroundExecutor::spawn_blocking` for blocking tasks.
- Foreground tasks now support idle scheduling. Removed the unused priority argument.
- Dedicated tasks now use `dedicated()` with optional `ThreadPriority`.
- Fixed timing for nested action handlers.
- `observe_new` now fires for entities created with a reserved ID.
- OS-specific window and app APIs are now limited to their target platforms.
- `PlatformWindow::draw` now returns `DrawOutcome`.
- Transient presentation failures now retry without rebuilding the scene.
- Fixed missing text and images after GPU recovery.
- Moved `prevent_app_nap` from `BackgroundExecutor` to `App`.
- Removed `Scene::replay`. Windows now manage paint replay internally.
- Sprite atlas handles changed from `Arc` to `Rc`.
- macOS now acquires Metal drawables off the main thread.
- macOS menu shortcuts now follow focus.
- Fixed hover tracking in inactive macOS windows.
- Added native dragging and resizing for custom window frames on Windows.
- Windows apps can now read the system text scale and power mode.
- Windows apps can now add files to Recent Documents.
- Fixed multi-monitor window restoration on Windows.
- Windows now frees GPU memory promptly when a window closes.
- Reduced rendering overhead for minimized windows on Windows and X11.
- Added clipboard support for files and folders on Windows.
- Added support for copying images to the clipboard on Linux and FreeBSD.
- Added custom window input regions on X11.
- X11 and Wayland now report input region support and return errors when setup fails.
- Fixed initial window placement on X11.
- Windows, Linux and FreeBSD now use app-defined credential keys. Users may need to sign in again.
- Fixed spurious resize events on Android and HarmonyOS.
- HarmonyOS PCs now report the last window title set by the app.
- Fixed missed task wakeups when restoring web pages.
- The web dispatcher now stops waiting for wakeups on navigation.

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

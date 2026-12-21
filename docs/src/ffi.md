---
title: External Languages and FFI
description: Submit a MAUI interface from Python or C, receive button events and release the window.
---

# External Languages and FFI

English · [简体中文](../zh/ffi.md)

Use the C API to submit a view tree, update individual nodes and receive events from MAUI.

## Run the Python counter {#counter}

Install the [desktop build tools](./quick-start.md#create-a-project) and Python 3. From the [MAUI repository](https://github.com/maui-rs/maui) root, build the library and run the example.

```sh
cargo build -p maui_ffi --features native
python3 crates/interop/maui_ffi/examples/counter.py target/debug/libmaui_ffi.dylib
```

The example uses macOS. Use `libmaui_ffi.so` on Linux and FreeBSD or `maui_ffi.dll` on Windows. Click the button to increment the counter. The default build manages UI state. The `native` feature enables desktop windows.

## Submit a view {#submit}

1. Create an independent UI state with `maui_window_create`. Its initial revision is 0.
2. Use [`maui.h`](https://github.com/maui-rs/maui/blob/main/crates/interop/maui_ffi/include/maui.h) to construct a batch with a window ID, request ID, expected revision, commands and UTF-8 data.
3. Call `maui_submit`. A successful batch advances the revision once. Failed batches leave the view unchanged. Reuse the input buffer after the call returns.
4. Run `maui_window_run` on the process main thread to open a desktop window. Call it once per process.

Keep input bytes readable and unchanged until the call returns. Output buffers must be writable, aligned and disjoint.

## Receive events {#events}

Use `maui_wait_event` on a foreign worker thread or `maui_poll_event` to read without blocking. Use polling on WebAssembly. Button events carry the node, binding, request and revision.

Call `maui_window_capability_state` after `MAUI_CAPABILITIES_CHANGED`. The `mounted` field is zero until the first render. Test the `supported`, `pending` and `inactive` masks with the `MAUI_CAP_*` flags in `maui.h`. `maui_window_capabilities` returns just the supported mask.

Bind `MAUI_FOCUS`, `MAUI_KEY_DOWN`, `MAUI_KEY_UP` or `MAUI_PINCH` with `MAUI_BIND`. Read the key, modifiers, position and phase with `maui_next_event(window, 0, &event)`. All readers consume the same queue. Use one reader per window.

Give `MAUI_LIST` a height and append equal-height rows. MAUI builds elements for the visible range and measures a sample row.

`MAUI_ROW` lays out children horizontally. Give `MAUI_SCROLL` a bounded height for vertical scrolling. Use `MAUI_SET_TEXT` for the image path on `MAUI_IMAGE` or the initial value on `MAUI_INPUT`. Bind `MAUI_CHANGE` to make the input editable. On change, read the latest value with `maui_read_text` and use the new revision for subsequent updates.

Once the window closes, the wait returns `MAUI_CLOSED`. Release the handle with `maui_window_destroy`.

## Limits and recovery {#limits}

| Resource    | Limit                                                  |
| ----------- | ------------------------------------------------------ |
| Submission  | 24 MiB and up to 262,144 commands                      |
| View tree   | 65,536 nodes and a maximum depth of 64                 |
| UTF-8 text  | 16 MiB retained per window and 16 MiB copied per batch |
| Event queue | 256 events per window                                  |

- On `MAUI_REVISION_CONFLICT`, read the current state with `maui_window_revision` and `maui_read_text` and rebuild the command batch.
- If `maui_activate` returns `MAUI_QUEUE_FULL`, drain pending events before retrying. Resync your state after `MAUI_OVERFLOW` because native events may have been lost.

## iOS / iPadOS, tvOS and watchOS {#ios}

Link `maui_ffi` statically with the `native` feature and use the target's `Info.plist` from the MAUI template. Call `maui_window_run` once on the main thread at launch. It starts UIKit on iOS and tvOS, or the watch app on watchOS. If your app already owns the event loop, [embed a view](#embed).

## Embed a view in a MAUI app {#embed}

Enable the `view` feature of the Rust application's `maui_ffi` dependency to display external UI on desktop, iOS, tvOS, watchOS, Android, HarmonyOS and the web. Create a handle with `maui_window_create` and bind it once on the application's UI thread.

```rust
fn external_ui(id: u64, cx: &mut maui::App) -> maui::Entity<maui_ffi::ForeignView> {
    maui_ffi::bind_view(id, cx).expect("bind MAUI view")
}
```

Keep the returned entity as the window root or a child. Call `maui_submit` on the same library instance, or the same Wasm instance on Web. Pending submissions share one redraw notification. `MAUI_READY` signals that the view is bound. Dropping the view closes the event queue. The owner still calls `maui_window_destroy`.

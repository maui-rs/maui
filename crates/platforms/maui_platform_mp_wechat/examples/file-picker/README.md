# WeChat file picker

English · [简体中文](https://github.com/rust-maui/maui/blob/main/crates/platforms/maui_platform_mp_wechat/examples/file-picker/README-ZH.md)

A TypeScript example that selects one file from a WeChat conversation and
displays its name. It demonstrates the host API and page lifecycle.

## Connect a page

1. Import `createFilePage` from [adapter.ts](https://github.com/rust-maui/maui/blob/main/crates/platforms/maui_platform_mp_wechat/examples/file-picker/adapter.ts) and use [file-picker.wxml](https://github.com/rust-maui/maui/blob/main/crates/platforms/maui_platform_mp_wechat/examples/file-picker/file-picker.wxml) for the button and label.
2. In `onLoad`, create a picker with `createFilePage(wx, patch => this.setData(patch), showError)`. Pass a function that handles error messages.
3. Apply `picker.data`, call `picker.choose()` on tap and call `picker.onUnload()` when leaving the page.

Run `npm test` here with Node.js 22.23.4+ to check stale callbacks using a simulated host.

For use from a Rust view, see [WeChat plugin adapters](https://github.com/rust-maui/maui/blob/main/docs/src/native-plugins.md).

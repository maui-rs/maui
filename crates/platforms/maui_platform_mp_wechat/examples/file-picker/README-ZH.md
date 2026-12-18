# 微信聊天文件选择器

[English](https://github.com/rust-maui/maui) · 简体中文

这个 TypeScript 示例从微信聊天中选择一个文件并显示文件名，用于演示宿主 API 和页面生命周期。

## 接入页面

1. 从 [adapter.ts](https://github.com/rust-maui/maui/blob/main/crates/platforms/maui_platform_mp_wechat/examples/file-picker/adapter.ts) 导入 `createFilePage`，用 [file-picker.wxml](https://github.com/rust-maui/maui/blob/main/crates/platforms/maui_platform_mp_wechat/examples/file-picker/file-picker.wxml) 显示按钮和文件名。
2. 在 `onLoad` 中调用 `createFilePage(wx, patch => this.setData(patch), showError)` 创建选择器。传入自己的 `showError` 函数处理错误。
3. 用 `picker.data` 初始化页面。点击时调用 `picker.choose()`，页面卸载时调用 `picker.onUnload()`。

在本目录执行 `npm test`，用模拟宿主验证过期回调会被忽略。需要 Node.js 22.23.4 或更高版本。

要从 Rust 视图调用该能力，请参阅[微信小程序插件接入](https://github.com/rust-maui/maui/blob/main/docs/zh/native-plugins.md)。

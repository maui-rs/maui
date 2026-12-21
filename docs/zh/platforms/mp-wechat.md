---
title: 微信小程序
description: 用共享的 Rust 视图构建微信小程序并在微信中预览。
---

# 微信小程序

[English](../../src/platforms/mp-wechat.md) · 简体中文

微信小程序需要**基础库 3.7.1 及以上**。验证最低版本时，在微信开发者工具中选择 3.7.1。页面加载时，MAUI 会检查设备上的基础库版本。若插件要求更高版本，请在构建前将 `MAUI_MIN_VERSION` 设为该版本。

## 构建工程 {#build}

在[新建的 MAUI 应用](../quick-start.md#create-a-project)目录中运行以下命令。首次构建时，MAUI 会通过 `rustup` 按需安装 `wasm32-wasip1`。

构建前将 `MAUI_MP_WECHAT_APPID` 设为你有开发权限的小程序 AppID。

```sh
maui doctor mp-wechat
maui build mp-wechat --release
```

将 `build/mp-wechat/` 导入微信开发者工具。重新构建会替换输出目录，请在 `platforms/mp-wechat/` 下编辑源文件。

要用 `maui run mp-wechat` 自动打开工程，请先在开发者工具的「设置 → 安全设置」中开启服务端口。可用 `MAUI_MP_WECHAT` 指定 [CLI](https://developers.weixin.qq.com/miniprogram/dev/devtools/cli.html) 路径。若设置了访问令牌，可通过 `WECHAT_DEVTOOLS_CLI_TOKEN` 提供。

`maui build mp-wechat --release` 使用 Node.js 将 Wasm 压缩为 `maui/app.wasm.br`。WXWebAssembly 直接加载压缩文件。调试构建使用 `maui/app.wasm`。

## 共享视图 {#shared-view}

在 `src/ui.rs` 中导入 `maui::prelude::*` 并实现 [`Render`](../concepts/views-elements.md#shared-view)。每个微信页面各有一个 MAUI 窗口。元素布局、`cx.listener`、动画帧和 `uniform_list` 都使用窗口的实现。

微信优先使用 WebGL 2，无法创建上下文时尝试 WebGL 1。WebGL 不可用或上下文丢失时，Canvas 2D 接着绘制同一份画面。WXML 只承载画布、输入法和错误提示。

图片、SVG、渐变、图案、路径、边框和阴影默认可用。用 `img` 显示图片，用 `svg().data(…)` 绘制单色图标。可在 `Page::configure` 中通过 `Application::with_assets` 注册共享资源。用 `cx.text_system().add_fonts(…)` 注册嵌入的 TTF 或 OTF 字体。微信异步加载字体，加载成功前使用回退字体，成功后自动重新排版。通过 `cx.service()` 获取每个页面的 Rust 插件服务。

[网络图片](../app/platform-projects.md#remote-images)通过 `wx.request` 加载。页面卸载时会取消未完成的下载。

## 页面和分包 {#pages}

在 `platforms/mp-wechat/app.json` 的 `pages` 或 `subPackages` 中声明路由。构建时，MAUI 为没有宿主文件的页面生成入口。自定义页面请同时提供 JS 和 WXML。独立分包需要自备页面及运行时。

```json
{
  "pages": ["pages/index/index"],
  "subPackages": [{ "root": "catalog", "pages": ["detail/index"] }]
}
```

在 `platforms/mp-wechat/wasm/lib.rs` 的 `Page::event` 中，用 `host.route().as_str()` 读取 `catalog/detail/index`，用 `Event::Loaded` 读取查询参数。在点击回调中用 `let host = cx.global_mut::<Host>();` 取得宿主，调用 `host.navigate(Navigation::Push("/catalog/detail/index?name=MAUI"))` 打开详情页，用 `Navigation::Back` 返回。每个页面独立持有状态。导航结果通过 `Event::Reply` 返回。[插件调用](../native-plugins.md#mp-wechat)直接在 Rust 服务上使用 `.await`。

## 预览与上传 {#ci}

运行 `npm install --prefix platforms/mp-wechat`。设置 `MAUI_MP_WECHAT_APPID`，将 `MAUI_MP_WECHAT_PRIVATE_KEY` 指向源码和构建目录之外的上传密钥，并在微信平台配置 IP 白名单。

```sh
maui preview mp-wechat
maui upload mp-wechat --version 0.1.0
```

[官方 miniprogram-ci](https://www.npmjs.com/package/miniprogram-ci) 可以无界面运行。预览二维码保存在 `build/preview.png`，上传生成开发版本。提审和发布需要单独操作。

## 文件选择器 {#file-picker}

`maui_platform_mp_wechat` 中的 `examples/file-picker` 示例支持从聊天会话选择文件。每个页面创建一个适配器，在 `onUnload` 中释放。

---
title: "示例代码"
description: "在 MAUI 示例中体验 Material UI 和 Liquid UI 组件。"
---

# 示例代码

[English](../src/examples.md) · 简体中文

从 MAUI 仓库根目录运行示例。将 `hello_world` 换成下方任一示例名称即可切换示例。

```sh
cargo run -p maui --example hello_world
```

[快速入门](./quick-start.md)介绍如何在自己的项目中创建窗口。

## 按主题查找示例 {#framework-examples}

### 布局与文本 {#layout-and-text}

- `hello_world` 样式化问候语并排列彩色方块。
- `grid_layout` 按行列布局元素。
- `text` 设置文字样式。
- `text_layout` 比较对齐、字重和装饰线。
- `text_wrapper` 观察容器宽度变化时的换行。
- `uniform_list` 只渲染长列表的可见行。
- `data_table` 组合虚拟行、列和自定义滚动条。
- `list_example` 保持列表底部对齐。
- `tree` 绘制深层元素树。

### 输入与焦点 {#input-and-focus}

- `input` 编辑与选择文本，使用剪贴板。
- `focus_visible` 显示键盘导航的焦点提示。
- `tab_stop` 用 Tab 在控件之间移动。
- `drag_drop` 在来源和目标之间拖放。
- `mouse_pressure` 读取支持设备的压力值。
- `scrollable` 在有限区域内滚动。
- `anchor` 根据锚点定位元素。
- `popover` 显示浮层。
- `a11y` 使用无障碍控件。
- `testing` 运行交互计数器和输入测试。
- `view_example` 组合可复用视图。
- `active_state_bug` 检查按下状态。

### 绘制 {#drawing}

- `painting` 自定义绘制。
- `paths_bench` 测量路径绘制性能。
- `gradient` 比较不同色彩空间的渐变。
- `pattern` 平铺背景图案。
- `opacity` 改变透明度。
- `shadow` 比较盒阴影。
- `image` 加载和调整本地与远程图片。
- `image_gallery` 共享图像缓存。
- `image_loading` 显示图片加载状态。
- `gif_viewer` 播放 GIF。
- `svg` 绘制矢量图形。
- `animation` 随时间改变元素的变换。
- `svg_animation` 比较 SVG 动画和绘制次数。

### 窗口和应用行为 {#windows}

- `window` 打开普通窗口、对话框、弹窗与浮动窗口。
- `window_positioning` 调整窗口初始位置。
- `window_movable` 比较标题栏拖动行为。
- `window_shadow` 自定义窗口阴影。
- `on_window_close_quit` 关闭窗口时退出。
- `move_entity_between_windows` 将同一视图移至其他窗口。
- `set_menus` 关联应用菜单和动作。
- `system_notifications` 发送、替换与关闭系统通知。
- `layer_shell` 在支持的 Linux 合成器创建图层表面。
- `toggle_headless` 切换 Linux 显示连接并保留应用状态。
- `native_view` 在 macOS 嵌入原生网页视图。
- `native_view_appkit_field` 在框架与原生文本框之间转移键盘输入。
- `ownership_post` 追踪实体间的数据流。

## 在浏览器中体验示例 {#browser-gallery}

[启动浏览器示例集](./platforms/web.md#run-the-gallery)后，选择 Input 体验文本编辑，或选择 Prime sieve 查看后台任务。

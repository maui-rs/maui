## 0.9.3

- 修复了 Web 复制粘贴出现异常的问题。
- 修复 Windows 剪贴板写入失败的问题。
- 新增 Android、HarmonyOS 和微信小程序的文本剪贴板支持。
- 新增 tvOS、watchOS、HarmonyOS PC 和智能手表支持。
- `ClipboardReadError` 更名为 `ClipboardError`。
- 修复了Linux 和 FreeBSD 文件选择失败被误判为取消的问题。
- 默认支持网络图片加载，移除了 `maui_http_client`。
- 修复布局变化后悬停样式未刷新、隐藏视图仍响应操作的问题。
- 修复 HarmonyOS 新项目构建时的模块版本和表冠事件警告。
- 由 `maui_scheduler` 统一调度和执行任务，移除 `wasm_thread`。
- `maui build web` 和 `maui run web` 新增 `--threads` 选项。
- 未启动模拟器时，`maui run` 会自动选择兼容的 Apple 模拟器。
- 修复 FreeBSD 无法链接 `LOCALBASE` 下系统库的问题。
- 修正 macOS 窗口恢复测试对程序坞尺寸变化的判断。
- 修复 Linux 和 FreeBSD 的默认字体回退问题。

## 0.9.2

- Linux X11 改用 `xim` 0.6.0 版本。
- 统一 Core Text 和 cosmic-text 的字体匹配规则。
- macOS 和 iOS 改用 Core Text，移除 `zed-font-kit`。
- 修复 Windows 缺少 Direct Manipulation 时无法创建窗口的问题。

## 0.9.1

- 重构 GPUI 代码为新结构，命名为 MAUI。
- 新增平台插件、外部语言绑定、终端项目管理等机制。
- 新增移动端、HarmonyOS、微信小程序等平台的支持。

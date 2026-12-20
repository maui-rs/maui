## 0.9.2

- Linux X11 改用 `xim` 0.6.0 版本。
- 统一 Core Text 和 cosmic-text 的字体匹配规则。
- macOS 和 iOS 改用 Core Text，移除 `zed-font-kit`。
- 修复 Windows 缺少 Direct Manipulation 时无法创建窗口的问题。

## 0.9.1

- 重构 GPUI 代码为新结构，命名为 MAUI。
- 新增平台插件、外部语言绑定、终端项目管理等机制。
- 新增移动端、HarmonyOS、微信小程序等平台的支持。

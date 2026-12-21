## 0.9.5

- 修复同一视图在多处显示时刷新不同步的问题。
- 减少交互元素的内存分配和鼠标移动监听。
- 限制字形和文本排版缓存的大小。
- 加载新字体后重新计算字形边界和字体度量。
- 修复列表快速滚动时丢失滚动事件的问题。
- 修复等高列表插入新行后滚动范围跳变的问题。
- 修正百分比内边距下的滚动范围。
- 修正非正方形区域的线性渐变角度。
- 渐变色标重合或逆序时，在第一个色标处切换颜色。
- 无障碍根节点覆盖整个窗口。
- 缩放后的无障碍节点边界与屏幕像素对齐。
- 新增 `Styled::styled`，支持复用样式。
- 新增角度构造函数 `degrees`、`gradians` 和 `turns`。
- 移除 `percentage` 和 `Percentage`，旋转角度统一使用 `Radians`。
- 图片帧改用 `ImageFrame`，显式区分 RGBA 和 BGRA。
- 修复焦点切换后旧输入框仍能接收输入的问题。
- 新增 `BackgroundExecutor::spawn_blocking` 执行阻塞任务。
- 前台任务支持空闲调度，移除无效的优先级参数。
- 专用任务统一通过 `dedicated()` 创建，使用 `ThreadPriority` 设置线程优先级。
- 修复嵌套操作的耗时统计。
- 使用预留 ID 创建实体时也会触发 `observe_new`。
- 系统专用的窗口和应用接口仅在对应平台可用。
- `PlatformWindow::draw` 改为返回 `DrawOutcome`。
- 画面提交暂时失败时重试，无需重建场景。
- 修复 GPU 恢复后文字和图片缺失的问题。
- `prevent_app_nap` 从 `BackgroundExecutor` 移至 `App`。
- 移除 `Scene::replay`，绘制回放改由窗口管理。
- 精灵图集句柄由 `Arc` 改为 `Rc`。
- macOS 改为在后台获取 Metal 可绘制对象。
- macOS 菜单快捷键随焦点更新。
- 修复 macOS 非活动窗口的鼠标悬停检测问题。
- Windows 支持拖动自定义边框窗口并调整其大小。
- Windows 支持读取系统文字缩放比例和电源模式。
- Windows 支持将文件添加到最近使用的文档。
- 修复 Windows 跨屏窗口恢复位置错误的问题。
- 修复 Windows 关闭窗口后显存释放延迟的问题。
- 减少 Windows 和 X11 窗口最小化后的渲染开销。
- Windows 支持将文件和文件夹复制到剪贴板。
- Linux 和 FreeBSD 支持将图片写入剪贴板。
- X11 支持自定义窗口输入区域。
- X11 和 Wayland 支持查询输入区域能力，设置失败时返回错误。
- 修复 X11 窗口初始位置偏移的问题。
- Windows、Linux 和 FreeBSD 改用应用指定的凭据键，升级后可能需要重新登录。
- 修复 Android 和 HarmonyOS 误触发窗口大小变更事件的问题。
- HarmonyOS 电脑支持读取应用设置的窗口标题。
- 修复 Web 页面恢复后任务未被唤醒的问题。
- 离开 Web 页面时停止等待任务唤醒。

## 0.9.4

- 新项目支持统一的启动配置和资源嵌入。
- Rust 和 C 接口支持查询窗口能力及其可用状态。
- HarmonyOS 电脑支持窗口标题、关闭确认、全屏和光标切换。
- HarmonyOS 手表支持按圆屏轮廓布局。
- Windows、Linux 和 FreeBSD 支持单实例启动和链接转发。
- 外部 UI 协议新增横向布局、滚动、图片、输入框和虚拟列表。
- 外部 UI 协议支持焦点、按键和缩放事件。
- 修复 macOS 剪贴板测试并发运行时相互干扰的问题。
- 新增双指缩放手势，tvOS 支持方向键切换焦点。
- 扩展移动端、电视、手表、Web 和微信小程序的无障碍支持。
- 支持读取系统字号、布局方向、对比度和减少动态效果偏好。
- 输入框新增键盘类型、密码模式、拖选、触屏编辑、撤销和重做。
- 支持多行编辑、表单提交和键盘焦点切换。
- 键盘弹出时，滚动容器和虚拟列表会自动显示当前输入框。
- Android、HarmonyOS、tvOS 和 watchOS 接入系统输入法。
- Android 支持预测性返回、安全区、键盘避让、链接接收和按需渲染。
- HarmonyOS 支持系统返回、安全区、键盘避让、链接接收和按需渲染。
- 微信小程序支持加载自定义字体，区分应用生命周期和页面显隐。
- 修复微信小程序的多点触控、光标同步和切换输入框后内容串写的问题。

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

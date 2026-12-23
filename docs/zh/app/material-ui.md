---
title: Material UI
description: 在 MAUI 中使用 Material 组件搭建表单，管理控件状态和主题。
---

# Material UI

[English](../../src/app/material-ui.md) · 简体中文

## 添加组件库 {#add}

```sh
cargo add material_ui
```

Material UI 默认采用 Material 3 Expressive，需要 Rust 1.97+ 和 MAUI 0.9.6+。在 `src/ui.rs` 中直接组合组件和 `div()`，无需注册平台服务。

## 搭建表单 {#form}

把控件值保存在视图中。为每个交互控件设置稳定的 ID，重新渲染时就能保留焦点。

```rust
use material_ui::{AppBar, Button, Card, Scaffold, Switch};
use maui::{Context, Window, prelude::*};

#[derive(Default)]
struct Settings {
    reminders: bool,
}

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Scaffold::new()
            .app_bar(AppBar::new("Settings"))
            .child(Card::new()
                .child(Switch::new("alerts", "Reminders", self.reminders,
                    cx.processor(|view, value, _, cx| {
                        view.reminders = value;
                        cx.notify();
                    })))
                .child(Button::new("reset", "Reset")
                    .disabled(!self.reminders)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.reminders = false;
                        cx.notify();
                    }))))
    }
}
```

用 `cx.processor` 接收控件的新值，用 `cx.listener` 处理点击事件。打开 `Dialog`、`BottomSheet` 或 `Menu` 时，将它加入元素树。关闭时在回调中移除它，焦点会回到原来的控件。

弹窗正文用 `Dialog::message`。自定义内容中，需由读屏软件朗读的独立文本用 `maui::text!("…")`，按钮和输入框会自行提供标签。

## 主题 {#theme}

组件默认跟随窗口的明暗模式、文字缩放、对比度和减弱动态效果设置。要自定义主题色，在应用启动回调中、打开窗口前设置两套配色。

```rust
material_ui::Themes::from_seed(maui::rgb(0x006a68)).install(cx);
```

`Themes::from_seed` 从指定的颜色生成明暗两套配色。应用收到新的主题色时可重新安装。用 `themes.scope(content)` 限定作用范围，用 `Theme::dark().scope(content)` 固定局部深色。子元素和弹层会继承主题。

`theme.typography` 和 `theme.emphasized` 各有 15 种文字样式。导入 `MaterialText` 后，用 `div().type_style(theme.emphasized.headline_small)` 同时设置字号、行高、字重和字间距。

`Themes::from_palette` 可以指定 HCT 配色风格和对比度。用 `Palette::new(seed).with_secondary(accent)` 生成双色主题。配色只需在主题变化时计算一次。

## 按钮与动效 {#expressive}

`ButtonTheme` 控制默认尺寸、形状和样式。用 `theme.buttons` 设置主题默认值，或用 `ButtonTheme::scope` 限定到某个区域。

```rust
use material_ui::{Button, ButtonGroup, ButtonSize, Icon};

let actions = ButtonGroup::new("reply")
    .connected()
    .size(ButtonSize::Medium)
    .button(Button::new("yes", "Accept").icon(Icon::Check)
        .on_click(|_, _, _| println!("Accepted")))
    .button(Button::new("no", "Decline")
        .on_click(|_, _, _| println!("Declined")));
```

- `SplitButton` 将主操作和次操作分开。用 `FabMenu` 展开多个悬浮操作，或用 `FloatingToolbar` 组合常用操作。
- `ProgressIndicator::wavy` 可用于直线和圆形进度条。短暂等待用 `LoadingIndicator`，下拉刷新时可用 `progress` 控制形状。
- `Shape::ALL` 列出 35 种形状。用 `Shape::Heart.draw(48., theme.colors.primary)` 绘制图案。自定义加载动画时，在视图初始化时创建并保存 `ShapeSequence`。
- `MotionScheme::expressive()` 分别控制位移和颜色等效果。开启系统减弱动态效果后，循环动画停止，状态切换立即完成。

## 表单校验 {#validation}

将 `FormState` 保存在视图中。输入框失焦时开始校验，提交时检查全部字段并聚焦首个错误。校验函数的第二个参数可以读取其他字段。

```rust
use material_ui::{Form, FormField, FormState};
use maui::{Context, Entity, Window, prelude::*};

struct Profile {
    form: Entity<FormState>,
}

impl Profile {
    fn new(cx: &mut Context<Self>) -> Self {
        let form = cx.new(|_| FormState::new([
            FormField::new("name", "Name").validate(|value, _| {
                value.trim().is_empty().then(|| "Required".into())
            }),
        ]).on_submit(|values, _, _| {
            println!("{}", values["name"]);
        }));
        Self { form }
    }
}

impl Render for Profile {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Form::new("profile", &self.form)
            .label("Profile")
            .submit_button("Save")
    }
}
```

`on_submit_async` 接收返回 `Result<(), SharedString>` 的异步函数。等待期间禁止重复提交。编辑或重置会丢弃待处理的结果。用 `self.form.update(cx, |form, cx| form.reset(cx))` 恢复初始值。

## 导航与手势 {#adaptive}

- 用 `Scaffold::adaptive_navigation` 传入 `NavigationBar`。可用宽度小于 600 逻辑像素时显示底栏，达到 600 时切换为侧栏，达到 840 时展开抽屉。当前选项保存在视图中。`BottomAppBar` 可放置常用操作和悬浮按钮。
- `Carousel::layout` 支持全屏、主项突出、多项浏览和等宽溢出。每次只构建可见项，支持滑动、键盘和读屏操作。
- `Navigator::push` 打开全屏页面，`Dialog::confirm("Delete?").show(window, cx)` 打开确认框。保存返回的句柄后在异步任务中等待结果。确认返回 `Some(true)`，取消按钮返回 `Some(false)`，按 Esc 或系统返回键得到 `None`。
- `Snackbar::new("saved", "Saved").show(window, cx).detach()` 在当前窗口排队显示通知。
- `PullToRefresh` 和 `ScrollView::track` 使用同一个 `ScrollHandle`。滚到顶部后向下拖动，超过阈值并松手才会刷新。将请求状态传给 `refreshing`，完成后恢复为 `false`。
- `DateRangePicker` 通过 `DateRange::starting(day)` 设置起点。方向键只移动焦点，回车或点击确定端点。区间包含首尾两天。

## 本地化 {#localization}

内置中英文。用 `Localizations::default().with("fr", strings).install(cx)` 添加语言，也可以用 `strings.scope(content)` 为局部视图指定语言。`MaterialStrings` 包含月份、星期、时间、编辑菜单和手势操作的文案。优先匹配完整语言标签，再逐级回退。

## 常用组件 {#components}

- `TextField` 支持填充和描边。用 `Form::connected()` 组合相邻输入框，或用 `FieldPosition` 分别指定位置。搜索用 `SearchBar` 或 `Autocomplete`。
- `ScrollField` 支持数值范围、循环滚动和键盘输入。月份、单位等文字选项可使用 `ScrollField::from_options`，空列表返回 `None`。`TimePicker` 默认使用滚动模式，也可以传入 `TimePickerMode::Dial` 或 `TimePickerMode::Input`。用 `twelve_hour(true)` 显示上下午。
- 选择控件包括 `Checkbox`、`RadioGroup`、`Switch`、`FilterChip`、`InputChip`、`AssistChip`、`SuggestionChip` 和 `SegmentedButton`。用 `Slider` 选择单个数值，用 `RangeSlider` 选择区间。
- 搭建页面可组合 `Scaffold`、`AppBar`、`Tabs`、`Drawer`、`NavigationBar` 和 `NavigationRail`。
- 普通表单可用 `ScrollView` 滚动。`Dialog` 和 `BottomSheet` 自动管理焦点，键盘弹出时会根据可用空间调整位置。

## 长列表与选项 {#collections}

给 `ListView` 设置可用高度，保持每行等高。它只构建可见区域的行和用于测量的样本行。行高不固定时可用 `maui::list`。

```rust
use material_ui::ListView;
use maui::{div, prelude::*, px};

let rows = div().h(px(320.)).child(
    ListView::new("cities", 100_000, |i, _, _| {
        div().h(px(48.)).child(format!("City {i}"))
    }),
);
```

大型数据集的非空查询会在后台分段执行，修改查询或关闭列表会取消旧任务。固定选项用 `DropdownMenu`，允许输入时用 `Autocomplete`。将 `Suggestions::new(labels)` 保存在视图中，传入它的克隆即可共享数据和搜索索引。自动补全可用 `.limit(30)` 在匹配到 30 项后停止搜索，或用 `.filter(false)` 直接按服务端返回的顺序显示结果。

要自定义外观，可以直接使用 `maui::ui` 下的 `pressable`、`toggle`、`ChoiceGroup`、`RangeControl`、`TextField` 和 `Modal`。

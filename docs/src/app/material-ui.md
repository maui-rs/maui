---
title: Material UI
description: Build a MAUI form with Material components, controlled values and adaptive colors.
---

# Material UI

English · [简体中文](../../zh/app/material-ui.md)

## Add the library {#add}

```sh
cargo add material_ui
```

Material UI uses Material 3 Expressive by default and requires Rust 1.97+ and MAUI 0.9.6+. Compose components with `div()` in `src/ui.rs`. No platform service registration is needed.

## Build a form {#form}

Keep the value in your view. Give each interactive control a stable ID so it can retain focus across renders.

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

Use `cx.processor` for callbacks that receive a value and `cx.listener` for click events. Place a `Dialog`, `BottomSheet` or `Menu` in the tree while open. Remove it in the dismiss callback to return focus to its opener.

Use `Dialog::message` for the main text. In custom content, `maui::text!("…")` gives standalone text an accessible identity. Buttons and fields already announce their labels.

## Theme {#theme}

The default follows each window’s appearance, text scale, contrast and motion preferences. To set your own accent, install both color schemes in the application startup callback before opening a window.

```rust
material_ui::Themes::from_seed(maui::rgb(0x006a68)).install(cx);
```

`Themes::from_seed` generates light and dark schemes. Reinstall when your app receives a new accent. Use `themes.scope(content)` for a subtree or `Theme::dark().scope(content)` to pin a dark surface. Descendants and popups inherit the theme.

`theme.typography` and `theme.emphasized` each provide 15 styles. Import `MaterialText` and call `div().type_style(theme.emphasized.headline_small)` to set size, line height, weight and tracking together.

Use `Themes::from_palette` to set the HCT palette style and contrast. For a two-color theme, build the palette with `Palette::new(seed).with_secondary(accent)`. Resolve colors once per theme change.

## Buttons and motion {#expressive}

Set `theme.buttons` to customize the default size, shape and style. Use `ButtonTheme::scope` to override them in one subtree.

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

- `SplitButton` separates a primary action from a secondary action. Use `FabMenu` for several floating actions or `FloatingToolbar` for frequently used tools.
- Use `ProgressIndicator::wavy` with linear or circular progress. For a short wait, use `LoadingIndicator`. Set `progress` to drive its shape during a pull gesture.
- `Shape::ALL` lists the 35 shapes. Draw a shape with `Shape::Heart.draw(48., theme.colors.primary)`. For a custom loading animation, create a `ShapeSequence` once and store it in your view.
- `MotionScheme::expressive()` separates spatial motion from visual effects. Reduced motion stops repeating animations and snaps controls to their new state.

## Validate a form {#validation}

Keep a `FormState` entity in your view. Fields validate on blur. Submitting validates all fields and focuses the first error. A validator can read other fields through its second argument.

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

`on_submit_async` takes an async function returning `Result<(), SharedString>`. A pending submission blocks duplicate requests. Editing or resetting discards pending results. Call `self.form.update(cx, |form, cx| form.reset(cx))` to restore the initial values.

## Navigation and gestures {#adaptive}

- Pass a `NavigationBar` to `Scaffold::adaptive_navigation`. It appears at the bottom below 600 logical pixels, as a rail from 600, and as a drawer from 840. Keep the selection in the view. Use `BottomAppBar` for actions and an optional floating button.
- Choose `CarouselLayout::FullScreen`, `Hero`, `MultiBrowse` or `Uncontained` with `Carousel::layout`. Only visible items are built. Users can swipe, press arrow keys or use a screen reader.
- Use `Navigator::push` for a full-screen route or `Dialog::confirm("Delete?").show(window, cx)` for a confirmation. Await the returned handle in an async task. Confirm returns `Some(true)`, Cancel returns `Some(false)` and Escape or system back returns `None`.
- Call `Snackbar::new("saved", "Saved").show(window, cx).detach()` to queue a notice in this window.
- Give `PullToRefresh` and `ScrollView::track` the same `ScrollHandle`. A downward pull at the top triggers a refresh on release past the threshold. Set `refreshing` while the request runs.
- Initialize `DateRangePicker` with `DateRange::starting(day)`. Arrow keys move focus. Enter or a click selects an endpoint. The range includes both dates.

## Localization {#localization}

English and Chinese are built in. Add a locale with `Localizations::default().with("fr", strings).install(cx)` or set one for a subtree with `strings.scope(content)`. `MaterialStrings` covers calendar and clock labels, editing commands and gesture actions. Lookup starts with the full locale tag and falls back to shorter tags.

## Components {#components}

- Choose a filled or outlined `TextField`. Group adjacent fields with `Form::connected()` or assign a `FieldPosition` to each field. Use `SearchBar` or `Autocomplete` for search.
- `ScrollField` supports bounded values, looping and typed input. Use `ScrollField::from_options` for labels such as months or units. An empty list returns `None`. `TimePicker` defaults to a wheel. Select `TimePickerMode::Dial` or `TimePickerMode::Input` for other layouts. Call `twelve_hour(true)` to display AM and PM.
- Choose between `Checkbox`, `RadioGroup`, `Switch`, `FilterChip`, `InputChip`, `AssistChip`, `SuggestionChip` and `SegmentedButton`. Use `Slider` for a single value or `RangeSlider` for an interval.
- Compose screens with `Scaffold`, `AppBar`, `Tabs`, `Drawer`, `NavigationBar` and `NavigationRail`.
- Use `ScrollView` for a form. `Dialog` and `BottomSheet` manage focus and stay inside the available space when the keyboard opens.

## Large collections {#collections}

Give `ListView` a bounded height and equal-height rows. It builds the visible range and measures a sample row. For variable heights, use `maui::list`.

```rust
use material_ui::ListView;
use maui::{div, prelude::*, px};

let rows = div().h(px(320.)).child(
    ListView::new("cities", 100_000, |i, _, _| {
        div().h(px(48.)).child(format!("City {i}"))
    }),
);
```

Nonempty searches over large datasets run in chunks in the background. Changing the query or closing the popup cancels the previous search. Use `DropdownMenu` for a fixed set of options or `Autocomplete` for editable input. Keep `Suggestions::new(labels)` in the view and pass a clone to share the data and search index. Set `.limit(30)` to stop after 30 matches, or `.filter(false)` to display results in the order returned by your server.

For custom visuals, use `maui::ui::pressable`, `toggle`, `ChoiceGroup`, `RangeControl`, `TextField` and `Modal` directly.

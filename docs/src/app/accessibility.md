---
title: Accessibility
description: Make MAUI controls usable with screen readers and other tools.
---

# Accessibility

English · [简体中文](../../zh/app/accessibility.md)

Make your controls usable with screen readers and other assistive tools. Give
each control a role, a name, and any state and actions the tool needs. MAUI
exposes this information to the operating system through [AccessKit].

These APIs cover programmatic accessibility. Also provide readable contrast,
adjustable text size, reduced motion, and keyboard navigation.

Try the [accessibility example][a11y-example] from the repository root:

```sh
cargo run -p maui --example a11y
```

Use Tab and Shift-Tab to move between controls. With a screen reader, find
the counter, change its value, and activate **Reset counter**.

## Describe your interface {#describe-your-interface}

Use the accessibility tree to describe your controls independently of how you
draw them. A screen reader can announce a focused button, and voice control
can ask the same button to activate.

### Give elements stable IDs {#give-elements-stable-ids}

Set a local `ElementId` with a call such as `.id("reset")`. MAUI combines
that ID with its ancestors' IDs to make a `GlobalElementId`. In the
example, the reset button and spin button have the same `"root"` ancestor.
Wrappers without IDs don't contribute to the path.

Keep each global ID unique within a frame and stable across frames for the
same control. If you change an ID when the label or value changes, assistive
technology sees a removal and an addition instead of an update. In reorderable
lists, use IDs from the items' data rather than their positions.

### Set roles, names, and state {#set-roles-names-and-state}

For a `div` that represents a control, call `.id()` and set its role with
`.role()`. Giving a `div` an ID doesn't by itself expose it in the
accessibility tree. Use `Role::Button` for a button or `Role::Switch` for a
switch, for example.

Use `.aria_label()` to give a control an accessible name. The example uses
“Reset counter” for the button whose visible label is “Reset.”

```rust
{{#include ../../../crates/core/maui/examples/a11y.rs:139:154}}
```

Keep the name stable where possible and expose changing state separately.
For example, the switch has the name “Enable feature” and exposes its state
with `.aria_toggled()`. The spin button uses `.aria_numeric_value()` and
`.aria_min_numeric_value()` to expose its current value and its lower limit.

### Give repeated text unique IDs {#give-repeated-text-unique-ids}

When you call `text!` in a loop, pass an explicit ID with
`text!(id = item_id, label)` or give each text element a parent with a stable
item ID. The macro builds a `Text` element whose default ID comes from the call
site, not the text. Items from the same call site collide when they share the
same ancestor IDs. In the example's fixed task list, `.id(("task", i))` on each
parent keeps the repeated `text!` calls distinct.

If a parent control already provides the accessible name, use
`Text::new_inaccessible` to draw the label without adding a separate text
entry to the tree.

## Handle actions from assistive technology {#handle-accessible-actions}

Assistive technology sends an `AccessibleAction` to a specific element. This
isn't the same as a MAUI `Action` dispatched through a key
binding.

Use `.on_click()` for an exposed control that responds to pointer
and accessible clicks. For other actions, register `.on_a11y_action()` handlers.
The example's spin button registers `AccessibleAction::Increment` and
`AccessibleAction::Decrement`. Increment adds one, just as a pointer click
does. Decrement subtracts one without letting the count go below zero.

```rust
{{#include ../../../crates/core/maui/examples/a11y.rs:106:129}}
```

Call `cx.notify()` when the view changes so the next frame reports the new
value.

A role doesn't add keyboard behavior or manage focus for you. Make interactive
controls reachable by keyboard, provide visible focus, and make sure keyboard
and assistive input perform the same operation as pointer input. The example
uses `.tab_stop(true)` on its controls and handles Tab and Shift-Tab at the
root to move focus.

## Expose synthetic children {#synthetic-children}

Implement `Element::a11y_synthetic_children` when one custom `Element` needs
to expose several accessibility nodes. For example, expose a text input's
text runs as children so assistive tools can describe the text and its selection.

Add these nodes after prepaint, when layout information is available. Use
`A11ySubtreeBuilder` to assign stable synthetic IDs, add children, and set
properties on their parent, such as text selection.

## Platform support {#platform-support}

Use `window.supports(WindowCapabilities::ACCESSIBILITY)` to check for a host adapter. `window.is_a11y_active()` tells you when MAUI is building the tree. Some hosts always need a tree, so this flag cannot identify screen reader users.

Apple platforms use system accessibility elements. Android and HarmonyOS expose native controls for assistive tools. The web and WeChat Mini Programs use ARIA. Check names, focus and activation on each target device. Supported roles and actions vary by host.

MAUI provides AccessKit adapters for macOS native accessibility, Windows UI
Automation, and Linux AT-SPI. The Linux adapter is wired into both the Wayland
and X11 backends. Which roles, states, and actions a user can access depends on
the platform and the assistive tool.

Test on each desktop platform you ship to. Use a screen reader such as
VoiceOver, Narrator, or Orca to navigate to your controls. Check that the reader
announces their names and states, that you can activate them, and that focus
stays predictable when the UI changes.

[AccessKit]: https://accesskit.dev/
[a11y-example]: ../../../crates/core/maui/examples/a11y.rs

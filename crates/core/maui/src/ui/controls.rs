//! Keyboard, pointer and accessibility behavior shared by design systems.
use crate::{
    App, ClickEvent, Div, ElementId, FocusHandle, Role, SharedString, Stateful, Toggled, Window,
    div, prelude::*,
};
use std::{collections::BTreeSet, rc::Rc};

/// Input state from the same focus and pointer handlers used for activation.
/// Read it in the parent scope before creating the corresponding element.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ControlState {
    /// Pointer is held down, or Enter/Space is held without an intervening blur.
    pub pressed: bool,
    /// The hit target is under the pointer.
    pub hovered: bool,
    /// The target owns keyboard focus.
    pub focused: bool,
}
/// State used by a design system when resolving scoped control styles.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct WidgetState {
    /// Current pointer and keyboard interaction.
    pub input: ControlState,
    /// The control is selected, checked or mixed.
    pub selected: bool,
    /// The control is unavailable.
    pub disabled: bool,
    /// The control reports an invalid value.
    pub error: bool,
}

type StyleResolver = dyn Fn(WidgetState, &Window, &App) -> crate::StyleRefinement;
/// Style resolver inherited by participating controls, including deferred popups.
#[derive(Clone)]
pub struct ControlStyle(Rc<StyleResolver>);
impl PartialEq for ControlStyle {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
impl ControlStyle {
    /// Supply a pure resolver. It can run in both layout and paint.
    pub fn new(
        resolve: impl Fn(WidgetState, &Window, &App) -> crate::StyleRefinement + 'static,
    ) -> Self {
        Self(Rc::new(resolve))
    }
    pub(crate) fn resolve(
        &self,
        state: WidgetState,
        w: &Window,
        cx: &App,
    ) -> crate::StyleRefinement {
        (self.0)(state, w, cx)
    }
}
impl ControlState {
    pub(crate) fn read(s: &crate::InteractiveElementState, w: &Window) -> Self {
        let focused = s.control_focus.is_some_and(|id| id.is_focused(w));
        Self {
            focused,
            pressed: s.clicked_state.as_ref().is_some_and(|p| p.borrow().element)
                || (focused
                    && s.pending_keyboard_down
                        .as_ref()
                        .is_some_and(|p| *p.borrow() == Some(w.focus_generation()))),
            hovered: !w.last_input_was_touch()
                && s.hover_state.as_ref().is_some_and(|h| h.borrow().element),
        }
    }
}
impl Window {
    /// Inspect a named control while rendering its parent. No extra input
    /// listeners or per-frame subscriptions are installed.
    pub fn control_state(&mut self, id: impl Into<ElementId>) -> ControlState {
        self.with_global_id(id.into(), |key, w| {
            w.with_element_state_mut::<crate::InteractiveElementState, _>(key, |slot, w| {
                let s = slot.get_or_insert_default();
                ControlState::read(s, w)
            })
        })
    }
}

/// A button-like target. The normal MAUI click pipeline includes touch,
/// keyboard activation and assistive technology.
pub fn pressable(
    id: impl Into<ElementId>,
    role: Role,
    label: impl Into<SharedString>,
    disabled: bool,
    activate: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(role)
        .control_style(true)
        .aria_label(label)
        .aria_disabled(disabled)
        .when(!disabled, |el| {
            el.focusable()
                .tab_stop(true)
                .cursor_pointer()
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    activate(event, window, cx);
                })
        })
}

/// A controlled two-state target, or a checkbox with an indeterminate state.
pub fn toggle(
    id: impl Into<ElementId>,
    role: Role,
    label: impl Into<SharedString>,
    state: Toggled,
    disabled: bool,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    pressable(id, role, label, disabled, move |_, w, cx| {
        change(state != Toggled::True, w, cx);
    })
    .aria_toggled(state)
}

/// The selection of a group of choices. Single selection is exclusive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// The selected index, if any.
    Single(Option<usize>),
    /// The selected indices, in visual order.
    Multiple(BTreeSet<usize>),
}

impl Selection {
    /// Check whether a choice is selected.
    pub fn contains(&self, index: usize) -> bool {
        match self {
            Self::Single(value) => *value == Some(index),
            Self::Multiple(values) => values.contains(&index),
        }
    }
    /// Select one item or toggle its membership in a multi-select group.
    pub fn choosing(&self, index: usize) -> Self {
        match self {
            Self::Single(_) => Self::Single(Some(index)),
            Self::Multiple(values) => {
                let mut next = values.clone();
                if !next.insert(index) {
                    next.remove(&index);
                }
                Self::Multiple(next)
            }
        }
    }
}

type Change = Rc<dyn Fn(Selection, &mut Window, &mut App)>;

/// A controlled single or multiple selection group with a single tab stop.
/// Arrow keys move focus, skipping disabled entries. Exclusive groups follow focus.
pub struct ChoiceGroup {
    id: ElementId,
    labels: Vec<SharedString>,
    minimum: usize,
    selected: Rc<Selection>,
    disabled: BTreeSet<usize>,
    change: Change,
}

impl ChoiceGroup {
    /// Labels provide accessible names even if a renderer only displays icons.
    pub fn new(
        id: impl Into<ElementId>,
        labels: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: Selection,
        change: impl Fn(Selection, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            labels: labels.into_iter().map(Into::into).collect(),
            minimum: 0,
            selected: Rc::new(selected),
            disabled: BTreeSet::new(),
            change: Rc::new(change),
        }
    }
    /// Stable identifier for state and transitions shared by the group.
    pub fn id(&self) -> &ElementId {
        &self.id
    }

    /// Update the rendered selection without invoking the change handler.
    pub fn selection(mut self, selection: Selection) -> Self {
        self.selected = Rc::new(selection);
        self
    }

    /// Reject attempts to remove a selected choice below this count in a multiple selection.
    pub fn minimum_selected(mut self, count: usize) -> Self {
        self.minimum = count;
        self
    }
    /// Disable individual choices.
    pub fn disabled(mut self, indices: impl IntoIterator<Item = usize>) -> Self {
        self.disabled.extend(indices);
        self
    }

    /// Build items inside a group. The renderer supplies the item content and styles.
    pub fn render_items(
        &self,
        role: Role,
        window: &mut Window,
        cx: &mut App,
        mut render: impl FnMut(usize, &SharedString, bool, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        self.render_items_in(div(), role, window, cx, |i, label, selected, item, _, _| {
            render(i, label, selected, item)
        })
    }

    /// Render into a container that may already contain a shared background.
    /// The renderer can sample per-item motion while constructing the control.
    pub fn render_items_in<E: IntoElement>(
        &self,
        container: Div,
        role: Role,
        window: &mut Window,
        cx: &mut App,
        mut render: impl FnMut(usize, &SharedString, bool, Stateful<Div>, &mut Window, &mut App) -> E,
    ) -> Stateful<Div> {
        let mut group = container.id(self.id.clone()).flex();
        let enabled = |i: &usize| !self.disabled.contains(i);
        let first = (0..self.labels.len())
            .filter(enabled)
            .find(|i| self.selected.contains(*i))
            .or_else(|| (0..self.labels.len()).find(enabled));
        let handles: Rc<Vec<Option<FocusHandle>>> =
            Rc::new(window.with_id(self.id.clone(), |window| {
                (0..self.labels.len())
                    .map(|i| {
                        enabled(&i).then(|| {
                            let state = window
                                .use_keyed_state(("choice", i), cx, |_, cx| cx.focus_handle());
                            state.read(cx).clone().tab_stop(first == Some(i))
                        })
                    })
                    .collect()
            }));
        for (i, label) in self.labels.iter().enumerate() {
            let selected = self.selected.contains(i);
            let change = self.change.clone();
            let selection = self.selected.clone();
            let minimum = self.minimum;
            let mut item = pressable(i, role, label.clone(), !enabled(&i), move |_, w, cx| {
                if matches!(&*selection, Selection::Multiple(values) if values.contains(&i) && values.len()<=minimum)
                {
                    return;
                }
                change(selection.choosing(i), w, cx);
            });
            item = match role {
                Role::RadioButton | Role::CheckBox | Role::Switch | Role::Button => item
                    .aria_toggled(if selected {
                        Toggled::True
                    } else {
                        Toggled::False
                    }),
                _ => item.aria_selected(selected),
            };
            if let Some(handle) = &handles[i] {
                let all = handles.clone();
                let change = self.change.clone();
                let single = matches!(*self.selected, Selection::Single(_));
                item = item.track_focus(handle).on_key_down(move |e, w, cx| {
                    if e.keystroke.modifiers.modified() {
                        return;
                    }
                    let n = all.len();
                    let key = match (
                        w.system_preferences().right_to_left,
                        e.keystroke.key.as_str(),
                    ) {
                        (true, "left") => "right",
                        (true, "right") => "left",
                        (_, key) => key,
                    };
                    if !matches!(key, "right" | "left" | "up" | "down" | "home" | "end") {
                        return;
                    }
                    let index = (0..n)
                        .map(|offset| match key {
                            "right" | "down" => (i + offset + 1) % n,
                            "left" | "up" => (i + n - 1 - offset) % n,
                            "home" => offset,
                            "end" => n - 1 - offset,
                            _ => n,
                        })
                        .find(|j| *j < n && all[*j].is_some());
                    if let Some(j) = index
                        && let Some(target) = &all[j]
                    {
                        w.prevent_default();
                        cx.stop_propagation();
                        target.focus(w, cx);
                        if single && i != j {
                            change(Selection::Single(Some(j)), w, cx);
                        }
                    }
                });
            }
            group = group.child(render(i, label, selected, item, window, cx));
        }
        group
    }
}

/// Long press recognizer for a relatively positioned parent. Child controls
/// get first refusal and a recognized press consumes the following tap.
pub fn long_press_region(action: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    crate::canvas(
        |bounds, w, _| w.insert_hitbox(bounds, crate::HitboxBehavior::Normal),
        move |bounds, hit, w, _| {
            w.on_mouse_event(move |event: &crate::LongPressEvent, phase, w, cx| {
                if phase.bubble()
                    && event.phase == crate::TouchPhase::Started
                    && !w.default_prevented()
                    && bounds.contains(&event.start_position)
                    && hit.is_hovered(w)
                {
                    w.prevent_default();
                    cx.stop_propagation();
                    action(w, cx);
                }
            })
        },
    )
    .absolute()
    .size_full()
}

//! Typed values scoped to a subtree, including deferred descendants.
use crate::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};
use std::{any::Any, rc::Rc};

trait Value {
    fn value(&self) -> &dyn Any;
    fn equals(&self, other: &dyn Any) -> bool;
}
impl<T: PartialEq + 'static> Value for T {
    fn value(&self) -> &dyn Any {
        self
    }
    fn equals(&self, other: &dyn Any) -> bool {
        other.downcast_ref() == Some(self)
    }
}

#[derive(Clone)]
pub(crate) struct Inherited {
    value: Rc<dyn Value>,
    // Propagate this flag through nested scopes and deferred draws. Hit testing
    // and event registration only need to inspect the top of the stack.
    inert: bool,
    local_only: bool,
}
impl PartialEq for Inherited {
    fn eq(&self, other: &Self) -> bool {
        self.inert == other.inert
            && self.local_only == other.local_only
            && (Rc::ptr_eq(&self.value, &other.value) || self.value.equals(other.value.value()))
    }
}
/// The scoped values visible where an event or presentation was created.
/// This captures local overrides only. Window preferences remain live.
#[derive(Clone, Default)]
pub struct ScopeSnapshot(Vec<Inherited>);
impl ScopeSnapshot {
    /// Apply the captured overrides to an independent subtree.
    pub fn wrap(&self, child: impl IntoElement) -> AnyElement {
        self.0
            .iter()
            .rev()
            .fold(child.into_any_element(), |child, value| {
                Scope {
                    value: value.clone(),
                    child,
                }
                .into_any_element()
            })
    }
    /// Run an event callback with its original inherited values.
    pub fn run<R>(&self, w: &mut Window, f: impl FnOnce(&mut Window) -> R) -> R {
        if self.0.is_empty() && w.inherited.is_empty() {
            return f(w);
        }
        let original = std::mem::replace(&mut w.inherited, self.0.clone());
        let mut guard = scopeguard::guard(w, |w| w.inherited = original);
        f(&mut guard)
    }
}
impl Window {
    /// Capture the local overrides for a later callback or presentation.
    pub fn capture_scope(&self) -> ScopeSnapshot {
        ScopeSnapshot(
            self.inherited
                .iter()
                .filter(|item| !item.local_only)
                .cloned()
                .collect(),
        )
    }
    /// Find all overrides of this type, from the outermost to the nearest.
    pub fn inherited_values<T: 'static>(&self) -> impl Iterator<Item = &T> {
        self.inherited
            .iter()
            .filter_map(|e| e.value.value().downcast_ref())
    }
    /// Nearest value of this type in the subtree currently being drawn.
    pub fn inherited<T: 'static>(&self) -> Option<&T> {
        self.inherited
            .iter()
            .rev()
            .find_map(|entry| entry.value.value().downcast_ref())
    }
    pub(crate) fn is_inert(&self) -> bool {
        self.inherited.last().is_some_and(|entry| entry.inert)
    }
    fn with_inherited<R>(&mut self, v: &Inherited, f: impl FnOnce(&mut Self) -> R) -> R {
        let mut entry = v.clone();
        entry.inert |= self.is_inert();
        self.inherited.push(entry);
        let result = f(self);
        self.inherited.pop();
        result
    }
}

/// Provide a value without introducing an extra layout or accessibility node.
pub fn scope<T: PartialEq + 'static>(value: T, child: impl IntoElement) -> Scope {
    Scope {
        value: Inherited {
            value: Rc::new(value),
            inert: false,
            local_only: false,
        },
        child: child.into_any_element(),
    }
}

/// Keep drawing a subtree while excluding it from pointer input, keyboard
/// focus and accessibility. Useful for fading out dismissible controls.
pub fn inert(child: impl IntoElement) -> Scope {
    #[derive(PartialEq)]
    struct Inert;
    let mut result = scope(Inert, child);
    result.value.inert = true;
    result
}

/// Transparent element created by [scope] or [inert].
pub struct Scope {
    value: Inherited,
    child: AnyElement,
}
impl Scope {
    /// Prevent frame-local collectors from being retained by callbacks and popups.
    pub(crate) fn local(mut self) -> Self {
        self.value.local_only = true;
        self
    }
}
impl Element for Scope {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (
            w.with_inherited(&self.value, |w| self.child.request_layout(w, cx)),
            (),
        )
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        w.with_inherited(&self.value, |w| self.child.prepaint(w, cx));
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        w.with_inherited(&self.value, |w| self.child.paint(w, cx));
    }
}

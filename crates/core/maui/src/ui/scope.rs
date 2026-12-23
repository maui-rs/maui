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
pub(crate) struct Inherited(Rc<dyn Value>);
impl PartialEq for Inherited {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0) || self.0.equals(other.0.value())
    }
}
impl Window {
    /// Nearest value of this type in the subtree currently being drawn.
    pub fn inherited<T: 'static>(&self) -> Option<&T> {
        self.inherited
            .iter()
            .rev()
            .find_map(|entry| entry.0.value().downcast_ref())
    }
    fn with_inherited<R>(&mut self, v: &Inherited, f: impl FnOnce(&mut Self) -> R) -> R {
        self.inherited.push(v.clone());
        let result = f(self);
        self.inherited.pop();
        result
    }
}

/// Provide a value without introducing an extra layout or accessibility node.
pub fn scope<T: PartialEq + 'static>(value: T, child: impl IntoElement) -> Scope {
    Scope {
        value: Inherited(Rc::new(value)),
        child: child.into_any_element(),
    }
}
/// Transparent element created by [scope].
pub struct Scope {
    value: Inherited,
    child: AnyElement,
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

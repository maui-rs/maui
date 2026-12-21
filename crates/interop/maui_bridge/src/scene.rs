//! Retained UI state shared by the CPU-only host and the MAUI renderer.
use maui_foundation::SharedString;
use maui_protocol::{Batch, DecodeError, NodeId, NodeKind, Operation, RequestId, WindowId};
use std::{collections::HashMap, num::NonZeroU32, sync::Arc};

const MAX_NODES: usize = 65_536;
const MAX_DEPTH: usize = 64;
const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;
const MAX_COMMANDS: usize = 262_144;

#[derive(Debug, PartialEq, Eq)]
pub enum SceneError {
    Decode(DecodeError),
    WrongWindow,
    RevisionConflict,
    InvalidNode,
    InvalidTree,
    WrongKind,
    Unbound,
    Limit,
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Activation {
    pub node: NodeId,
    pub binding: NonZeroU32,
    pub revision: u64,
    pub request: RequestId,
}

#[derive(Clone)]
struct Node {
    id: NodeId,
    kind: NodeKind,
    parent: Option<NodeId>,
    children: Arc<Vec<NodeId>>,
    width: Option<f32>,
    height: Option<f32>,
    background: Option<u32>,
    text: SharedString,
    binding: Option<NonZeroU32>,
    listeners: [Option<NonZeroU32>; 4],
}

#[derive(Clone)]
enum Slot {
    Live(Node),
    // Generation 4096 permanently retires the slot instead of reviving stale IDs.
    Free(u16),
}

pub struct Scene {
    window: WindowId,
    revision: u64,
    request: Option<RequestId>,
    slots: HashMap<u32, Slot>,
    staging: HashMap<u32, Slot>,
    root: Option<NodeId>,
    live: usize,
    text_bytes: usize,
}

impl Scene {
    pub fn new(window: WindowId) -> Self {
        Self {
            window,
            revision: 0,
            request: None,
            slots: HashMap::new(),
            staging: HashMap::new(),
            root: None,
            live: 0,
            text_bytes: 0,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    fn node(&self, id: NodeId) -> Result<&Node, SceneError> {
        match self.slots.get(&id.slot()) {
            Some(Slot::Live(node)) if node.id == id => Ok(node),
            _ => Err(SceneError::InvalidNode),
        }
    }

    pub fn text(&self, id: NodeId) -> Result<&str, SceneError> {
        let node = self.node(id)?;
        if node.kind.is_container() {
            return Err(SceneError::WrongKind);
        }
        Ok(&node.text)
    }

    pub fn listener(&self, id: NodeId, kind: u8) -> Option<Activation> {
        let binding = (*self
            .node(id)
            .ok()?
            .listeners
            .get(kind.checked_sub(5)? as usize)?)?;
        Some(Activation {
            node: id,
            binding,
            revision: self.revision,
            request: self.request?,
        })
    }

    pub fn activation(&self, id: NodeId) -> Result<Activation, SceneError> {
        let node = self.node(id)?;
        if node.kind != NodeKind::Button {
            return Err(SceneError::WrongKind);
        }
        Ok(Activation {
            node: id,
            binding: node.binding.ok_or(SceneError::Unbound)?,
            revision: self.revision,
            request: self.request.ok_or(SceneError::Unbound)?,
        })
    }

    /// Commit an edit only while the displayed input and binding still match.
    pub fn edit(
        &mut self,
        id: NodeId,
        binding: NonZeroU32,
        previous: &str,
        text: String,
    ) -> Result<Activation, SceneError> {
        let Some(Slot::Live(node)) = self.slots.get_mut(&id.slot()) else {
            return Err(SceneError::InvalidNode);
        };
        if node.id != id {
            return Err(SceneError::InvalidNode);
        }
        if node.kind != NodeKind::Input {
            return Err(SceneError::WrongKind);
        }
        if node.binding != Some(binding) {
            return Err(SceneError::Unbound);
        }
        if &*node.text != previous {
            return Err(SceneError::RevisionConflict);
        }
        let remaining = self.text_bytes - node.text.len();
        if text.len() > MAX_TEXT_BYTES - remaining {
            return Err(SceneError::Limit);
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or(SceneError::RevisionConflict)?;
        let request = self.request.ok_or(SceneError::Unbound)?;
        self.text_bytes = remaining + text.len();
        node.text = text.into();
        self.revision = revision;
        Ok(Activation {
            node: id,
            binding,
            revision,
            request,
        })
    }

    /// Stage just the edited slots. No partially applied update can reach the view.
    pub fn submit(&mut self, batch: &Batch<'_>) -> Result<u64, SceneError> {
        if self.window != batch.window {
            return Err(SceneError::WrongWindow);
        }
        if self.revision != batch.base_revision {
            return Err(SceneError::RevisionConflict);
        }
        let revision = self.revision.checked_add(1).ok_or(SceneError::Limit)?;
        match batch.commands().len() {
            0 => return Err(SceneError::Empty),
            n if n > MAX_COMMANDS => return Err(SceneError::Limit),
            _ => {}
        }
        let mut edit = Edit {
            original: &self.slots,
            changed: &mut self.staging,
            root: self.root,
            live: self.live,
            text_bytes: self.text_bytes,
            copied: 0,
            structural: false,
        };
        if let Err(error) = edit.prepare(batch) {
            self.staging.clear();
            return Err(error);
        }
        self.root = edit.root;
        self.live = edit.live;
        self.text_bytes = edit.text_bytes;
        // Drain small batches into the scene and reuse the allocation next time.
        // A large initial tree must not make subsequent one-node drains linear.
        if self.staging.capacity() > 1024 {
            self.slots.extend(std::mem::take(&mut self.staging));
        } else {
            self.slots.extend(self.staging.drain());
        }
        self.request = Some(batch.request);
        self.revision = revision;
        Ok(revision)
    }
}

struct Edit<'a> {
    original: &'a HashMap<u32, Slot>,
    changed: &'a mut HashMap<u32, Slot>,
    root: Option<NodeId>,
    live: usize,
    text_bytes: usize,
    copied: usize,
    structural: bool,
}

impl Edit<'_> {
    fn prepare(&mut self, batch: &Batch<'_>) -> Result<(), SceneError> {
        for command in batch.commands() {
            let cmd = command.map_err(SceneError::Decode)?;
            self.apply(cmd.node, cmd.operation)?;
        }
        if self.structural {
            self.check_tree()?;
        }
        Ok(())
    }

    fn slot(&self, id: NodeId) -> Option<&Slot> {
        self.changed
            .get(&id.slot())
            .or_else(|| self.original.get(&id.slot()))
    }

    fn read(&self, id: NodeId) -> Result<&Node, SceneError> {
        match self.slot(id) {
            Some(Slot::Live(node)) if node.id == id => Ok(node),
            _ => Err(SceneError::InvalidNode),
        }
    }

    fn write(&mut self, id: NodeId) -> Result<&mut Node, SceneError> {
        use std::collections::hash_map::Entry;
        let slot = match self.changed.entry(id.slot()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(
                self.original
                    .get(&id.slot())
                    .ok_or(SceneError::InvalidNode)?
                    .clone(),
            ),
        };
        match slot {
            Slot::Live(node) if node.id == id => Ok(node),
            _ => Err(SceneError::InvalidNode),
        }
    }

    fn apply(&mut self, id: NodeId, operation: Operation<'_>) -> Result<(), SceneError> {
        use SceneError::*;
        match operation {
            Operation::Create(kind) => {
                let generation = match self.slot(id) {
                    Some(Slot::Live(_)) => return Err(InvalidNode),
                    Some(Slot::Free(g)) => *g,
                    None => 0,
                };
                if generation != id.generation() {
                    return Err(InvalidNode);
                }
                if self.live >= MAX_NODES {
                    return Err(Limit);
                }
                self.changed.insert(
                    id.slot(),
                    Slot::Live(Node {
                        id,
                        kind,
                        parent: None,
                        children: Arc::default(),
                        width: None,
                        height: None,
                        background: None,
                        text: SharedString::default(),
                        binding: None,
                        listeners: [None; 4],
                    }),
                );
                self.live += 1;
                self.structural = true;
            }
            Operation::SetRoot => {
                if self.read(id)?.parent.is_some() {
                    return Err(InvalidTree);
                }
                self.root = Some(id);
                self.structural = true;
            }
            Operation::AppendChild(child) => {
                if !self.read(id)?.kind.is_container() {
                    return Err(WrongKind);
                }
                if self.read(child)?.parent.is_some() {
                    return Err(InvalidTree);
                }
                let mut ancestor = Some(id);
                let mut depth = 1;
                while let Some(parent) = ancestor {
                    if parent == child {
                        return Err(InvalidTree);
                    }
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return Err(Limit);
                    }
                    ancestor = self.read(parent)?.parent;
                }
                self.write(child)?.parent = Some(id);
                Arc::make_mut(&mut self.write(id)?.children).push(child);
                self.structural = true;
            }
            Operation::RemoveSubtree => {
                if let Some(parent) = self.read(id)?.parent {
                    Arc::make_mut(&mut self.write(parent)?.children).retain(|c| *c != id);
                }
                let mut work = vec![id];
                while let Some(node) = work.pop() {
                    let current = self.read(node)?;
                    work.extend_from_slice(&current.children);
                    self.text_bytes -= current.text.len();
                    self.changed
                        .insert(node.slot(), Slot::Free(node.generation() + 1));
                    if self.root == Some(node) {
                        self.root = None;
                    }
                    self.live -= 1;
                }
                self.structural = true;
            }
            Operation::SetWidth(w) => self.write(id)?.width = Some(w),
            Operation::SetHeight(h) => self.write(id)?.height = Some(h),
            Operation::SetBackground(color) => self.write(id)?.background = Some(color),
            Operation::SetText(text) => {
                let node = self.read(id)?;
                if node.kind.is_container() {
                    return Err(WrongKind);
                }
                self.text_bytes -= node.text.len();
                if text.len() > MAX_TEXT_BYTES - self.text_bytes
                    || text.len() > MAX_TEXT_BYTES - self.copied
                {
                    return Err(Limit);
                }
                self.text_bytes += text.len();
                self.copied += text.len();
                self.write(id)?.text = text.into();
            }
            Operation::SetListener(kind, binding) => {
                let index = kind.checked_sub(5).ok_or(WrongKind)?;
                *self
                    .write(id)?
                    .listeners
                    .get_mut(index as usize)
                    .ok_or(WrongKind)? = binding;
            }
            Operation::BindChange(_) | Operation::UnbindChange => {
                let node = self.write(id)?;
                if node.kind != NodeKind::Input {
                    return Err(WrongKind);
                }
                node.binding = if let Operation::BindChange(binding) = operation {
                    Some(binding)
                } else {
                    None
                };
            }
            Operation::BindActivate(_) | Operation::UnbindActivate => {
                let node = self.write(id)?;
                if node.kind != NodeKind::Button {
                    return Err(WrongKind);
                }
                node.binding = if let Operation::BindActivate(binding) = operation {
                    Some(binding)
                } else {
                    None
                };
            }
        }
        Ok(())
    }

    // Appends prohibit cycles and multiple parents. Verify reachability and
    // depth only after structural edits, never for text or style updates.
    fn check_tree(&self) -> Result<(), SceneError> {
        let mut reached = 0;
        if let Some(root) = self.root {
            if self.read(root)?.parent.is_some() {
                return Err(SceneError::InvalidTree);
            }
            let mut work = vec![(root, 1)];
            while let Some((id, depth)) = work.pop() {
                if depth > MAX_DEPTH {
                    return Err(SceneError::Limit);
                }
                reached += 1;
                work.extend(
                    self.read(id)?
                        .children
                        .iter()
                        .map(|child| (*child, depth + 1)),
                );
            }
        }
        if reached != self.live {
            return Err(SceneError::InvalidTree);
        }
        Ok(())
    }
}

#[cfg(feature = "view")]
pub enum Interaction<'a> {
    Focus(bool),
    KeyDown(&'a maui::KeyDownEvent),
    KeyUp(&'a maui::KeyUpEvent),
    Pinch(&'a maui::PinchEvent),
}

#[cfg(feature = "view")]
impl Interaction<'_> {
    pub fn kind(&self) -> u8 {
        match self {
            Self::Focus(_) => 5,
            Self::KeyDown(_) => 6,
            Self::KeyUp(_) => 7,
            Self::Pinch(_) => 8,
        }
    }
}

#[cfg(feature = "view")]
#[derive(Clone)]
pub struct ViewHandlers {
    pub activate: std::rc::Rc<dyn Fn(Activation)>,
    pub edit: ChangeHandler,
    pub interact: std::rc::Rc<dyn Fn(Activation, Interaction<'_>)>,
    /// Reacquire the scene only while materializing visible list rows.
    pub read: std::rc::Rc<dyn Fn(&mut dyn FnMut(&Scene))>,
}

#[cfg(feature = "view")]
impl Scene {
    /// Build elements from the last committed revision.
    pub fn element(&self, host: ViewHandlers) -> maui::AnyElement {
        use maui::IntoElement;
        self.root
            .map(|root| self.render_node(root, &host))
            .unwrap_or_else(|| maui::div().into_any_element())
    }

    fn render_node(&self, id: NodeId, host: &ViewHandlers) -> maui::AnyElement {
        use maui::IntoElement;
        let content = self.render_content(id, host);
        if let Ok(node) = self.node(id)
            && node.listeners.iter().any(Option::is_some)
        {
            let listeners = std::array::from_fn(|i| self.listener(id, i as u8 + 5));
            InteractionTarget {
                id,
                content,
                listeners,
                send: host.interact.clone(),
                width: node.width,
                height: node.height,
            }
            .into_any_element()
        } else {
            content
        }
    }

    fn render_content(&self, id: NodeId, host: &ViewHandlers) -> maui::AnyElement {
        use maui::{
            InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
            div, px, rgba,
        };
        let Ok(node) = self.node(id) else {
            return div().into_any_element();
        };
        let mut el = div();
        if let Some(w) = node.width {
            el = el.w(px(w));
        }
        if let Some(h) = node.height {
            el = el.h(px(h));
        }
        if let Some(color) = node.background {
            el = el.bg(rgba(color));
        }
        match node.kind {
            NodeKind::List => {
                let children = node.children.clone();
                let host = host.clone();
                let revision = self.revision;
                let list = maui::uniform_list(
                    ("virtual-list", id.get() as usize),
                    children.len(),
                    move |range, window, _| {
                        let mut rows = Vec::with_capacity(range.len());
                        (host.read)(&mut |scene| {
                            if scene.revision != revision {
                                window.refresh();
                                return;
                            }
                            rows.extend(
                                range.clone().map(|i| scene.render_node(children[i], &host)),
                            );
                        });
                        // The source can be replaced between layout and prepaint.
                        rows.resize_with(range.len(), || div().into_any_element());
                        rows
                    },
                )
                .size_full();
                el.child(list).into_any_element()
            }
            NodeKind::Column | NodeKind::Row | NodeKind::Scroll => {
                let container = if node.kind == NodeKind::Row {
                    el.flex().flex_row()
                } else {
                    el.flex().flex_col()
                };
                let container = container.children(
                    node.children
                        .iter()
                        .map(|child| self.render_node(*child, host)),
                );
                if node.kind == NodeKind::Scroll {
                    container
                        .id(("scroll", id.get() as usize))
                        .overflow_y_scroll()
                        .into_any_element()
                } else {
                    container.into_any_element()
                }
            }
            NodeKind::Image => el
                .child(maui::img(node.text.clone()).size_full())
                .into_any_element(),
            NodeKind::Input => {
                if let Some(binding) = node.binding {
                    el.child(InputField {
                        id,
                        binding,
                        text: node.text.to_string(),
                        edit: host.edit.clone(),
                    })
                    .into_any_element()
                } else {
                    el.child(node.text.clone()).into_any_element()
                }
            }
            NodeKind::Text => el.child(node.text.clone()).into_any_element(),
            NodeKind::Button => {
                let button = el
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(node.text.clone())
                    .id(("maui_button", id.get() as usize))
                    .role(maui::Role::Button)
                    .aria_label(node.text.clone());
                if let Ok(event) = self.activation(id) {
                    let send = host.activate.clone();
                    button
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .on_click(move |_, _, _| send(event))
                        .into_any_element()
                } else {
                    button.into_any_element()
                }
            }
        }
    }
}

#[cfg(feature = "view")]
type ChangeHandler = std::rc::Rc<dyn Fn(NodeId, NonZeroU32, &str, String) -> bool>;

#[cfg(feature = "view")]
#[derive(maui::IntoElement)]
struct InputField {
    id: NodeId,
    binding: NonZeroU32,
    text: String,
    edit: ChangeHandler,
}

#[cfg(feature = "view")]
impl maui::RenderOnce for InputField {
    fn render(self, window: &mut maui::Window, cx: &mut maui::App) -> impl maui::IntoElement {
        let previous = std::cell::RefCell::new(self.text.clone());
        maui::ui::input(
            ("input", self.id.get() as usize),
            self.text,
            String::new(),
            move |text, _| {
                let ok = (self.edit)(self.id, self.binding, &previous.borrow(), text.clone());
                if ok {
                    previous.replace(text);
                }
            },
            window,
            cx,
        )
    }
}

#[cfg(feature = "view")]
#[derive(maui::IntoElement)]
struct InteractionTarget {
    id: NodeId,
    content: maui::AnyElement,
    width: Option<f32>,
    height: Option<f32>,
    listeners: [Option<Activation>; 4],
    send: std::rc::Rc<dyn Fn(Activation, Interaction<'_>)>,
}

#[cfg(feature = "view")]
impl maui::RenderOnce for InteractionTarget {
    fn render(self, window: &mut maui::Window, cx: &mut maui::App) -> impl maui::IntoElement {
        use maui::{div, prelude::*};
        let id = self.id.get() as usize;
        let mut wrapper = div().id(("listener", id)).child(self.content);
        if let Some(width) = self.width {
            wrapper = wrapper.w(maui::px(width));
        }
        if let Some(height) = self.height {
            wrapper = wrapper.h(maui::px(height));
        }
        let [focus, down, up, pinch] = self.listeners;
        if let Some(event) = focus {
            let send = self.send.clone();
            let state = window.use_keyed_state(("focus", id), cx, |_, cx| {
                (cx.focus_handle(), std::cell::Cell::new(false))
            });
            let (handle, last) = state.read(cx);
            let focused = handle.contains_focused(window, cx);
            if last.replace(focused) != focused {
                send(event, Interaction::Focus(focused))
            }
            wrapper = wrapper.track_focus(handle);
        }
        if let Some(listener) = down {
            let send = self.send.clone();
            wrapper = wrapper.on_key_down(move |e, _, _| send(listener, Interaction::KeyDown(e)));
        }
        if let Some(listener) = up {
            let send = self.send.clone();
            wrapper = wrapper.on_key_up(move |e, _, _| send(listener, Interaction::KeyUp(e)));
        }
        if let Some(listener) = pinch {
            let send = self.send;
            wrapper = wrapper.on_pinch(move |e, _, _| send(listener, Interaction::Pinch(e)));
        }
        wrapper
    }
}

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
        if node.kind == NodeKind::Column {
            return Err(SceneError::WrongKind);
        }
        Ok(&node.text)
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
                if self.read(id)?.kind != NodeKind::Column {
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
                if node.kind == NodeKind::Column {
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
impl Scene {
    /// Build MAUI elements from the last committed revision. The activation
    /// callback receives the binding from the exact frame that was clicked.
    pub fn element(&self, activate: impl Fn(Activation) + Clone + 'static) -> maui::AnyElement {
        use maui::IntoElement;
        self.root
            .map(|root| self.render_node(root, &activate))
            .unwrap_or_else(|| maui::div().into_any_element())
    }

    fn render_node(
        &self,
        id: NodeId,
        activate: &(impl Fn(Activation) + Clone + 'static),
    ) -> maui::AnyElement {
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
            NodeKind::Column => el
                .flex()
                .flex_col()
                .children(
                    node.children
                        .iter()
                        .map(|child| self.render_node(*child, activate)),
                )
                .into_any_element(),
            NodeKind::Text => el.child(node.text.clone()).into_any_element(),
            NodeKind::Button => {
                let button = el
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(node.text.clone())
                    .id(("maui_button", id.get() as usize));
                if let Ok(event) = self.activation(id) {
                    let send = activate.clone();
                    button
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

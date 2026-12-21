//! Native hosts without a dedicated AccessKit adapter consume the same full
//! frame as desktop. Coordinates here are logical, IDs are opaque to JavaScript.
use super::A11yCallbacks;
use accesskit::{Action, ActionRequest, NodeId, Role, TreeUpdate};

#[doc(hidden)]
#[derive(serde::Serialize, Debug, PartialEq)]
pub struct SemanticNode {
    pub id: String,
    pub parent: Option<String>,
    pub actions: Vec<&'static str>,
    pub checked: Option<bool>,
    pub selected: Option<bool>,
    pub password: bool,
    pub range: Option<[f64; 3]>,
    #[serde(skip)]
    text_run: Option<NodeId>,
    pub role: &'static str,
    pub label: String,
    pub value: String,
    pub click: bool,
    pub focus: bool,
    pub focused: bool,
    pub disabled: bool,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

const HOST_ACTIONS: &[(&str, Action)] = &[
    ("increment", Action::Increment),
    ("decrement", Action::Decrement),
    ("down", Action::ScrollDown),
    ("up", Action::ScrollUp),
    ("left", Action::ScrollLeft),
    ("right", Action::ScrollRight),
    ("setValue", Action::SetValue),
    ("select", Action::SetTextSelection),
];

#[doc(hidden)]
#[derive(Default)]
pub struct HostSemantics {
    callbacks: Option<A11yCallbacks>,
    nodes: Vec<SemanticNode>,
    active: bool,
    dirty: bool,
}
impl HostSemantics {
    pub fn init(&mut self, callbacks: A11yCallbacks, active: bool) {
        self.callbacks = Some(callbacks);
        self.active = false;
        self.activate(active);
    }
    pub fn activate(&mut self, active: bool) {
        let Some(callbacks) = &self.callbacks else {
            return;
        };
        if self.active == active {
            return;
        }
        self.active = active;
        if active {
            (callbacks.activation)();
        } else {
            (callbacks.deactivation)();
            self.nodes.clear();
            self.dirty = true;
        }
    }
    pub fn update(&mut self, tree: TreeUpdate, scale: f32) -> bool {
        if !self.active {
            return false;
        }
        let scale = f64::from(scale.max(f32::EPSILON));
        let mut nodes = Vec::new();
        let Some(info) = tree.tree else { return false };
        let mut remaining: std::collections::HashMap<_, _> = tree.nodes.into_iter().collect();
        let mut stack = vec![(info.root, None::<NodeId>)];
        while let Some((id, parent)) = stack.pop() {
            let Some(node) = remaining.remove(&id) else {
                continue;
            };
            if node.is_hidden() {
                continue;
            }
            let bounds = node.bounds().filter(|b| b.x1 > b.x0 && b.y1 > b.y0);
            let click = node.supports_action(Action::Click);
            let focus = node.supports_action(Action::Focus);
            let label = node.label().unwrap_or_default();
            let value = if node.role() == Role::PasswordInput {
                ""
            } else {
                node.value().unwrap_or_default()
            };
            let actions: Vec<_> = HOST_ACTIONS
                .iter()
                .filter_map(|(name, action)| node.supports_action(*action).then_some(*name))
                .collect();
            let visible = bounds.is_some()
                && (!label.is_empty()
                    || !value.is_empty()
                    || click
                    || focus
                    || !actions.is_empty()
                    || matches!(
                        node.role(),
                        Role::List | Role::ListItem | Role::ScrollView | Role::Slider
                    ));
            if node.role() != Role::PasswordInput {
                let ancestor = if visible { Some(id) } else { parent };
                stack.extend(node.children().iter().rev().map(|child| (*child, ancestor)));
            }
            let Some(b) = bounds.filter(|_| visible) else {
                continue;
            };
            let text_run = node
                .children()
                .iter()
                .copied()
                .find(|id| remaining.get(id).is_some_and(|n| n.role() == Role::TextRun));
            let role = match node.role() {
                Role::Button => "button",
                Role::Link => "link",
                Role::CheckBox => "checkbox",
                Role::RadioButton => "radio",
                Role::Switch => "switch",
                Role::Slider => "slider",
                Role::TextInput | Role::PasswordInput | Role::MultilineTextInput => "textbox",
                Role::Image => "img",
                Role::Heading => "heading",
                Role::ScrollView => "region",
                Role::SpinButton => "spinbutton",
                Role::List => "list",
                Role::ListItem => "listitem",
                _ if click => "button",
                _ => "group",
            };
            nodes.push(SemanticNode {
                id: id.0.to_string(),
                parent: parent.map(|p| p.0.to_string()),
                password: node.role() == Role::PasswordInput,
                checked: node.toggled().map(|v| v == accesskit::Toggled::True),
                selected: node.is_selected(),
                range: node
                    .numeric_value()
                    .and_then(|v| Some([node.min_numeric_value()?, v, node.max_numeric_value()?])),
                actions,
                text_run,
                role,
                label: label.into(),
                value: value.into(),
                click,
                focus,
                focused: id == tree.focus,
                disabled: node.is_disabled(),
                x: b.x0 / scale,
                y: b.y0 / scale,
                width: (b.x1 - b.x0) / scale,
                height: (b.y1 - b.y0) / scale,
            });
        }
        if self.nodes == nodes {
            return false;
        }
        self.nodes = nodes;
        self.dirty = true;
        true
    }
    pub fn changed(&mut self) -> Option<&[SemanticNode]> {
        std::mem::take(&mut self.dirty).then_some(&self.nodes)
    }
    pub fn perform(&self, id: &str, focus: bool) -> bool {
        self.dispatch(id, if focus { "focus" } else { "click" }, None, None)
    }

    /// Resolve actions against the current frame, never against stale native peers.
    pub fn dispatch(
        &self,
        id: &str,
        name: &str,
        value: Option<&str>,
        selection: Option<[usize; 2]>,
    ) -> bool {
        use accesskit::{ActionData, TextPosition, TextSelection};
        let Some(callbacks) = &self.callbacks else {
            return false;
        };
        let Some(node) = self.nodes.iter().find(|n| n.id == id && !n.disabled) else {
            return false;
        };
        let Ok(node_id) = id.parse() else {
            return false;
        };
        let action = match name {
            "click" if node.click => Action::Click,
            "focus" | "click" if node.focus => Action::Focus,
            _ if node.actions.contains(&name) => {
                let Some((_, action)) = HOST_ACTIONS.iter().find(|(key, _)| *key == name) else {
                    return false;
                };
                *action
            }
            _ => return false,
        };
        let data = match action {
            Action::SetValue => {
                let Some(value) = value else { return false };
                if node.range.is_some() {
                    let Some(v) = value.parse::<f64>().ok().filter(|v| v.is_finite()) else {
                        return false;
                    };
                    Some(ActionData::NumericValue(v))
                } else {
                    Some(ActionData::Value(value.into()))
                }
            }
            Action::SetTextSelection => {
                let (Some([a, b]), Some(run)) = (selection, node.text_run) else {
                    return false;
                };
                // Native text offsets are UTF-16. The synthetic text run uses Unicode scalars.
                let at = |units: usize| {
                    let mut used = 0;
                    let mut index = 0;
                    for ch in node.value.chars() {
                        if used >= units {
                            break;
                        }
                        used += ch.len_utf16();
                        index += 1;
                    }
                    (used == units).then_some(TextPosition {
                        node: run,
                        character_index: index,
                    })
                };
                let (Some(anchor), Some(focus)) = (at(a), at(b)) else {
                    return false;
                };
                Some(ActionData::SetTextSelection(TextSelection {
                    anchor,
                    focus,
                }))
            }
            _ => None,
        };
        (callbacks.action)(ActionRequest {
            target_tree: accesskit::TreeId::ROOT,
            target_node: NodeId(node_id),
            action,
            data,
        });
        true
    }
}

#[test]
fn semantic_actions_are_scoped_to_the_current_frame() {
    use accesskit::*;
    let mut adapter = HostSemantics::default();
    let (tx, rx) = std::sync::mpsc::channel();
    adapter.init(
        A11yCallbacks {
            activation: Box::new(|| None),
            action: Box::new(move |a| tx.send(a).unwrap()),
            deactivation: Box::new(|| {}),
        },
        true,
    );
    let id = NodeId(u64::MAX);
    let mut node = Node::new(Role::PasswordInput);
    node.set_value("private");
    node.set_bounds(Rect::new(2., 2., 24., 24.));
    node.add_action(Action::Focus);
    assert!(adapter.update(
        TreeUpdate {
            tree_id: TreeId::ROOT,
            nodes: vec![(id, node)],
            tree: Some(TreeInfo::new(id)),
            focus: id
        },
        2.
    ));
    let field = &adapter.changed().unwrap()[0];
    assert_eq!(field.value, "");
    assert_eq!(field.x, 1.);
    assert!(adapter.perform(&id.0.to_string(), true));
    assert_eq!(rx.recv().unwrap().action, Action::Focus);
    adapter.activate(false);
    assert!(!adapter.perform(&id.0.to_string(), true));
}

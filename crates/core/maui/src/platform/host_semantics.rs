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
    pub mixed: bool,
    pub expanded: Option<bool>,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub invalid: bool,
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
    pub read_only: bool,
    pub multiline: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orientation: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<&'static str>,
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
                Role::Meter => "meter",
                Role::ProgressIndicator => "progressbar",
                Role::Tab => "tab",
                Role::TabList => "tablist",
                Role::Menu => "menu",
                Role::MenuItem => "menuitem",
                Role::MenuItemCheckBox => "menuitemcheckbox",
                Role::MenuItemRadio => "menuitemradio",
                Role::Table => "table",
                Role::Grid => "grid",
                Role::Row => "row",
                Role::ColumnHeader => "columnheader",
                Role::RowHeader => "rowheader",
                Role::Cell => "cell",
                Role::GridCell => "gridcell",
                Role::Dialog => "dialog",
                Role::Form => "form",
                Role::Alert => "alert",
                Role::Tooltip => "tooltip",
                Role::Status => "status",
                Role::ComboBox => "combobox",
                Role::Toolbar => "toolbar",
                Role::ListBox => "listbox",
                Role::ListBoxOption => "option",
                Role::RadioGroup => "radiogroup",
                Role::Navigation => "navigation",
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
                mixed: node.toggled() == Some(accesskit::Toggled::Mixed),
                expanded: node.is_expanded(),
                invalid: node.invalid().is_some(),
                description: node.description().unwrap_or_default().into(),
                url: node.url().map(str::to_owned),
                selected: node.is_selected(),
                range: node
                    .numeric_value()
                    .and_then(|v| Some([node.min_numeric_value()?, v, node.max_numeric_value()?])),
                actions,
                text_run,
                role,
                label: label.into(),
                value: if value.is_empty() && node.role() != Role::PasswordInput {
                    node.numeric_value()
                        .map(|n| n.to_string())
                        .unwrap_or_default()
                } else {
                    value.into()
                },
                click,
                focus,
                focused: id == tree.focus,
                disabled: node.is_disabled(),
                read_only: node.is_read_only(),
                multiline: node.role() == Role::MultilineTextInput,
                orientation: node.orientation().map(|v| match v {
                    accesskit::Orientation::Horizontal => "horizontal",
                    accesskit::Orientation::Vertical => "vertical",
                }),
                sort: node.sort_direction().map(|v| match v {
                    accesskit::SortDirection::Ascending => "ascending",
                    accesskit::SortDirection::Descending => "descending",
                    accesskit::SortDirection::Other => "other",
                }),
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

#[test]
fn host_text_and_range_actions_follow_the_active_frame() {
    use accesskit::*;
    let (tx, rx) = std::sync::mpsc::channel();
    let mut adapter = HostSemantics::default();
    adapter.init(
        A11yCallbacks {
            activation: Box::new(|| None),
            action: Box::new(move |a| tx.send(a).unwrap()),
            deactivation: Box::new(|| {}),
        },
        true,
    );
    let frame = |invalid: bool| {
        let mut root = Node::new(Role::Group);
        root.set_children([NodeId(2), NodeId(4), NodeId(5)]);
        let mut field = Node::new(Role::TextInput);
        field.set_bounds(Rect::new(0., 0., 100., 50.));
        field.set_label("Name");
        field.set_value("a🌿b");
        field.set_children([NodeId(3)]);
        field.add_action(Action::SetTextSelection);
        if invalid {
            field.set_invalid(Invalid::True);
            field.set_description("Already used");
        } else {
            field.set_read_only();
        }
        let mut slider = Node::new(Role::Slider);
        slider.set_orientation(accesskit::Orientation::Vertical);
        slider.set_bounds(Rect::new(0., 50., 100., 100.));
        slider.set_min_numeric_value(0.);
        slider.set_numeric_value(3.);
        slider.set_max_numeric_value(10.);
        slider.add_action(Action::Increment);
        slider.add_action(Action::SetValue);
        let mut disabled = Node::new(Role::Button);
        disabled.set_bounds(Rect::new(0., 100., 100., 150.));
        disabled.add_action(Action::Click);
        disabled.set_disabled();
        TreeUpdate {
            tree_id: TreeId::ROOT,
            tree: Some(TreeInfo::new(NodeId(1))),
            nodes: vec![
                (NodeId(1), root),
                (NodeId(2), field),
                (NodeId(3), Node::new(Role::TextRun)),
                (NodeId(4), slider),
                (NodeId(5), disabled),
            ],
            focus: NodeId(2),
        }
    };
    assert!(adapter.update(frame(true), 2.));
    let nodes = adapter.changed().unwrap();
    assert!(nodes[0].invalid && nodes[0].focused);
    assert!(!nodes[0].read_only);
    assert_eq!(nodes[1].orientation, Some("vertical"));
    assert_eq!(nodes[0].description, "Already used");
    assert_eq!(nodes[1].range, Some([0., 3., 10.]));
    assert!(!adapter.perform("5", false));
    assert!(!adapter.dispatch("2", "select", None, Some([1, 2])));
    assert!(adapter.dispatch("2", "select", None, Some([1, 3])));
    let Some(ActionData::SetTextSelection(sel)) = rx.try_recv().unwrap().data else {
        panic!()
    };
    assert_eq!(
        (sel.anchor.character_index, sel.focus.character_index),
        (1, 2)
    );
    assert!(!adapter.dispatch("4", "setValue", Some("NaN"), None));
    assert!(adapter.dispatch("4", "increment", None, None));
    assert_eq!(rx.try_recv().unwrap().action, Action::Increment);
    assert!(!adapter.update(frame(true), 2.));
    assert!(adapter.changed().is_none());
    assert!(adapter.update(frame(false), 2.));
    let node = &adapter.changed().unwrap()[0];
    assert!(!node.invalid && node.description.is_empty());
    assert!(node.read_only);
}

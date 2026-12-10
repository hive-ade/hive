//! A plugin's views and status items (31.2h, `docs/spike/plugins.md` §5.4): what its code
//! renders, as `hive-plugins` passes it on ([`ViewItem`], the WIT's flat list: WIT has no
//! recursive types), and as the service checked, capped and nested it for the app
//! ([`TreeNode`], [`StatusItem`], [`ViewContent`]). The app draws them with Hive's own
//! components: never the plugin's HTML, styles or code (Q3).

use serde::{Deserialize, Serialize};

/// One node of a view, without its children (the WIT's `node`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewNode {
    /// A titled group of any nodes, its children.
    Section { title: String },
    /// A list of rows, its children (rows only).
    List,
    /// A row of a list, or on its own.
    Row(ViewRow),
    /// A table: its column headings, then its rows of cells (each at most as many as there are
    /// columns).
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    /// Plain text, never Markdown or HTML.
    Text { text: String },
    /// Markdown (#43's renderer, no raw HTML, no images loaded, `https` links only).
    Markdown { text: String },
    /// A button: a click calls the plugin's `on-action` with `action`.
    Button {
        label: String,
        action: String,
        style: ButtonStyle,
    },
    /// What a view with nothing to show says.
    Empty { message: String },
    /// Progress: `value` a percentage, `None` while it cannot say how far.
    Progress { label: String, value: Option<u8> },
}

/// A row: its label, what follows it, a name from Hive's icon set, a short badge, a state
/// colour's name, and its buttons.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ViewRow {
    pub label: String,
    pub detail: Option<String>,
    pub icon: Option<String>,
    pub badge: Option<String>,
    pub state: Option<String>,
    pub actions: Vec<RowAction>,
}

/// A row's button: a click calls the plugin's `on-action` with `id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowAction {
    pub id: String,
    pub label: String,
}

/// How a button looks: Hive's plain, primary or danger button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonStyle {
    #[default]
    Normal,
    Primary,
    Danger,
}

/// One node of a render as the plugin's code returned it (the WIT's `view-item`): its parent,
/// an earlier node by its place in the list (`None`: a node of the view itself), and the node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewItem {
    pub parent: Option<u32>,
    pub node: ViewNode,
}

/// A node of a view as the app draws it: the node, and its children in order (a section's or a
/// list's; none for any other).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreeNode {
    #[serde(flatten)]
    pub node: ViewNode,
    pub children: Vec<TreeNode>,
}

/// A status item (the WIT's `status`): its text, a name from Hive's icon set, its tooltip, a
/// state colour's name, and the plugin's command a click runs.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StatusItem {
    pub text: String,
    pub icon: Option<String>,
    pub tooltip: Option<String>,
    pub state: Option<String>,
    pub command: Option<String>,
}

/// What a view or status item shows: its tree, its status, or why it has neither (the plugin's
/// own error, a crash, a cap passed), in the view itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewContent {
    Tree { nodes: Vec<TreeNode> },
    Status { item: StatusItem },
    Error { message: String },
}

/// Where a view is shown (the manifest's `place`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewPlace {
    /// A view of the right panel's rail.
    Panel,
    /// A tab of the worktree's tab bar, opened by a command.
    Tab,
}

/// A view of a plugin's manifest, for the app's rail and tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginViewInfo {
    pub id: String,
    pub label: String,
    /// A name from Hive's icon set.
    pub icon: String,
    pub place: ViewPlace,
}

/// Which side of the status bar a status item is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusSide {
    Left,
    Right,
}

/// A status item of a plugin's manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginStatusInfo {
    pub id: String,
    pub side: StatusSide,
}

/// A view or status item the app shows now, and where the user is (its context).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ShownView {
    pub plugin: String,
    pub view: String,
    pub host: Option<String>,
    pub worktree: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tree_is_its_nodes_tagged_by_kind_with_their_children() {
        let row = ViewRow {
            label: "web".into(),
            detail: Some("Up 2 hours".into()),
            icon: Some("box".into()),
            badge: None,
            state: Some("state.idle".into()),
            actions: vec![RowAction {
                id: "restart:web".into(),
                label: "Restart".into(),
            }],
        };
        let tree = ViewContent::Tree {
            nodes: vec![TreeNode {
                node: ViewNode::Section {
                    title: "Containers".into(),
                },
                children: vec![TreeNode {
                    node: ViewNode::Row(row),
                    children: Vec::new(),
                }],
            }],
        };
        let expected = json!({"kind": "tree", "nodes": [{"kind": "section", "title": "Containers", "children": [
            {"kind": "row", "label": "web", "detail": "Up 2 hours", "icon": "box", "badge": null, "state": "state.idle", "actions": [{"id": "restart:web", "label": "Restart"}], "children": []}
        ]}]});
        assert_eq!(serde_json::to_value(&tree).unwrap(), expected);
        let back: ViewContent = serde_json::from_value(expected).unwrap();
        assert_eq!(back, tree);
    }

    #[test]
    fn the_flat_items_name_their_parent_by_place() {
        let items = json!([
            {"parent": null, "node": {"kind": "list"}},
            {"parent": 0, "node": {"kind": "button", "label": "Go", "action": "go", "style": "danger"}},
            {"parent": null, "node": {"kind": "progress", "label": "Pulling", "value": 40}},
            {"parent": null, "node": {"kind": "table", "columns": ["a"], "rows": [["1"]]}},
        ]);
        let read: Vec<ViewItem> = serde_json::from_value(items.clone()).unwrap();
        assert_eq!(read[0].node, ViewNode::List);
        assert_eq!(read[1].parent, Some(0));
        let button = ViewNode::Button {
            label: "Go".into(),
            action: "go".into(),
            style: ButtonStyle::Danger,
        };
        assert_eq!(read[1].node, button);
        assert_eq!(serde_json::to_value(&read).unwrap(), items);
        assert_eq!(ButtonStyle::default(), ButtonStyle::Normal);
        let status = ViewContent::Status {
            item: StatusItem {
                text: "3 up".into(),
                ..StatusItem::default()
            },
        };
        let text = serde_json::to_value(&status).unwrap();
        assert_eq!(text["item"]["text"], "3 up");
        let shown = ShownView {
            plugin: "docker".into(),
            view: "containers".into(),
            host: None,
            worktree: Some("/w".into()),
        };
        let text = serde_json::to_value(&shown).unwrap();
        assert_eq!(
            text,
            json!({"plugin": "docker", "view": "containers", "host": null, "worktree": "/w"})
        );
        let info = PluginViewInfo {
            id: "c".into(),
            label: "C".into(),
            icon: "box".into(),
            place: ViewPlace::Tab,
        };
        assert_eq!(serde_json::to_value(&info).unwrap()["place"], "tab");
        let status = PluginStatusInfo {
            id: "s".into(),
            side: StatusSide::Left,
        };
        assert_eq!(serde_json::to_value(&status).unwrap()["side"], "left");
    }
}

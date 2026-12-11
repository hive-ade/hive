//! What a view and a status item show (spike §5.4, the WIT's `node` and `status`), built as a
//! tree: a [`View`] holds [`Node`]s, a section holds any nodes, a list holds rows. Hive draws
//! them with its own components, in the theme's colours; a plugin never gives HTML, styles or
//! code. The world has no recursive types, so [`View::into_items`] flattens the tree into the
//! list Hive reads, each node after its parent.
//!
//! Hive checks every render before showing it, and shows why instead of any of it when one of
//! these is passed: 5,000 nodes, 16 deep, 256 KiB as JSON, a table of 32 columns and 2,000 rows
//! (a row at most as many cells as columns), 8 buttons on a row, a progress past 100, an icon
//! not in Hive's set, a state not one of the theme's, an action id of more than 256 bytes, a
//! button or a row's button with an empty label, a Markdown link that is not `https://`, more
//! than 1,024 links in a Markdown node or one longer than 2,048 bytes, a status item with no
//! text and no icon with a tooltip. Texts are clipped, ending in `…` (1,024 characters; a badge
//! 32, a status item's text 48 and its tooltip 256; Markdown 32 KiB); only a text node,
//! Markdown and a tooltip keep their line ends. `docs/plugins.md` lists the icons and states.

pub use crate::__private::bindings::hive::plugin::types::{
    Button, ButtonStyle, Node as Item, Progress, Row, RowAction, Status, Table, ViewItem,
};

/// What a view shows: its nodes, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub nodes: Vec<Node>,
}

/// A node of a view.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// A titled group of any nodes.
    Section {
        title: String,
        children: Vec<Node>,
    },
    /// A list of rows.
    List(Vec<Row>),
    /// A row on its own.
    Row(Row),
    Table(Table),
    /// Plain text: never read as Markdown or HTML; its line ends are kept.
    Text(String),
    /// Markdown, at most 32 KiB: no raw HTML, no image loaded, links only to `https://`.
    Markdown(String),
    Button(Button),
    /// What a view with nothing to show says.
    Empty(String),
    Progress(Progress),
}

impl View {
    /// A view showing nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The view with `node` added last.
    pub fn with(mut self, node: impl Into<Node>) -> Self {
        self.nodes.push(node.into());
        self
    }

    /// The view as the world returns it: every node in order, each after its parent, which
    /// `parent` names by its place in the list.
    pub fn into_items(self) -> Vec<ViewItem> {
        let mut items = Vec::new();
        flatten(self.nodes, None, &mut items);
        items
    }
}

impl<N: Into<Node>> FromIterator<N> for View {
    fn from_iter<I: IntoIterator<Item = N>>(nodes: I) -> Self {
        View {
            nodes: nodes.into_iter().map(Into::into).collect(),
        }
    }
}

/// `nodes` added to `items`, each with `parent`, and their children after each.
fn flatten(nodes: Vec<Node>, parent: Option<u32>, items: &mut Vec<ViewItem>) {
    for node in nodes {
        let at = Some(items.len() as u32);
        let item = |node| ViewItem { parent, node };
        match node {
            Node::Section { title, children } => {
                items.push(item(Item::Section(title)));
                flatten(children, at, items);
            }
            Node::List(rows) => {
                items.push(item(Item::List));
                let rows = rows.into_iter().map(|row| ViewItem {
                    parent: at,
                    node: Item::Row(row),
                });
                items.extend(rows);
            }
            Node::Row(row) => items.push(item(Item::Row(row))),
            Node::Table(table) => items.push(item(Item::Table(table))),
            Node::Text(text) => items.push(item(Item::Text(text))),
            Node::Markdown(text) => items.push(item(Item::Markdown(text))),
            Node::Button(button) => items.push(item(Item::Button(button))),
            Node::Empty(message) => items.push(item(Item::Empty(message))),
            Node::Progress(progress) => items.push(item(Item::Progress(progress))),
        }
    }
}

/// A section titled `title` holding `children`.
pub fn section<N: Into<Node>>(
    title: impl Into<String>,
    children: impl IntoIterator<Item = N>,
) -> Node {
    Node::Section {
        title: title.into(),
        children: children.into_iter().map(Into::into).collect(),
    }
}

/// A list of `rows`.
pub fn list(rows: impl IntoIterator<Item = Row>) -> Node {
    Node::List(rows.into_iter().collect())
}

/// Plain text.
pub fn text(text: impl Into<String>) -> Node {
    Node::Text(text.into())
}

/// Markdown.
pub fn markdown(text: impl Into<String>) -> Node {
    Node::Markdown(text.into())
}

/// What a view with nothing to show says.
pub fn empty(message: impl Into<String>) -> Node {
    Node::Empty(message.into())
}

impl From<Row> for Node {
    fn from(row: Row) -> Self {
        Node::Row(row)
    }
}

impl From<Table> for Node {
    fn from(table: Table) -> Self {
        Node::Table(table)
    }
}

impl From<Button> for Node {
    fn from(button: Button) -> Self {
        Node::Button(button)
    }
}

impl From<Progress> for Node {
    fn from(progress: Progress) -> Self {
        Node::Progress(progress)
    }
}

impl Row {
    /// A row showing `label`, and nothing else yet.
    pub fn new(label: impl Into<String>) -> Self {
        Row {
            label: label.into(),
            detail: None,
            icon: None,
            badge: None,
            state: None,
            actions: Vec::new(),
        }
    }

    /// What follows the label, dimmer.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// An icon of Hive's set before the label (`"box"`).
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// A short badge after it (32 characters).
    pub fn badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// A state colour of the theme (`"state.working"`, `"git.added"`).
    pub fn state(mut self, state: impl Into<String>) -> Self {
        self.state = Some(state.into());
        self
    }

    /// A button `label` (never empty) on the row, whose click calls
    /// [`crate::Plugin::on_action`] with `id`.
    pub fn action(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        let (id, label) = (id.into(), label.into());
        self.actions.push(RowAction { id, label });
        self
    }
}

impl Table {
    /// A table of these column headings, with no rows yet.
    pub fn new<S: Into<String>>(columns: impl IntoIterator<Item = S>) -> Self {
        Table {
            columns: columns.into_iter().map(Into::into).collect(),
            rows: Vec::new(),
        }
    }

    /// The table with a row of `cells` added last.
    pub fn row<S: Into<String>>(mut self, cells: impl IntoIterator<Item = S>) -> Self {
        self.rows.push(cells.into_iter().map(Into::into).collect());
        self
    }
}

impl Button {
    /// A plain button `label` (never empty), whose click calls [`crate::Plugin::on_action`]
    /// with `action`.
    pub fn new(label: impl Into<String>, action: impl Into<String>) -> Self {
        Button {
            label: label.into(),
            action: action.into(),
            style: ButtonStyle::Normal,
        }
    }

    /// The button as the view's main one.
    pub fn primary(mut self) -> Self {
        self.style = ButtonStyle::Primary;
        self
    }

    /// The button as one that destroys something: Hive asks "<label>?" before the action.
    pub fn danger(mut self) -> Self {
        self.style = ButtonStyle::Danger;
        self
    }
}

impl Progress {
    /// Progress `label`, `percent` (0–100) done.
    pub fn percent(label: impl Into<String>, percent: u8) -> Self {
        Progress {
            label: label.into(),
            value: Some(percent),
        }
    }

    /// Progress `label`, while it cannot say how far.
    pub fn busy(label: impl Into<String>) -> Self {
        Progress {
            label: label.into(),
            value: None,
        }
    }
}

impl Status {
    /// A status item showing `text` (48 characters), and nothing else yet. `text` may be empty
    /// only with an [`icon`](Status::icon) and a [`tooltip`](Status::tooltip): the icon alone.
    pub fn new(text: impl Into<String>) -> Self {
        Status {
            text: text.into(),
            icon: None,
            tooltip: None,
            state: None,
            command: None,
        }
    }

    /// An icon of Hive's set before the text.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// What it says on hover (256 characters, line breaks kept).
    pub fn tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// A state colour of the theme, shown as a dot.
    pub fn state(mut self, state: impl Into<String>) -> Self {
        self.state = Some(state.into());
        self
    }

    /// The id of one of the plugin's commands, run on a click.
    pub fn command(mut self, command: impl Into<String>) -> Self {
        self.command = Some(command.into());
        self
    }
}

#[cfg(test)]
mod tests;

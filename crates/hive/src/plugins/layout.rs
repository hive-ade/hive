//! Layout changes (31.2e, `docs/spike/plugins.md` §5.5, D34.2): a plugin, and the user in the
//! settings' own `layout` (Q4), hides an element or moves it into a slot. The elements and
//! slots are a fixed list, each part of the plugin API ([`ELEMENTS`], [`SLOTS`]), plus every
//! panel view and status item of the plugins in use (`<plugin>.<id>`).
//!
//! The service merges every enabled plugin's changes in plugin id order, then the user's, the
//! last change of an element winning, and sends the app one resolved `layout`: each slot's
//! elements in order. The app only applies it (order and visibility, never CSS). A change that
//! names no element, a slot the element can't go in, or hides one that must stay (the
//! connection; for a plugin, also the teammates present or joined and the update) is refused
//! with a problem: a plugin's own elements and Hive's are checked with its manifest (the
//! plugin is then not usable), another plugin's once the plugins in use are known (the change
//! is left out, in `plugin_problems`), the user's in the `layout` message.

use std::collections::{BTreeMap, BTreeSet};

use hive_protocol::Control;
use hive_protocol::plugin::{LayoutChange, PluginProblem};
use serde_json::Value as Json;

use super::manifest::{self, Layout, Place, Side, Status, View};
use super::{Catalog, Plugin, capped, is_id, problem};

/// What an element is, which says where it may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An item of the title bar: in either of its slots.
    Title,
    /// An item of the status bar (a plugin's status item too): in either of its slots.
    Status,
    /// A view of the right panel's rail.
    Panel,
}

impl Kind {
    /// The slots it may go in.
    fn slots(self) -> &'static [&'static str] {
        match self {
            Self::Title => &SLOTS[..2],
            Self::Status => &SLOTS[2..4],
            Self::Panel => &SLOTS[4..],
        }
    }
}

/// The slots at 1.0 (spike §5.5).
pub const SLOTS: [&str; 5] = [
    "titlebar.left",
    "titlebar.right",
    "statusbar.left",
    "statusbar.right",
    "panel.rail",
];

/// Hive's elements at 1.0 (spike §5.5; `panel.references` since 30.3), each with what it is and
/// its own slot, in their order there. Everything else (the window's buttons, the brand, the
/// connection block, a warning, dialogs, toasts) is never hidden or moved.
pub const ELEMENTS: [(&str, Kind, &str); 16] = [
    ("titlebar.presence", Kind::Title, "titlebar.right"),
    ("titlebar.update", Kind::Title, "titlebar.right"),
    ("titlebar.pending", Kind::Title, "titlebar.right"),
    ("statusbar.connection", Kind::Status, "statusbar.left"),
    ("statusbar.joined", Kind::Status, "statusbar.right"),
    ("statusbar.account", Kind::Status, "statusbar.right"),
    ("statusbar.usage", Kind::Status, "statusbar.right"),
    ("statusbar.version", Kind::Status, "statusbar.right"),
    ("panel.files", Kind::Panel, "panel.rail"),
    ("panel.changes", Kind::Panel, "panel.rail"),
    ("panel.comments", Kind::Panel, "panel.rail"),
    ("panel.scripts", Kind::Panel, "panel.rail"),
    ("panel.references", Kind::Panel, "panel.rail"),
    ("panel.pulls", Kind::Panel, "panel.rail"),
    ("panel.actions", Kind::Panel, "panel.rail"),
    ("panel.sessions", Kind::Panel, "panel.rail"),
];

/// The elements that may move but never be hidden: the connection (spike §5.5).
const KEPT: [&str; 1] = ["statusbar.connection"];

/// The elements a plugin may move but never hide (32.7's Q16, R32.5.16): that a teammate is
/// present or joined, and that an update waits. The user's own `layout` may hide them.
const KEPT_FROM_PLUGINS: [&str; 3] = ["titlebar.presence", "titlebar.update", "statusbar.joined"];

/// What Hive's own element ids start with: reserved, never a plugin's id (the manifest check
/// refuses them), so no plugin element shadows one of Hive's.
pub const RESERVED: [&str; 3] = ["titlebar", "statusbar", "panel"];

/// An element in use: its id, what it is and its own slot.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Element {
    id: String,
    kind: Kind,
    home: &'static str,
}

/// The elements a change may name, and what each is.
#[derive(Debug, Clone, Default)]
pub struct Known {
    kinds: BTreeMap<String, Kind>,
    /// The tab views: never in the layout.
    tabs: BTreeSet<String>,
    /// While a manifest is read, its plugin's id: another plugin's element is checked once the
    /// plugins in use are known. `None` when merging, every element in use being known.
    own: Option<String>,
}

impl Known {
    /// Hive's elements and the plugin `id`'s own `views` and `status` items.
    pub fn own(id: &str, views: &[View], status: &[Status]) -> Self {
        let mut known = Self {
            own: Some(id.to_owned()),
            ..Self::default()
        };
        let (elements, tabs) = elements([(id, views, status)]);
        known.add(&elements, tabs);
        known
    }

    /// Every element in use: Hive's and the enabled plugins'.
    fn in_use(elements: &[Element], tabs: BTreeSet<String>) -> Self {
        let mut known = Self::default();
        known.add(elements, tabs);
        known
    }

    fn add(&mut self, elements: &[Element], tabs: BTreeSet<String>) {
        let kinds = elements.iter().map(|e| (e.id.clone(), e.kind));
        self.kinds.extend(kinds);
        self.tabs = tabs;
    }

    /// Why a plugin's `change` can't be made, after its key (`hide: …`, `to …`); `None` when it
    /// can.
    pub fn refused(&self, change: &Layout) -> Option<String> {
        match change {
            Layout::Hide { id } if KEPT_FROM_PLUGINS.contains(&id.as_str()) => Some(format!(
                "hide: {id} may be moved by a plugin, but never hidden"
            )),
            _ => self.user_refused(change),
        }
    }

    /// Why the user's `change` can't be made, after its key; `None` when it can.
    fn user_refused(&self, change: &Layout) -> Option<String> {
        let (key, id) = match change {
            Layout::Hide { id } => ("hide", id),
            Layout::Move { id, .. } => ("move", id),
        };
        if let Layout::Move { to, .. } = change
            && !SLOTS.contains(&to.as_str())
        {
            return Some(format!("to must be a slot: {} (got \"{to}\")", or(&SLOTS)));
        }
        let Some(kind) = self.kinds.get(id) else {
            return self.unknown(key, id);
        };
        match change {
            Layout::Hide { .. } if KEPT.contains(&id.as_str()) => {
                Some(format!("hide: {id} may be moved, but never hidden"))
            }
            Layout::Move { to, .. } if !kind.slots().contains(&to.as_str()) => Some(format!(
                "to: {id} goes in {} only (got \"{to}\")",
                or(kind.slots())
            )),
            _ => None,
        }
    }

    /// Why the element `id` (named by `key`), not one known, is refused; `None` when it is
    /// another plugin's, checked once merged.
    fn unknown(&self, key: &str, id: &str) -> Option<String> {
        if self.tabs.contains(id) {
            return Some(format!(
                "{key}: {id} is a tab view, which has no place in the layout"
            ));
        }
        match (plugin_of(id), self.own.as_deref()) {
            (Some(plugin), Some(own)) if plugin == own => Some(format!(
                "{key}: this plugin has no panel view or status item {id}"
            )),
            (Some(_), Some(_)) => None,
            (Some(_), None) => Some(format!("{key}: no plugin in use has {id}")),
            (None, _) => Some(format!(
                "{key}: {id} is not an element that can be hidden or moved"
            )),
        }
    }
}

/// The plugin `id` names when it is a plugin's element, `<plugin>.<id>`; never Hive's.
fn plugin_of(id: &str) -> Option<&str> {
    let (plugin, item) = id.split_once('.')?;
    let theirs = is_id(plugin) && is_id(item) && !RESERVED.contains(&plugin);
    theirs.then_some(plugin)
}

/// `a`, `a or b`, `a, b or c`.
fn or(items: &[&str]) -> String {
    match items {
        [rest @ .., last] if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => items.join(""),
    }
}

/// Hive's elements, then each plugin's (`(id, views, status)`, in that order) panel views and
/// status items after them, with the plugins' tab views. Their ids never meet Hive's (a plugin
/// id is never one of [`RESERVED`]) nor each other's (a manifest's views and status items are
/// unique, and so are plugin ids).
fn elements<'a>(
    plugins: impl IntoIterator<Item = (&'a str, &'a [View], &'a [Status])>,
) -> (Vec<Element>, BTreeSet<String>) {
    let mut list: Vec<Element> = ELEMENTS
        .iter()
        .map(|(id, kind, home)| Element {
            id: (*id).to_owned(),
            kind: *kind,
            home,
        })
        .collect();
    let mut tabs = BTreeSet::new();
    for (plugin, views, status) in plugins {
        for view in views {
            let id = format!("{plugin}.{}", view.id);
            match view.place {
                Place::Tab => {
                    tabs.insert(id);
                }
                Place::Panel => list.push(Element {
                    id,
                    kind: Kind::Panel,
                    home: "panel.rail",
                }),
            }
        }
        for item in status {
            let id = format!("{plugin}.{}", item.id);
            let home = match item.side {
                Side::Left => "statusbar.left",
                Side::Right => "statusbar.right",
            };
            list.push(Element {
                id,
                kind: Kind::Status,
                home,
            });
        }
    }
    (list, tabs)
}

/// The elements in use of `catalog`'s enabled plugins (by id), and what they may name.
fn in_use(catalog: &Catalog) -> (Vec<Element>, Known) {
    let enabled = catalog.plugins().iter().filter_map(Plugin::enabled);
    let (elements, tabs) =
        elements(enabled.map(|m| (m.id.as_str(), m.views.as_slice(), m.status.as_slice())));
    let known = Known::in_use(&elements, tabs);
    (elements, known)
}

/// Every enabled plugin's changes in plugin id order, each with the plugin that made it, and a
/// problem for each one refused, capped per plugin as its other problems are ([`capped`]).
fn plugin_changes(catalog: &Catalog, known: &Known) -> (Vec<(String, Layout)>, Vec<PluginProblem>) {
    let (mut made, mut problems) = (Vec::new(), Vec::new());
    for manifest in catalog.plugins().iter().filter_map(Plugin::enabled) {
        let mut lines = Vec::new();
        for (i, change) in manifest.layout.iter().enumerate() {
            match known.refused(change) {
                Some(why) => lines.push(format!("{}: layout[{i}].{why}", manifest::FILE)),
                None => made.push((manifest.id.clone(), change.clone())),
            }
        }
        let refused = capped(lines).into_iter();
        problems.extend(refused.map(|line| problem(&manifest.id, line)));
    }
    (made, problems)
}

/// The problems of the enabled plugins' changes that only the plugins in use tell: one naming
/// another plugin's element that no plugin in use has. The change is left out.
pub fn problems(catalog: &Catalog) -> Vec<PluginProblem> {
    let (_, known) = in_use(catalog);
    plugin_changes(catalog, &known).1
}

/// The `layout` message: `catalog`'s enabled plugins' changes, then the user's own `layout`
/// (`user`, the settings' value as written), merged. The user's problems are capped as a
/// plugin's are ([`super::PROBLEM_LIMIT`] and a count of the rest).
pub fn resolve(catalog: &Catalog, user: &Json) -> Control {
    let (elements, known) = in_use(catalog);
    let (mut made, _) = plugin_changes(catalog, &known);
    let (changes, mut problems) = manifest::user_layout(user);
    for (i, change) in changes {
        match known.user_refused(&change) {
            Some(why) => problems.push(format!("layout[{i}].{why}")),
            None => made.push((String::new(), change)),
        }
    }
    let (slots, changes) = arrange(&elements, &made);
    Control::Layout {
        slots,
        changes,
        problems: capped(problems),
    }
}

/// Each slot's elements in order, with `made` (each change with who made it, in the order
/// made) applied, the last change of an element winning; and those changes in effect, in the
/// elements' order. An element not changed keeps its place in its own slot; one moved takes
/// place `order` of its slot (0 the first; past the end, the last), and of two moved to the
/// same place the one moved first comes first.
fn arrange(
    elements: &[Element],
    made: &[(String, Layout)],
) -> (BTreeMap<String, Vec<String>>, Vec<LayoutChange>) {
    let mut last: BTreeMap<&str, (usize, &str, &Layout)> = BTreeMap::new();
    for (at, (by, change)) in made.iter().enumerate() {
        last.insert(change.id(), (at, by, change));
    }
    let mut slots: BTreeMap<String, Vec<String>> = SLOTS
        .iter()
        .map(|slot| ((*slot).to_owned(), Vec::new()))
        .collect();
    let mut moved: BTreeMap<&str, Vec<(u64, usize, &str)>> = BTreeMap::new();
    let mut changes = Vec::new();
    for element in elements {
        let id = element.id.as_str();
        let Some((at, by, change)) = last.get(id).copied() else {
            // Its own slot, always one of `SLOTS`.
            let home = slots.entry(element.home.to_owned()).or_default();
            home.push(element.id.clone());
            continue;
        };
        let (to, order) = match change {
            Layout::Hide { .. } => (None, 0),
            Layout::Move { to, order, .. } => {
                moved.entry(to.as_str()).or_default().push((*order, at, id));
                (Some(to.clone()), *order)
            }
        };
        changes.push(LayoutChange {
            id: element.id.clone(),
            by: by.to_owned(),
            to,
            order,
        });
    }
    for (slot, ids) in &mut slots {
        let mut coming = moved.remove(slot.as_str()).unwrap_or_default();
        coming.sort_unstable();
        let mut coming = coming.into_iter().peekable();
        let mut staying = std::mem::take(ids).into_iter().peekable();
        // Bounded by the input: each turn takes one element, or ends.
        loop {
            let next = match (coming.peek(), staying.peek()) {
                (Some((order, ..)), _) if *order <= ids.len() as u64 => coming.next(),
                (_, Some(_)) => {
                    ids.extend(staying.next());
                    continue;
                }
                _ => coming.next(),
            };
            match next {
                Some((.., id)) => ids.push(id.to_owned()),
                None => break,
            }
        }
    }
    (slots, changes)
}

#[cfg(test)]
mod tests;

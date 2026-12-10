//! A plugin's views and status items as the service passes them on (31.2h,
//! `docs/spike/plugins.md` §5.4): what its code rendered is untrusted, so it is checked and
//! capped here, before any app sees it, and the app only draws what this sends (#37, Q3).
//!
//! A render ([`tree`]) is at most [`VIEW_BYTES`] of JSON, [`NODE_LIMIT`] nodes and
//! [`DEPTH_LIMIT`] deep, each node after its parent (a section, or a list holding rows only); a
//! table has at most [`TABLE_COLUMNS`] columns and [`TABLE_ROWS`] rows, a row at most
//! [`ROW_ACTIONS`] buttons. Texts are plain, their invisible characters shown as spaces and
//! clipped at [`TEXT_CHARS`] characters (Markdown at [`MARKDOWN_BYTES`]); an icon must be one of
//! [`ICONS`], a state one of [`STATES`], an action's id at most [`ACTION_BYTES`]. A link of a
//! Markdown node that names a scheme must be `https`: `javascript:`, `data:`, `file:` and every
//! other one is refused. Past any of these the view shows why, never part of it. A status item
//! ([`status`]) has at most [`STATUS_CHARS`] characters, a tooltip [`TOOLTIP_CHARS`], and runs
//! only a command of its own plugin.

use hive_protocol::plugin::view::{StatusItem, TreeNode, ViewItem, ViewNode, ViewRow};
use serde_json::Value as Json;

/// The most bytes of a render, as JSON (256 KiB).
pub const VIEW_BYTES: usize = 256 << 10;
/// The most nodes of a render.
pub const NODE_LIMIT: usize = 5000;
/// The most nodes deep: a node of the view itself is 1 deep.
pub const DEPTH_LIMIT: usize = 16;
/// The most characters of a text, a label or a cell.
pub const TEXT_CHARS: usize = 1024;
/// The most characters of a row's badge.
pub const BADGE_CHARS: usize = 32;
/// The most bytes of a Markdown node's text (32 KiB).
pub const MARKDOWN_BYTES: usize = 32 << 10;
/// The most links of a Markdown node, and how far one is read.
pub const LINK_LIMIT: usize = 1024;
pub const LINK_BYTES: usize = 2048;
/// The most rows and columns of a table.
pub const TABLE_ROWS: usize = 2000;
pub const TABLE_COLUMNS: usize = 32;
/// The most buttons of a row.
pub const ROW_ACTIONS: usize = 8;
/// The most bytes of an action's id.
pub const ACTION_BYTES: usize = 256;
/// The most characters of a status item's text and tooltip.
pub const STATUS_CHARS: usize = 48;
pub const TOOLTIP_CHARS: usize = 256;

/// Hive's icons a plugin may name (`src/shell/pluginIcons.tsx` draws each).
pub const ICONS: [&str; 36] = [
    "bell",
    "box",
    "branch",
    "bug",
    "chart",
    "check",
    "circle",
    "clock",
    "cloud",
    "code",
    "cpu",
    "cube",
    "database",
    "eye",
    "file",
    "folder",
    "gear",
    "globe",
    "heart",
    "info",
    "lightning",
    "list",
    "lock",
    "play",
    "pulse",
    "refresh",
    "rocket",
    "server",
    "stack",
    "star",
    "stop",
    "tag",
    "terminal",
    "user",
    "warning",
    "x-circle",
];

/// The theme's colours a plugin may name for a state: the agents' states and the changes'.
pub const STATES: [&str; 10] = [
    "state.working",
    "state.permission",
    "state.error",
    "state.idle",
    "state.ended",
    "state.subagents",
    "git.added",
    "git.modified",
    "git.deleted",
    "git.renamed",
];

/// `text` on one line, each invisible character a space, at most `most` characters (the last
/// one `…` when cut).
fn line(text: &str, most: usize) -> String {
    let shown = |c: char| if crate::adapter::invisible(c) { ' ' } else { c };
    clipped(text.chars().map(shown), most)
}

/// `chars`, at most `most` of them, the last one `…` when cut.
fn clipped(chars: impl Iterator<Item = char>, most: usize) -> String {
    let mut kept: Vec<char> = chars.take(most + 1).collect();
    if kept.len() > most {
        kept.truncate(most.saturating_sub(1));
        kept.push('…');
    }
    kept.into_iter().collect()
}

/// `text` as lines, each invisible character but a line's end a space, at most `most`
/// characters.
fn lines(text: &str, most: usize) -> String {
    let shown = |c: char| match c {
        '\n' => c,
        c if crate::adapter::invisible(c) => ' ',
        c => c,
    };
    clipped(text.chars().map(shown), most)
}

/// `text` as Markdown: its invisible characters but a line's end and a tab as spaces, at most
/// [`MARKDOWN_BYTES`] (cut at a character); refused when a link names a scheme other than
/// `https`.
fn markdown(text: &str) -> Result<String, String> {
    let shown = |c: char| match c {
        '\n' | '\t' => c,
        c if crate::adapter::invisible(c) => ' ',
        c => c,
    };
    let mut kept = String::new();
    let mut cut = false;
    for c in text.chars().map(shown) {
        if kept.len() + c.len_utf8() > MARKDOWN_BYTES {
            cut = true;
            break;
        }
        kept.push(c);
    }
    // A cut text ends in `…`, within the limit.
    if cut {
        while kept.len() + '…'.len_utf8() > MARKDOWN_BYTES {
            kept.pop();
        }
        kept.push('…');
    }
    let links = destinations(&kept)?;
    match links.into_iter().find(|link| !safe(link)) {
        Some(link) => {
            let link = super::clip(link);
            Err(format!(
                "its Markdown links to {link:?}: only https links open"
            ))
        }
        None => Ok(kept),
    }
}

/// Where the links of `text` (Markdown) lead: an inline link's or an image's destination
/// (`](…)`), a reference's (`]: …`) and an autolink's (`<scheme:…>`, a letter after the `<`).
/// A destination inside code is found too, which only refuses more. Read in one pass: at most
/// [`LINK_LIMIT`] links, each read at most [`LINK_BYTES`] far, else refused (so a text of
/// nothing but `](` costs little more than a plain one).
fn destinations(text: &str) -> Result<Vec<&str>, String> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for at in 0..bytes.len() {
        let after = bytes.get(at + 1).copied();
        let inline = bytes[at] == b']' && matches!(after, Some(b'(' | b':'));
        let auto = bytes[at] == b'<' && after.is_some_and(|b| b.is_ascii_alphabetic());
        if !(inline || auto) {
            continue;
        }
        if found.len() == LINK_LIMIT {
            return Err(format!("its Markdown has more than {LINK_LIMIT} links"));
        }
        let rest = match inline {
            true => &text[at + 2..],
            false => &text[at + 1..],
        };
        found.push(destination(rest, inline)?);
    }
    Ok(found)
}

/// The destination at the start of `rest`: what follows `](` or `]:` (`inline`), past blanks
/// and without its `<`, up to a blank, `)` or `>`; what follows an autolink's `<`, up to a
/// blank, `<` or `>`. Read at most [`LINK_BYTES`] into `rest`: a longer one is refused.
fn destination(rest: &str, inline: bool) -> Result<&str, String> {
    let bytes = rest.as_bytes();
    // Every scan is of a slice, bounded by it: never past [`LINK_BYTES`] + 1.
    let blank = |b: &&u8| b" \t\n".contains(*b);
    let blanks = match inline {
        true => bytes.iter().take(LINK_BYTES).take_while(blank).count(),
        false => 0,
    };
    let start = blanks + usize::from(inline && bytes.get(blanks) == Some(&b'<'));
    let ends = |b: &u8| match inline {
        true => b.is_ascii_whitespace() || *b == b')' || *b == b'>',
        false => b.is_ascii_whitespace() || *b == b'<' || *b == b'>',
    };
    let limit = bytes.len().min(LINK_BYTES + 1);
    let read = &bytes[start.min(limit)..limit];
    let end = read.iter().position(ends).map_or(limit, |at| start + at);
    if end > LINK_BYTES {
        return Err(format!(
            "its Markdown has a link longer than {LINK_BYTES} bytes"
        ));
    }
    Ok(&rest[start..end])
}

/// Whether the link `link` may stay: one that names no scheme (relative: the app shows it as
/// text), or an `https` one. A `&` or `\` before its first `/` might spell a scheme once
/// Markdown reads it (`javascript&#58;`, `javascript\:`): refused too.
fn safe(link: &str) -> bool {
    let head = link.split('/').next().unwrap_or_default();
    if head.contains(['&', '\\']) {
        return false;
    }
    // A scheme ends the head (before any `/`): only `https://` may.
    !head.contains(':')
        || link
            .get(..8)
            .is_some_and(|start| start.eq_ignore_ascii_case("https://"))
}

/// `label` as one line, refused when nothing of it shows: `what`'s.
fn labelled(label: &str, what: &str) -> Result<String, String> {
    let label = line(label, TEXT_CHARS);
    match label.trim().is_empty() {
        true => Err(format!("{what} has no label")),
        false => Ok(label),
    }
}

/// `icon`, when it is one of [`ICONS`].
fn icon(icon: Option<String>) -> Result<Option<String>, String> {
    match icon {
        Some(name) if !ICONS.contains(&name.as_str()) => {
            let name = super::clip(&name);
            Err(format!("the icon {name:?} is not one of Hive's"))
        }
        icon => Ok(icon),
    }
}

/// `state`, when it is one of [`STATES`].
fn state(state: Option<String>) -> Result<Option<String>, String> {
    match state {
        Some(name) if !STATES.contains(&name.as_str()) => {
            let name = super::clip(&name);
            Err(format!("the state {name:?} is not a colour of Hive's"))
        }
        state => Ok(state),
    }
}

/// An action's id: 1 to [`ACTION_BYTES`] bytes with nothing invisible, as the plugin will be
/// given it back.
fn action(id: String) -> Result<String, String> {
    let fits = (1..=ACTION_BYTES).contains(&id.len());
    match fits && !id.chars().any(crate::adapter::invisible) {
        true => Ok(id),
        false => {
            let id = super::clip(&id);
            Err(format!(
                "the action {id:?} is not 1 to {ACTION_BYTES} bytes of visible text"
            ))
        }
    }
}

/// `row` checked: its texts clipped, its icon, state and buttons checked.
fn row(row: ViewRow) -> Result<ViewRow, String> {
    if row.actions.len() > ROW_ACTIONS {
        return Err(format!("a row has more than {ROW_ACTIONS} buttons"));
    }
    let actions = (row.actions.into_iter())
        .map(|mut button| {
            button.id = action(button.id)?;
            button.label = labelled(&button.label, "a row's button")?;
            Ok(button)
        })
        .collect::<Result<_, String>>()?;
    let text = |text: Option<String>, most| text.map(|text| line(&text, most));
    Ok(ViewRow {
        label: line(&row.label, TEXT_CHARS),
        detail: text(row.detail, TEXT_CHARS),
        icon: icon(row.icon)?,
        badge: text(row.badge, BADGE_CHARS),
        state: state(row.state)?,
        actions,
    })
}

/// `node` checked and clipped.
fn node(node: ViewNode) -> Result<ViewNode, String> {
    Ok(match node {
        ViewNode::Section { title } => ViewNode::Section {
            title: line(&title, TEXT_CHARS),
        },
        ViewNode::List => ViewNode::List,
        ViewNode::Row(shown) => ViewNode::Row(row(shown)?),
        ViewNode::Table { columns, rows } => {
            if columns.len() > TABLE_COLUMNS {
                return Err(format!("a table has more than {TABLE_COLUMNS} columns"));
            }
            if rows.len() > TABLE_ROWS {
                return Err(format!("a table has more than {TABLE_ROWS} rows"));
            }
            if rows.iter().any(|cells| cells.len() > columns.len()) {
                return Err("a table's row has more cells than it has columns".to_owned());
            }
            let cells = |cells: Vec<String>| cells.iter().map(|c| line(c, TEXT_CHARS)).collect();
            ViewNode::Table {
                columns: cells(columns),
                rows: rows.into_iter().map(cells).collect(),
            }
        }
        ViewNode::Text { text } => ViewNode::Text {
            text: lines(&text, TEXT_CHARS),
        },
        ViewNode::Markdown { text } => ViewNode::Markdown {
            text: markdown(&text)?,
        },
        ViewNode::Button {
            label,
            action: id,
            style,
        } => ViewNode::Button {
            label: labelled(&label, "a button")?,
            action: action(id)?,
            style,
        },
        ViewNode::Empty { message } => ViewNode::Empty {
            message: line(&message, TEXT_CHARS),
        },
        ViewNode::Progress { label, value } => {
            if value.is_some_and(|value| value > 100) {
                return Err("a progress is past 100%".to_owned());
            }
            ViewNode::Progress {
                label: line(&label, TEXT_CHARS),
                value,
            }
        }
    })
}

/// Whether `node` may hold `child`: a section anything, a list rows only, nothing else
/// anything.
fn holds(node: &ViewNode, child: &ViewNode) -> bool {
    match node {
        ViewNode::Section { .. } => true,
        ViewNode::List => matches!(child, ViewNode::Row(_)),
        _ => false,
    }
}

/// A render as the plugin's code returned it (`value`, the WIT's list of view items), checked,
/// clipped and nested; why not, on one line.
pub fn tree(value: &Json) -> Result<Vec<TreeNode>, String> {
    let size = serde_json::to_vec(value).map_or(usize::MAX, |bytes| bytes.len());
    if size > VIEW_BYTES {
        return Err(format!(
            "its view is larger than {} KiB ({size} bytes)",
            VIEW_BYTES >> 10
        ));
    }
    let items: Vec<ViewItem> = serde_json::from_value(value.clone())
        .map_err(|e| format!("its view is not one Hive reads: {e}"))?;
    if items.len() > NODE_LIMIT {
        return Err(format!("its view has more than {NODE_LIMIT} nodes"));
    }
    let mut depths: Vec<usize> = Vec::with_capacity(items.len());
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); items.len()];
    let mut nodes = Vec::with_capacity(items.len());
    for (at, item) in items.into_iter().enumerate() {
        let depth = match item.parent.map(|parent| parent as usize) {
            None => 1,
            Some(parent) if parent >= at => {
                return Err(format!("node {at}'s parent {parent} is not before it"));
            }
            Some(parent) => {
                let held: &ViewNode = &nodes[parent];
                if !holds(held, &item.node) {
                    return Err(format!("node {parent} cannot hold node {at}"));
                }
                children[parent].push(at);
                depths[parent] + 1
            }
        };
        if depth > DEPTH_LIMIT {
            return Err(format!("its view is more than {DEPTH_LIMIT} nodes deep"));
        }
        depths.push(depth);
        nodes.push(node(item.node).map_err(|why| format!("node {at}: {why}"))?);
    }
    // Each node's children come after it: built from the last, each is done before its parent.
    let mut built: Vec<Option<TreeNode>> = Vec::with_capacity(nodes.len());
    built.resize_with(nodes.len(), || None);
    for (at, node) in nodes.into_iter().enumerate().rev() {
        let children = (children[at].iter())
            .filter_map(|child| built[*child].take())
            .collect();
        built[at] = Some(TreeNode { node, children });
    }
    Ok(built.into_iter().flatten().collect())
}

/// A status item as the plugin's code returned it (`value`), checked and clipped: its command
/// one of `commands` (its plugin's); why not, on one line.
pub fn status(value: &Json, commands: &[String]) -> Result<StatusItem, String> {
    let item: StatusItem = serde_json::from_value(value.clone())
        .map_err(|e| format!("its status is not one Hive reads: {e}"))?;
    if let Some(command) = item.command.as_ref().filter(|c| !commands.contains(c)) {
        let command = super::clip(command);
        return Err(format!("its status runs {command:?}, none of its commands"));
    }
    let text = line(&item.text, STATUS_CHARS);
    if text.trim().is_empty() {
        return Err("its status has no text".to_owned());
    }
    Ok(StatusItem {
        text,
        icon: icon(item.icon)?,
        tooltip: item.tooltip.map(|tip| lines(&tip, TOOLTIP_CHARS)),
        state: state(item.state)?,
        command: item.command,
    })
}

/// `id` as an action the app may ask: [`action`]'s check.
pub fn action_id(id: String) -> Result<String, String> {
    action(id)
}

#[cfg(test)]
mod tests;

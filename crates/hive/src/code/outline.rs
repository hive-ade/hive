//! A file's outline (30.4c, spike §8; its limits §6.3): `outline` asks the file's server for
//! its symbols (`textDocument/documentSymbol`) and `symbols` answers with them as one flat list, in
//! document order, each nested one right after its parent with one more `depth`. A server
//! answers with a tree of `DocumentSymbol`s or a flat list of `SymbolInformation`s (depth 0);
//! either way its answer is untrusted: at most [`CODE_SYMBOLS`], cut where the walk reaches
//! the most (`truncated`), names without invisible characters and at most [`NAME`] characters.
//! Each symbol's place is a UTF-16 offset in the text asked about (the server's `{line,
//! character}` turned into one); a place outside that text leaves the symbol out.

use hive_protocol::{CODE_SYMBOLS, CodeState, CodeSymbol, Control, SymbolKind};
use serde_json::{Map, Value};

use super::text::{Doc, Position};
use super::{Manager, QueryError, provides};

/// The request asked of the server.
pub const METHOD: &str = "textDocument/documentSymbol";

/// The most characters of a symbol's name: 5,000 names of 4-byte characters stay well inside
/// a frame (`MAX_PAYLOAD`).
pub const NAME: usize = 100;

/// LSP's `SymbolKind` (1–26) as the outline shows it.
pub fn kind(lsp: u64) -> SymbolKind {
    match lsp {
        1..=4 => SymbolKind::Module,
        5 => SymbolKind::Class,
        6 | 9 => SymbolKind::Method,
        7 | 8 | 20 => SymbolKind::Property,
        10 => SymbolKind::Enum,
        11 => SymbolKind::Interface,
        12 | 25 => SymbolKind::Function,
        13 => SymbolKind::Variable,
        14..=17 | 21 => SymbolKind::Constant,
        22 => SymbolKind::Member,
        23 => SymbolKind::Struct,
        26 => SymbolKind::Type,
        _ => SymbolKind::Other,
    }
}

/// The server's answer as the outline's list, and whether it was cut at [`CODE_SYMBOLS`].
/// Anything but a list is no symbols; an item without a name or a place in `text` is left
/// out, with its children. Every place is counted in one pass over the text.
pub fn symbols(answer: &Value, text: &Doc) -> (Vec<CodeSymbol>, bool) {
    let found = found(answer);
    let offsets = text.offsets(&positions(&found));
    placed(found, &offsets)
}

/// The symbols of the server's answer, in document order, before their places are counted.
fn found(answer: &Value) -> Vec<Found> {
    let mut found = Vec::new();
    walk(answer, None, 0, &mut found);
    found
}

/// Where each of `found` is, as the server said.
fn positions(found: &[Found]) -> Vec<Position> {
    found.iter().map(|f| f.position).collect()
}

/// `found` at their `offsets` in the text: one with none, or whose parent was left out, is
/// left out; cut at [`CODE_SYMBOLS`].
fn placed(found: Vec<Found>, offsets: &[Option<usize>]) -> (Vec<CodeSymbol>, bool) {
    // Whether each one found is kept: in the text, and its parent kept.
    let mut kept = Vec::with_capacity(found.len());
    let mut out = Vec::new();
    for (found, offset) in found.into_iter().zip(offsets) {
        let parent_kept = found.parent.is_none_or(|p| kept.get(p) == Some(&true));
        // A text is at most `CODE_TEXT_LIMIT` units: an offset always fits.
        let at = offset
            .and_then(|at| u32::try_from(at).ok())
            .filter(|_| parent_kept);
        kept.push(at.is_some());
        let Some(at) = at else { continue };
        if out.len() == CODE_SYMBOLS {
            return (out, true);
        }
        out.push(CodeSymbol {
            name: found.name,
            kind: found.kind,
            at,
            depth: found.depth,
        });
    }
    (out, false)
}

/// A symbol the server listed, before its place is counted in the text.
struct Found {
    name: String,
    kind: SymbolKind,
    position: Position,
    depth: u32,
    /// Its parent's index among those found.
    parent: Option<usize>,
}

/// Adds the symbols of `list` (children of `parent`) at `depth`, each followed by its
/// children. The nesting is at most what `serde_json` parses (128 levels), so the recursion is
/// bounded; the items, by the server's 16 MiB a message.
fn walk(list: &Value, parent: Option<usize>, depth: u32, found: &mut Vec<Found>) {
    for item in list.as_array().into_iter().flatten() {
        let Some(symbol) = symbol(item, parent, depth) else {
            continue;
        };
        found.push(symbol);
        let index = found.len() - 1;
        walk(&item["children"], Some(index), depth + 1, found);
    }
}

/// One `DocumentSymbol` (its name's place, `selectionRange`) or `SymbolInformation` (its
/// `location`).
fn symbol(item: &Value, parent: Option<usize>, depth: u32) -> Option<Found> {
    let start = match item.get("location") {
        Some(location) => &location["range"]["start"],
        None => &item["selectionRange"]["start"],
    };
    let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    let position = Position {
        line: number(&start["line"])?,
        character: number(&start["character"])?,
    };
    Some(Found {
        name: crate::adapter::clip(item["name"].as_str()?, NAME),
        kind: kind(item["kind"].as_u64().unwrap_or(0)),
        position,
        depth,
        parent,
    })
}

/// `outline` `id` of the session's open file at its edit `seq`: asked of its server, its places
/// counted in the text still at `seq` (one that moved on meanwhile is `Outdated`). A server up
/// that lists no symbols (`initialize` did not say `documentSymbolProvider`) is not asked, as
/// hover's (30.4a): no server for the outline. `None` once `cancel_query` ended it.
pub async fn ask(
    manager: &Manager,
    (session, seq): (u64, u64),
    place: (&str, &str),
    id: u64,
) -> Option<Control> {
    // Cancelled before it started (30.3's re-review): unanswered, whatever would answer it.
    if manager.cancelled_early((session, id)) {
        return None;
    }
    let no_server = || {
        Some(answer(
            id,
            Err(QueryError::NoServer(CodeState::Unsupported)),
        ))
    };
    let language = manager.with_text((session, seq), place, |_, language| language.to_owned());
    let language = match language {
        Ok(Some(language)) => language,
        Ok(None) => return no_server(),
        Err(why) => return Some(answer(id, Err(why))),
    };
    // Not up: the request says why.
    let caps = manager.capabilities(place.0, &language);
    if caps.is_some_and(|caps| !provides(&caps, "documentSymbolProvider")) {
        return no_server();
    }
    let asked = manager.request((session, seq), place, METHOD, Map::new(), Some(id));
    let value = match asked.await {
        Ok(value) => value,
        Err(QueryError::Cancelled) => return None,
        Err(why) => return Some(answer(id, Err(why))),
    };
    // The answer walked outside the manager's lock; only its places are counted under it.
    let found = found(&value);
    let positions = positions(&found);
    let offsets = manager.with_text((session, seq), place, |doc, _| doc.offsets(&positions));
    let placed = match offsets {
        Ok(Some(offsets)) => Ok(placed(found, &offsets)),
        // Closed meanwhile, or moved on.
        Ok(None) | Err(_) => Err(QueryError::Outdated),
    };
    Some(answer(id, placed))
}

/// `symbols` for the `outline` `id`: its symbols and whether they were cut, or why there are
/// none.
pub fn answer(id: u64, answer: Result<(Vec<CodeSymbol>, bool), QueryError>) -> Control {
    let (items, truncated, error) = match answer {
        Ok((items, truncated)) => (items, truncated, None),
        Err(why) => (Vec::new(), false, Some(why_none(why))),
    };
    Control::Symbols {
        id,
        items,
        truncated,
        error,
    }
}

/// The line the palette shows instead of the symbols.
fn why_none(why: QueryError) -> String {
    match why {
        QueryError::NoServer(CodeState::Starting | CodeState::Indexing) => {
            "The language server is not ready yet".to_owned()
        }
        QueryError::NoServer(_) => "No language server for this file".to_owned(),
        // Already clipped and without control characters (`server`).
        QueryError::Failed(why) => format!("The language server failed: {why}"),
        QueryError::Outdated => "The file changed while its outline was asked for".to_owned(),
        // Never answered (`ask`): no one waits for it.
        QueryError::Cancelled => "The outline was cancelled".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// A text of `n` lines of 10 characters: `line`:`character` is at `line * 11 + character`.
    fn text(n: usize) -> Doc {
        Doc::new(&"0123456789\n".repeat(n))
    }

    fn symbols_in(answer: &Value) -> (Vec<CodeSymbol>, bool) {
        symbols(answer, &text(CODE_SYMBOLS + 1))
    }

    fn at(name: &str, kind: SymbolKind, (line, character): (u32, u32), depth: u32) -> CodeSymbol {
        CodeSymbol {
            name: name.into(),
            kind,
            at: line * 11 + character,
            depth,
        }
    }

    /// A `DocumentSymbol` whose name is at `line`:4.
    fn doc(name: &str, kind: u64, line: u32, children: Value) -> Value {
        let range = |c| json!({"start": {"line": line, "character": c}, "end": {"line": line + 9, "character": 0}});
        json!({"name": name, "kind": kind, "range": range(0), "selectionRange": range(4), "children": children})
    }

    #[test]
    fn every_lsp_kind_has_its_name() {
        let names: Vec<SymbolKind> = (0..=27).map(kind).collect();
        use SymbolKind::*;
        let expected = [
            Other, Module, Module, Module, Module, Class, Method, Property, Property, Method, Enum,
            Interface, Function, Variable, Constant, Constant, Constant, Constant, Other, Other,
            Property, Constant, Member, Struct, Other, Function, Type, Other,
        ];
        assert_eq!(names, expected);
        assert_eq!(kind(u64::MAX), Other);
    }

    #[test]
    fn a_tree_is_flattened_depth_first_with_each_depth() {
        let tree = json!([
            doc(
                "Outer",
                5,
                1,
                json!([
                    doc("inner", 6, 2, json!([doc("x", 13, 3, json!([]))])),
                    doc("other", 6, 5, Value::Null),
                ])
            ),
            doc("free", 12, 20, json!([])),
        ]);
        let (items, truncated) = symbols_in(&tree);
        assert!(!truncated);
        assert_eq!(
            items,
            [
                at("Outer", SymbolKind::Class, (1, 4), 0),
                at("inner", SymbolKind::Method, (2, 4), 1),
                at("x", SymbolKind::Variable, (3, 4), 2),
                at("other", SymbolKind::Method, (5, 4), 1),
                at("free", SymbolKind::Function, (20, 4), 0),
            ]
        );
    }

    #[test]
    fn a_flat_list_is_kept_at_depth_0_where_each_starts() {
        let info = |name: &str, kind: u64, line: u32| {
            let start = json!({"line": line, "character": 2});
            json!({"name": name, "kind": kind, "containerName": "C",
                "location": {"uri": "file:///w/a.ts", "range": {"start": start, "end": start}}})
        };
        let (items, truncated) = symbols_in(&json!([info("C", 5, 0), info("m", 6, 1)]));
        assert!(!truncated);
        assert_eq!(
            items,
            [
                at("C", SymbolKind::Class, (0, 2), 0),
                at("m", SymbolKind::Method, (1, 2), 0),
            ]
        );
    }

    #[test]
    fn items_without_a_name_or_a_place_are_left_out_with_their_children() {
        let mut nameless = doc("", 5, 1, json!([doc("child", 6, 2, json!([]))]));
        nameless["name"] = json!(3);
        let mut placeless = doc("p", 5, 3, json!([]));
        placeless["selectionRange"]["start"]["line"] = json!(-1);
        let mut far = doc("f", 5, 3, json!([]));
        far["selectionRange"]["start"]["character"] = json!(u64::from(u32::MAX) + 1);
        let mut kindless = doc("k", 5, 7, json!([]));
        kindless["kind"] = json!("class");
        // Past its line, or past the text asked about.
        let mut past_line = doc("l", 5, 3, json!([]));
        past_line["selectionRange"]["start"]["character"] = json!(11);
        let past_text = doc("t", 5, CODE_SYMBOLS as u32 + 1, json!([]));
        let all = json!([nameless, placeless, far, kindless, past_line, past_text]);
        let (items, _) = symbols_in(&all);
        assert_eq!(items, [at("k", SymbolKind::Other, (7, 4), 0)]);
        // Not a list: none.
        assert_eq!(symbols_in(&Value::Null), (vec![], false));
        assert_eq!(symbols_in(&json!({"name": "a"})), (vec![], false));
    }

    #[test]
    fn names_lose_invisible_characters_and_are_cut() {
        let long = format!("\u{202E}a\u{0007}b{}", "c".repeat(NAME));
        let (items, _) = symbols_in(&json!([doc(&long, 12, 0, json!([]))]));
        let name = &items[0].name;
        assert_eq!(name.chars().count(), NAME);
        assert!(name.starts_with("abc"));
        assert!(name.ends_with('…'));
    }

    #[test]
    fn past_the_most_the_walk_stops_where_it_is() {
        // A parent with every other symbol as its child: cut inside the tree.
        let children: Vec<Value> = (0..CODE_SYMBOLS as u32)
            .map(|n| doc(&format!("c{n}"), 13, n + 1, json!([])))
            .collect();
        let (items, truncated) = symbols_in(&json!([doc("P", 5, 0, json!(children))]));
        assert!(truncated);
        assert_eq!(items.len(), CODE_SYMBOLS);
        assert_eq!(items[0].depth, 0);
        assert_eq!(
            items[CODE_SYMBOLS - 1].name,
            format!("c{}", CODE_SYMBOLS - 2)
        );
        // Exactly the most: whole.
        let flat: Vec<Value> = (0..CODE_SYMBOLS as u32)
            .map(|n| doc("s", 13, n, json!([])))
            .collect();
        let (items, truncated) = symbols_in(&json!(flat));
        assert!(!truncated);
        assert_eq!(items.len(), CODE_SYMBOLS);
        // An item left out past the most does not count as one more.
        let mut with_bad = flat.clone();
        with_bad.push(json!({"kind": 5}));
        assert!(!symbols_in(&json!(with_bad)).1);
    }

    /// This thread's CPU time: a loaded machine slows the clock, not the work done.
    #[cfg(unix)]
    fn cpu() -> std::time::Duration {
        use nix::time::{ClockId, clock_gettime};
        let now = clock_gettime(ClockId::CLOCK_THREAD_CPUTIME_ID).unwrap();
        std::time::Duration::from(now)
    }

    #[cfg(unix)]
    #[test]
    fn five_thousand_symbols_cost_about_one_count_of_the_text() {
        // 1 MiB of 10-character lines: a count of the text per symbol would cost 5,000 counts.
        let text = Doc::new(&"0123456789\n".repeat(95_000));
        let list: Vec<Value> = (0..CODE_SYMBOLS as u32)
            .map(|n| doc("s", 13, n * 19, json!([])))
            .collect();
        let list = json!(list);
        let last = Position {
            line: 94_999,
            character: 0,
        };
        // Best of three, interleaved, in CPU time.
        let (mut count, mut outline) = (Vec::new(), Vec::new());
        for _ in 0..3 {
            let start = cpu();
            assert_eq!(text.offsets(&[last]), [Some(94_999 * 11)]);
            count.push(cpu() - start);
            let start = cpu();
            assert_eq!(symbols(&list, &text).0.len(), CODE_SYMBOLS);
            outline.push(cpu() - start);
        }
        let (count, outline) = (count.iter().min().unwrap(), outline.iter().min().unwrap());
        assert!(
            *outline < *count * 50,
            "{outline:?} against {count:?} for a count"
        );
    }

    #[test]
    fn the_answer_carries_the_symbols_or_why_there_are_none() {
        let tree = json!([doc("f", 12, 0, json!([]))]);
        assert_eq!(
            answer(7, Ok(symbols(&tree, &text(1)))),
            Control::Symbols {
                id: 7,
                items: vec![at("f", SymbolKind::Function, (0, 4), 0)],
                truncated: false,
                error: None,
            }
        );
        // No symbols, and why.
        let says = |why, text: &str| {
            let none = Control::Symbols {
                id: 8,
                items: vec![],
                truncated: false,
                error: Some(text.to_owned()),
            };
            assert_eq!(answer(8, Err(why)), none);
        };
        let not_ready = "The language server is not ready yet";
        says(QueryError::NoServer(CodeState::Starting), not_ready);
        says(QueryError::NoServer(CodeState::Indexing), not_ready);
        let none = "No language server for this file";
        says(QueryError::NoServer(CodeState::Missing), none);
        says(QueryError::NoServer(CodeState::Unsupported), none);
        let failed = "The language server failed: it failed";
        says(QueryError::Failed("it failed".into()), failed);
        let changed = "The file changed while its outline was asked for";
        says(QueryError::Outdated, changed);
        says(QueryError::Cancelled, "The outline was cancelled");
    }
}

use hive_protocol::plugin::view::{ButtonStyle, RowAction};
use serde_json::json;

use super::*;

/// `nodes` as a render: each `(parent, node)`.
fn render(nodes: &[(Option<u32>, Json)]) -> Json {
    let items: Vec<Json> = (nodes.iter())
        .map(|(parent, node)| json!({"parent": parent, "node": node}))
        .collect();
    Json::Array(items)
}

/// One node of the view itself.
fn one(node: Json) -> Result<Vec<TreeNode>, String> {
    tree(&render(&[(None, node)]))
}

/// The one node `node` renders to.
fn shown(node: Json) -> ViewNode {
    let mut nodes = one(node).unwrap();
    assert_eq!(nodes.len(), 1);
    nodes.remove(0).node
}

fn text(text: &str) -> Json {
    json!({"kind": "text", "text": text})
}

fn row(label: &str) -> Json {
    json!({"kind": "row", "label": label, "detail": null, "icon": null, "badge": null, "state": null, "actions": []})
}

fn leaf(node: ViewNode) -> TreeNode {
    TreeNode {
        node,
        children: Vec::new(),
    }
}

#[test]
fn every_node_is_nested_under_its_parent_in_order() {
    let items = render(&[
        (None, json!({"kind": "section", "title": "Compose"})),
        (Some(0), json!({"kind": "list"})),
        (Some(1), row("web")),
        (Some(0), text("after the list")),
        (Some(1), row("db")),
        (
            None,
            json!({"kind": "table", "columns": ["Name", "State"], "rows": [["web", "up"], ["db"]]}),
        ),
        (
            None,
            json!({"kind": "markdown", "text": "**bold** [docs](https://example.com/a)"}),
        ),
        (
            None,
            json!({"kind": "button", "label": "Pull", "action": "pull", "style": "primary"}),
        ),
        (None, json!({"kind": "empty", "message": "Nothing here"})),
        (
            None,
            json!({"kind": "progress", "label": "Pulling", "value": 100}),
        ),
        (
            None,
            json!({"kind": "progress", "label": "Busy", "value": null}),
        ),
    ]);
    let row = |label: &str| {
        leaf(ViewNode::Row(ViewRow {
            label: label.into(),
            ..ViewRow::default()
        }))
    };
    let expected = vec![
        TreeNode {
            node: ViewNode::Section {
                title: "Compose".into(),
            },
            children: vec![
                TreeNode {
                    node: ViewNode::List,
                    children: vec![row("web"), row("db")],
                },
                leaf(ViewNode::Text {
                    text: "after the list".into(),
                }),
            ],
        },
        leaf(ViewNode::Table {
            columns: vec!["Name".into(), "State".into()],
            rows: vec![vec!["web".into(), "up".into()], vec!["db".into()]],
        }),
        leaf(ViewNode::Markdown {
            text: "**bold** [docs](https://example.com/a)".into(),
        }),
        leaf(ViewNode::Button {
            label: "Pull".into(),
            action: "pull".into(),
            style: ButtonStyle::Primary,
        }),
        leaf(ViewNode::Empty {
            message: "Nothing here".into(),
        }),
        leaf(ViewNode::Progress {
            label: "Pulling".into(),
            value: Some(100),
        }),
        leaf(ViewNode::Progress {
            label: "Busy".into(),
            value: None,
        }),
    ];
    assert_eq!(tree(&items), Ok(expected));
    assert_eq!(tree(&json!([])), Ok(Vec::new()));
}

#[test]
fn a_row_keeps_its_parts_checked() {
    let full = json!({"kind": "row", "label": "web", "detail": "Up 2 hours", "icon": "box",
        "badge": "8080", "state": "git.added",
        "actions": [{"id": "restart:web", "label": "Restart"}]});
    let expected = ViewNode::Row(ViewRow {
        label: "web".into(),
        detail: Some("Up 2 hours".into()),
        icon: Some("box".into()),
        badge: Some("8080".into()),
        state: Some("git.added".into()),
        actions: vec![RowAction {
            id: "restart:web".into(),
            label: "Restart".into(),
        }],
    });
    assert_eq!(shown(full.clone()), expected);
    for name in ICONS {
        let mut row = full.clone();
        row["icon"] = json!(name);
        assert!(one(row).is_ok(), "{name}");
    }
    for name in STATES {
        let mut row = full.clone();
        row["state"] = json!(name);
        assert!(one(row).is_ok(), "{name}");
    }
    let mut odd = full.clone();
    odd["icon"] = json!("rocketship");
    assert_eq!(
        one(odd),
        Err("node 0: the icon \"rocketship\" is not one of Hive's".into())
    );
    let mut odd = full.clone();
    odd["state"] = json!("#ff0000");
    assert_eq!(
        one(odd),
        Err("node 0: the state \"#ff0000\" is not a colour of Hive's".into())
    );
    // At most 8 buttons; a badge of 32 characters.
    let button = |i: usize| json!({"id": format!("a{i}"), "label": "A"});
    let mut eight = full.clone();
    eight["actions"] = json!((0..8).map(button).collect::<Vec<_>>());
    assert!(one(eight.clone()).is_ok());
    eight["actions"] = json!((0..9).map(button).collect::<Vec<_>>());
    assert_eq!(
        one(eight),
        Err("node 0: a row has more than 8 buttons".into())
    );
    let mut badge = full.clone();
    badge["badge"] = json!("b".repeat(40));
    let ViewNode::Row(cut) = shown(badge) else {
        panic!("not a row");
    };
    assert_eq!(cut.badge, Some(format!("{}…", "b".repeat(31))));
    let mut bad = full;
    bad["actions"] = json!([{"id": "", "label": "A"}]);
    assert_eq!(
        one(bad),
        Err("node 0: the action \"\" is not 1 to 256 bytes of visible text".into())
    );
}

#[test]
fn texts_are_plain_lines_clipped_and_shown() {
    // Invisible characters are spaces; a text keeps its line ends, a label does not.
    assert_eq!(
        shown(text("a\u{202E}b\nc\td")),
        ViewNode::Text {
            text: "a b\nc d".into()
        }
    );
    assert_eq!(
        shown(json!({"kind": "section", "title": "a\nb\u{200B}c"})),
        ViewNode::Section {
            title: "a b c".into()
        }
    );
    // 1,024 characters kept; one more is cut, its last one `…`.
    let most = "é".repeat(TEXT_CHARS);
    assert_eq!(shown(text(&most)), ViewNode::Text { text: most.clone() });
    let over = format!("{most}x");
    let cut = format!("{}…", "é".repeat(TEXT_CHARS - 1));
    assert_eq!(shown(text(&over)), ViewNode::Text { text: cut.clone() });
    let empty = json!({"kind": "empty", "message": over});
    assert_eq!(shown(empty), ViewNode::Empty { message: cut });
    // Plain: Markdown and HTML in a text stay as written.
    let raw = "<script>x</script> [a](javascript:x)";
    assert_eq!(shown(text(raw)), ViewNode::Text { text: raw.into() });
}

#[test]
fn a_table_is_capped_by_rows_columns_and_cells() {
    let table = |columns: usize, rows: usize, cells: usize| {
        json!({"kind": "table",
            "columns": vec!["c"; columns],
            "rows": vec![vec!["v"; cells]; rows]})
    };
    assert!(one(table(TABLE_COLUMNS, TABLE_ROWS, TABLE_COLUMNS)).is_ok());
    assert_eq!(
        one(table(TABLE_COLUMNS + 1, 0, 0)),
        Err("node 0: a table has more than 32 columns".into())
    );
    assert_eq!(
        one(table(1, TABLE_ROWS + 1, 1)),
        Err("node 0: a table has more than 2000 rows".into())
    );
    assert_eq!(
        one(table(1, 1, 2)),
        Err("node 0: a table's row has more cells than it has columns".into())
    );
    let long =
        json!({"kind": "table", "columns": ["x".repeat(2000)], "rows": [["y\u{0}".repeat(600)]]});
    let ViewNode::Table { columns, rows } = shown(long) else {
        panic!("not a table");
    };
    assert_eq!(columns[0].chars().count(), TEXT_CHARS);
    assert!(rows[0][0].starts_with("y y "));
    assert_eq!(rows[0][0].chars().count(), TEXT_CHARS);
}

#[test]
fn buttons_and_progress_are_checked() {
    for style in ["normal", "primary", "danger"] {
        let button = json!({"kind": "button", "label": "Go", "action": "go", "style": style});
        assert!(one(button).is_ok());
    }
    let id = "a".repeat(ACTION_BYTES);
    let button = json!({"kind": "button", "label": "Go", "action": id, "style": "normal"});
    assert!(one(button).is_ok());
    for bad in [
        "a".repeat(ACTION_BYTES + 1),
        "a\u{0}".into(),
        "\u{202E}".into(),
    ] {
        let button = json!({"kind": "button", "label": "Go", "action": bad, "style": "normal"});
        assert!(
            one(button)
                .unwrap_err()
                .contains("is not 1 to 256 bytes of visible text")
        );
    }
    let progress = |value: u64| json!({"kind": "progress", "label": "p", "value": value});
    assert!(one(progress(100)).is_ok());
    assert_eq!(
        one(progress(101)),
        Err("node 0: a progress is past 100%".into())
    );
}

#[test]
fn markdown_links_only_to_https() {
    let md = |text: &str| one(json!({"kind": "markdown", "text": text}));
    for fine in [
        "[a](https://example.com)",
        "[a]( <HTTPS://example.com/x> \"t\")",
        "<https://example.com>",
        "[a][r]\n\n[r]: https://example.com",
        "[a](#top) [b](docs/x.md) [c](/abs)",
        "a < b and c > d, x[1]: see below",
        "<b>bold</b> stays as written",
        "plain javascript: words",
    ] {
        assert!(md(fine).is_ok(), "{fine}");
    }
    for (bad, link) in [
        ("[a](javascript:alert(1))", "javascript:alert(1"),
        ("[a]( JavaScript:x)", "JavaScript:x"),
        ("[a](<javascript:x>)", "javascript:x"),
        ("![i](data:image/png;base64,AA)", "data:image/png;base64,AA"),
        ("[f](file:///etc/passwd)", "file:///etc/passwd"),
        ("[h](http://example.com)", "http://example.com"),
        ("[m](mailto:a@b.c)", "mailto:a@b.c"),
        ("<javascript:alert(1)>", "javascript:alert(1)"),
        ("> [r]: vbscript:x", "vbscript:x"),
        ("[a](javascript&#58;x)", "javascript&#58;x"),
        ("[a](javascript\\:x)", "javascript\\:x"),
        ("[a](https:example.com)", "https:example.com"),
        ("[a](https)", ""),
    ] {
        if link.is_empty() {
            assert!(md(bad).is_ok(), "{bad}");
            continue;
        }
        let why = format!("node 0: its Markdown links to {link:?}: only https links open");
        assert_eq!(md(bad), Err(why), "{bad}");
    }
    // Clipped at 32 KiB, at a character, ending in `…`; its line ends and tabs kept.
    let long = "é".repeat(MARKDOWN_BYTES);
    let ViewNode::Markdown { text } = shown(json!({"kind": "markdown", "text": long})) else {
        panic!("not Markdown");
    };
    assert_eq!(text, format!("{}…", "é".repeat(MARKDOWN_BYTES / 2 - 2)));
    let exact = "a".repeat(MARKDOWN_BYTES);
    let ViewNode::Markdown { text } = shown(json!({"kind": "markdown", "text": exact})) else {
        panic!("not Markdown");
    };
    assert_eq!(text, "a".repeat(MARKDOWN_BYTES));
    let over = "a".repeat(MARKDOWN_BYTES + 1);
    let ViewNode::Markdown { text } = shown(json!({"kind": "markdown", "text": over})) else {
        panic!("not Markdown");
    };
    assert_eq!(text, format!("{}…", "a".repeat(MARKDOWN_BYTES - 3)));
    let kept = shown(json!({"kind": "markdown", "text": "a\n\tb\u{7}c"}));
    assert_eq!(
        kept,
        ViewNode::Markdown {
            text: "a\n\tb c".into()
        }
    );
    // A link past the cut is not read.
    let past = format!("{}[a](javascript:x)", "a".repeat(MARKDOWN_BYTES));
    assert!(md(&past).is_ok());
}

#[test]
fn a_render_past_a_limit_says_why() {
    // Nodes: 5,000 and no more.
    let nodes = |n: usize| render(&vec![(None, text("x")); n]);
    assert_eq!(tree(&nodes(NODE_LIMIT)).map(|n| n.len()), Ok(NODE_LIMIT));
    assert_eq!(
        tree(&nodes(NODE_LIMIT + 1)),
        Err("its view has more than 5000 nodes".into())
    );
    // Depth: 16 sections deep, and no deeper.
    let deep = |depth: u32| {
        let items: Vec<(Option<u32>, Json)> = (0..depth)
            .map(|i| {
                let parent = i.checked_sub(1);
                (parent, json!({"kind": "section", "title": "s"}))
            })
            .collect();
        render(&items)
    };
    let sixteen = tree(&deep(DEPTH_LIMIT as u32)).unwrap();
    assert_eq!(sixteen.len(), 1);
    assert_eq!(
        tree(&deep(DEPTH_LIMIT as u32 + 1)),
        Err("its view is more than 16 nodes deep".into())
    );
    // Its size: 256 KiB of JSON. Measured as sent: `[{"parent":null,"node":{…}}]`.
    let sized = |bytes: usize| {
        let frame = r#"[{"parent":null,"node":{"kind":"text","text":""}}]"#.len();
        render(&[(None, text(&"a".repeat(bytes - frame)))])
    };
    assert_eq!(
        serde_json::to_vec(&sized(VIEW_BYTES)).unwrap().len(),
        VIEW_BYTES
    );
    assert!(tree(&sized(VIEW_BYTES)).is_ok());
    assert_eq!(
        tree(&sized(VIEW_BYTES + 1)),
        Err("its view is larger than 256 KiB (262145 bytes)".into())
    );
    // A 10 MB render is refused by its size, before anything else is read.
    let huge = render(&[(None, text(&"a".repeat(10_000_000)))]);
    assert!(
        tree(&huge)
            .unwrap_err()
            .starts_with("its view is larger than 256 KiB")
    );
}

#[test]
fn a_node_comes_after_a_parent_that_may_hold_it() {
    let section = json!({"kind": "section", "title": "s"});
    let list = json!({"kind": "list"});
    assert_eq!(
        tree(&render(&[(Some(0), section.clone())])),
        Err("node 0's parent 0 is not before it".into())
    );
    assert_eq!(
        tree(&render(&[(None, section.clone()), (Some(5), text("x"))])),
        Err("node 1's parent 5 is not before it".into())
    );
    // A list holds rows only; a row, a text… hold nothing.
    assert_eq!(
        tree(&render(&[(None, list.clone()), (Some(0), text("x"))])),
        Err("node 0 cannot hold node 1".into())
    );
    assert!(tree(&render(&[(None, list), (Some(0), row("r"))])).is_ok());
    assert_eq!(
        tree(&render(&[(None, row("r")), (Some(0), row("s"))])),
        Err("node 0 cannot hold node 1".into())
    );
    assert!(tree(&render(&[(None, section.clone()), (Some(0), row("r"))])).is_ok());
    // Not a render at all.
    for junk in [json!("{\"x\":1}"), json!([{"parent": null}]), json!(null)] {
        let why = tree(&junk).unwrap_err();
        assert!(why.starts_with("its view is not one Hive reads: "), "{why}");
    }
}

#[test]
fn a_status_item_is_short_and_runs_its_own_commands() {
    let commands = ["show".to_owned()];
    let item = json!({"text": "3 up", "icon": "box", "tooltip": "Containers\nrunning",
        "state": "state.working", "command": "show"});
    assert_eq!(
        status(&item, &commands),
        Ok(StatusItem {
            text: "3 up".into(),
            icon: Some("box".into()),
            tooltip: Some("Containers\nrunning".into()),
            state: Some("state.working".into()),
            command: Some("show".into()),
        })
    );
    let long = json!({"text": "x".repeat(60), "icon": null, "tooltip": "t".repeat(300),
        "state": null, "command": null});
    let cut = status(&long, &[]).unwrap();
    assert_eq!(cut.text, format!("{}…", "x".repeat(STATUS_CHARS - 1)));
    assert_eq!(cut.tooltip.unwrap().chars().count(), TOOLTIP_CHARS);
    let exact = json!({"text": "x".repeat(48), "icon": null, "tooltip": null, "state": null, "command": null});
    assert_eq!(status(&exact, &[]).unwrap().text, "x".repeat(48));
    let mut other = item.clone();
    other["command"] = json!("rm");
    assert_eq!(
        status(&other, &commands),
        Err("its status runs \"rm\", none of its commands".into())
    );
    let mut odd = item.clone();
    odd["icon"] = json!("nope");
    assert_eq!(
        status(&odd, &commands),
        Err("the icon \"nope\" is not one of Hive's".into())
    );
    let mut odd = item;
    odd["state"] = json!("red");
    assert_eq!(
        status(&odd, &commands),
        Err("the state \"red\" is not a colour of Hive's".into())
    );
    let why = status(&json!([]), &commands).unwrap_err();
    assert!(
        why.starts_with("its status is not one Hive reads: "),
        "{why}"
    );
}

#[test]
fn an_action_the_app_asks_is_checked_as_a_plugins() {
    assert_eq!(action_id("restart:web".into()), Ok("restart:web".into()));
    assert!(action_id("a".repeat(ACTION_BYTES + 1)).is_err());
}

/// `src/shell/pluginNames.json`: the icons and state colours the app draws for a plugin, written
/// from [`ICONS`] and [`STATES`] (its tests check the app has each). Rewritten when stale.
#[test]
fn the_apps_names_are_these() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src/shell/pluginNames.json"
    );
    let before = std::fs::read_to_string(path).unwrap_or_default();
    let names = json!({"icons": ICONS.to_vec(), "states": STATES.to_vec()});
    let now = serde_json::to_string_pretty(&names).unwrap() + "\n";
    std::fs::write(path, &now).unwrap();
    assert!(
        before == now,
        "{path} was stale and has been rewritten: commit it"
    );
}

#[test]
fn markdown_links_are_read_in_one_pass_within_their_limits() {
    let md = |text: String| one(json!({"kind": "markdown", "text": text}));
    let why = |link: &str| {
        Err(format!(
            "node 0: its Markdown links to {link:?}: only https links open"
        ))
    };
    // A node of nothing but `](` (the security review's): refused at once, by its first link's
    // length or by its count.
    for text in [
        "](".repeat(16_384),
        "]:".repeat(16_384),
        "<a".repeat(16_384),
    ] {
        let started = std::time::Instant::now();
        let why = md(text).unwrap_err();
        assert!(why.starts_with("node 0: its Markdown has "), "{why}");
        assert!(started.elapsed() < std::time::Duration::from_millis(500));
    }
    // The costliest node that passes: 1,023 links, all ending at its last `)`. A scan per link
    // reads half a million bytes there; checked in one pass, it costs about what a node of no
    // link does.
    let costly = "](".repeat(LINK_LIMIT - 1) + ")";
    let plain = "a".repeat(costly.len());
    let checked = |text: &str| {
        let started = std::time::Instant::now();
        for _ in 0..100 {
            assert_eq!(links(text), Ok(()));
        }
        started.elapsed()
    };
    let (costly_took, plain_took) = (checked(&costly), checked(&plain));
    let bound = plain_took * 4 + std::time::Duration::from_millis(20);
    assert!(costly_took < bound, "{costly_took:?} for {plain_took:?}");
    // As many as 256 KiB holds, in one render: all passed.
    let node = json!({"kind": "markdown", "text": costly});
    let fits = VIEW_BYTES / (render(&[(None, node.clone())]).to_string().len()) - 1;
    let items: Vec<(Option<u32>, Json)> = vec![(None, node); fits];
    assert_eq!(tree(&render(&items)).map(|nodes| nodes.len()), Ok(fits));
    // 1,024 links, and no more.
    let link = "[a](https://e.com) ";
    assert!(md(link.repeat(LINK_LIMIT)).is_ok());
    assert!(md(link.repeat(LINK_LIMIT + 1)).is_err());
    // A link is read 2,048 bytes far, and no farther: past it, refused, however it ends.
    let far = |bytes: usize| format!("[a](https://e.com/{})", "x".repeat(bytes - 14));
    assert!(md(far(LINK_BYTES)).is_ok());
    assert_eq!(
        md(far(LINK_BYTES + 1)),
        Err("node 0: its Markdown has a link longer than 2048 bytes".into())
    );
    // Blanks before it count too: past 2,048 bytes of them, any link is refused (none is ever
    // read as empty), whether inline, an image's, a reference's or in `<…>`.
    let blanks = format!("[a]({}https://e.com)", " ".repeat(LINK_BYTES));
    assert!(md(blanks).is_err());
    let blanks = format!("[a]({}https://e.com)", " ".repeat(10));
    assert!(md(blanks).is_ok());
    let long = Err(format!(
        "node 0: its Markdown has a link longer than {LINK_BYTES} bytes"
    ));
    for blanks in [
        " ".repeat(LINK_BYTES + 1),
        " ".repeat(4000),
        "\t".repeat(LINK_BYTES + 1),
        format!("{}\n{}", " ".repeat(LINK_BYTES), " ".repeat(10)),
    ] {
        for shape in [
            "[a]({}javascript:x)",
            "![i]({}javascript:x)",
            "[r]:{}javascript:x",
        ] {
            let text = shape.replace("{}", &blanks);
            assert_eq!(md(text), long, "{shape}");
        }
        assert_eq!(md(format!("[a]({blanks}<javascript:x>)")), long);
        // Blanks and nothing after them: refused as well.
        assert_eq!(md(format!("[a]({blanks}")), long);
    }
    // Up to the limit, blanks then a link: read, and checked.
    let near = format!("[a]({}javascript:x)", " ".repeat(LINK_BYTES - 12));
    assert_eq!(md(near), why("javascript:x"));
    let near = format!("[a]({}<javascript:x>)", " ".repeat(LINK_BYTES - 13));
    assert_eq!(md(near), why("javascript:x"));
    // An autolink ends at a blank, a `<` or a `>`.
    assert_eq!(
        md("see <javascript:x and more".to_owned()),
        why("javascript:x")
    );
    assert_eq!(md("<abc<javascript:x>".to_owned()), why("javascript:x"));
    assert_eq!(md("[a](javascript:x\tb)".to_owned()), why("javascript:x"));
    // An inline destination ends at a blank, a `)` or a `>`; one in `<…>` at its `>` only.
    assert_eq!(md("[a](javascript:x y)".to_owned()), why("javascript:x"));
    assert_eq!(md("[a](javascript:x\ny)".to_owned()), why("javascript:x"));
    assert_eq!(md("[a](javascript:x>y)".to_owned()), why("javascript:x"));
    assert_eq!(md("[a](javascript:x)y)".to_owned()), why("javascript:x"));
    assert_eq!(
        md("[a](<java\tscript:x>)".to_owned()),
        why("java\tscript:x")
    );
    assert_eq!(md("[a](<x y:z> b)".to_owned()), why("x y:z"));
    assert_eq!(md("[a](<x)y:z>)".to_owned()), why("x)y:z"));
    assert!(md("[a](<https://e.com/a b>)".to_owned()).is_ok());
    // A scheme is what comes before a `:` ahead of any `/`; a `&` or `\\` there may spell one.
    assert!(md("[a](a/b:c)".to_owned()).is_ok());
    assert!(md("see [docs]: docs".to_owned()).is_ok());
    assert!(md("[a](a/b&c\\d)".to_owned()).is_ok());
    assert_eq!(md("[a](a&b/c)".to_owned()), why("a&b/c"));
    assert_eq!(md("[a](a\\b/c)".to_owned()), why("a\\b/c"));
    assert_eq!(md("[a](https:/x)".to_owned()), why("https:/x"));
    assert_eq!(md("[a](HTTPS:x)".to_owned()), why("HTTPS:x"));
    // The first link refused is the one said.
    assert_eq!(
        md("[a](https://e.com) [b](data:x) [c](file:y)".to_owned()),
        why("data:x")
    );
    // A `<` before something other than a letter is no autolink.
    assert!(md("a <1 and < b and <".to_owned()).is_ok());
    assert!(md(format!("<{}", "a".repeat(LINK_BYTES + 5))).is_err());
}

#[test]
fn buttons_and_status_items_need_a_label() {
    let button =
        |label: &str| json!({"kind": "button", "label": label, "action": "go", "style": "normal"});
    assert_eq!(
        one(button(" \u{200B} ")),
        Err("node 0: a button has no label".into())
    );
    assert!(one(button("Go")).is_ok());
    let row = json!({"kind": "row", "label": "web", "detail": null, "icon": null, "badge": null,
        "state": null, "actions": [{"id": "a", "label": ""}]});
    assert_eq!(one(row), Err("node 0: a row's button has no label".into()));
    // A status item with no text: shown by its icon alone, named by its tooltip; else refused.
    let item = |icon: Json, tooltip: Json| {
        status(
            &json!({"text": " \u{200B}", "icon": icon, "tooltip": tooltip, "state": null,
                "command": null}),
            &[],
        )
    };
    let refused = Err("its status has no text, nor an icon with a tooltip".into());
    assert_eq!(item(Json::Null, Json::Null), refused);
    assert_eq!(item(json!("box"), Json::Null), refused);
    assert_eq!(item(json!("box"), json!(" \u{200B}\n")), refused);
    assert_eq!(item(Json::Null, json!("3 running")), refused);
    let shown = item(json!("box"), json!("3 running")).unwrap();
    assert_eq!(
        (shown.text, shown.icon, shown.tooltip),
        (String::new(), Some("box".into()), Some("3 running".into()))
    );
}

/// `docs/plugins.md`, the plugin authors' documentation (31.2j).
const DOCS: &str = include_str!("../../../../../docs/plugins.md");

/// `n` as the docs write it: `5,000`.
fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// What `docs` should say of each cap a render or a status item is checked against, and of
/// every icon and state, that it does not.
fn caps_not_in(docs: &str) -> Vec<String> {
    let caps = [
        format!("{} nodes", thousands(NODE_LIMIT)),
        format!("{DEPTH_LIMIT} deep"),
        format!("{} KiB as JSON", VIEW_BYTES >> 10),
        format!("clipped at {} characters", thousands(TEXT_CHARS)),
        format!("a short badge ({BADGE_CHARS} characters)"),
        format!("Markdown, at most {} KiB", MARKDOWN_BYTES >> 10),
        format!("more than {} links", thousands(LINK_LIMIT)),
        format!("longer than {} bytes", thousands(LINK_BYTES)),
        format!("at most {} rows", thousands(TABLE_ROWS)),
        format!("Column headings (at most {TABLE_COLUMNS})"),
        format!("up to {ROW_ACTIONS} buttons"),
        format!("1–{ACTION_BYTES} bytes"),
        format!("a text ({STATUS_CHARS} characters"),
        format!("a tooltip ({TOOLTIP_CHARS} characters"),
        format!("at most {} times a second", crate::plugins::shown::RENDERS),
    ];
    let names = ICONS.iter().chain(&STATES).map(|name| format!("`{name}`"));
    caps.into_iter()
        .chain(names)
        .filter(|said| !docs.contains(said.as_str()))
        .collect()
}

#[test]
fn the_docs_give_every_cap_icon_and_state() {
    assert_eq!(thousands(32), "32");
    assert_eq!(thousands(1024), "1,024");
    assert_eq!(thousands(1_234_567), "1,234,567");
    assert_eq!(caps_not_in(DOCS), Vec::<String>::new());
    // A cap the docs give otherwise, or an icon they leave out, is missed.
    let other = DOCS.replace("more than 1,024 links", "more than 512 links");
    assert_eq!(caps_not_in(&other), ["more than 1,024 links"]);
    let other = DOCS.replace("`x-circle`", "x-circle");
    assert_eq!(caps_not_in(&other), ["`x-circle`"]);
}

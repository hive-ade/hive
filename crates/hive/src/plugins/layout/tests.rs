use std::path::PathBuf;

use hive_protocol::plugin::{Contributions, Permissions, PluginInfo};
use serde_json::json;

use super::*;
use crate::plugins::Sent;

/// A usable plugin `id` whose manifest has `extra`'s keys, switched on or not.
fn plugin(id: &str, extra: Json, enabled: bool) -> Plugin {
    let mut json = json!({"schema": 1, "api": "1.0", "id": id, "name": id, "version": "1.0.0"});
    for (key, value) in extra.as_object().unwrap() {
        json[key] = value.clone();
    }
    let (manifest, problems) = manifest::parse(json.to_string().as_bytes());
    assert_eq!(problems, Vec::<String>::new());
    Plugin {
        dir: PathBuf::new(),
        manifest,
        grammars: Vec::new(),
        bounded: true,
        info: PluginInfo {
            id: id.into(),
            name: id.into(),
            version: "1.0.0".into(),
            description: String::new(),
            source: None,
            enabled,
            usable: true,
            permissions: Permissions::default(),
            granted: Permissions::default(),
            contributes: Contributions::default(),
            adds: String::new(),
            asks: Vec::new(),
            commands: Vec::new(),
            stopped: None,
            withdrawn: None,
            listed: false,
            views: Vec::new(),
            status: Vec::new(),
        },
    }
}

fn catalog(plugins: Vec<Plugin>) -> Catalog {
    Catalog {
        plugins,
        problems: Vec::new(),
        languages: Default::default(),
        grammars: Vec::new(),
        read: 0,
    }
}

/// What `resolve` sends: the slots, the changes as `(id, by, to, order)` and the problems.
type Resolved = (
    BTreeMap<String, Vec<String>>,
    Vec<(String, String, Option<String>, u64)>,
    Vec<String>,
);

fn resolved(catalog: &Catalog, user: Json) -> Resolved {
    let Control::Layout {
        slots,
        changes,
        problems,
    } = resolve(catalog, &user)
    else {
        unreachable!()
    };
    let changes = changes
        .into_iter()
        .map(|c| (c.id, c.by, c.to, c.order))
        .collect();
    (slots, changes, problems)
}

/// Each slot's elements by default.
fn defaults() -> BTreeMap<String, Vec<String>> {
    let slot = |name: &str, ids: &[&str]| {
        let ids = ids.iter().map(|id| (*id).to_owned()).collect();
        (name.to_owned(), ids)
    };
    [
        slot("titlebar.left", &[]),
        slot(
            "titlebar.right",
            &["titlebar.presence", "titlebar.update", "titlebar.pending"],
        ),
        slot("statusbar.left", &["statusbar.connection"]),
        slot(
            "statusbar.right",
            &[
                "statusbar.joined",
                "statusbar.account",
                "statusbar.usage",
                "statusbar.version",
            ],
        ),
        slot(
            "panel.rail",
            &[
                "panel.files",
                "panel.changes",
                "panel.comments",
                "panel.scripts",
                "panel.references",
                "panel.pulls",
                "panel.actions",
                "panel.sessions",
            ],
        ),
    ]
    .into()
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

fn change(
    id: &str,
    by: &str,
    to: Option<&str>,
    order: u64,
) -> (String, String, Option<String>, u64) {
    (id.into(), by.into(), to.map(Into::into), order)
}

#[test]
fn every_element_starts_in_its_own_slot() {
    let none = catalog(Vec::new());
    assert_eq!(resolved(&none, json!([])), (defaults(), vec![], vec![]));
    // Every slot is sent, an empty one too, and every element of Hive's is in one.
    let (slots, ..) = resolved(&none, json!([]));
    let sent: BTreeSet<&str> = slots.keys().map(String::as_str).collect();
    assert_eq!(sent, BTreeSet::from(SLOTS));
    let placed: usize = slots.values().map(Vec::len).sum();
    assert_eq!(placed, ELEMENTS.len());
}

#[test]
fn the_user_hides_and_moves_elements() {
    let none = catalog(Vec::new());
    let user = json!([
        {"hide": "titlebar.update"},
        {"move": "statusbar.version", "to": "statusbar.left", "order": 0},
        {"move": "titlebar.pending", "to": "titlebar.left"},
    ]);
    let (slots, changes, problems) = resolved(&none, user);
    let mut want = defaults();
    want.insert("titlebar.left".into(), ids(&["titlebar.pending"]));
    want.insert("titlebar.right".into(), ids(&["titlebar.presence"]));
    want.insert(
        "statusbar.left".into(),
        ids(&["statusbar.version", "statusbar.connection"]),
    );
    want.insert(
        "statusbar.right".into(),
        ids(&["statusbar.joined", "statusbar.account", "statusbar.usage"]),
    );
    assert_eq!(slots, want);
    // In the elements' order, each by the user (no plugin).
    assert_eq!(
        changes,
        [
            change("titlebar.update", "", None, 0),
            change("titlebar.pending", "", Some("titlebar.left"), 0),
            change("statusbar.version", "", Some("statusbar.left"), 0),
        ]
    );
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn order_is_a_place_in_the_slot() {
    let none = catalog(Vec::new());
    let rail = |user: Json| resolved(&none, user).0["panel.rail"].clone();
    // Second, in its own slot.
    assert_eq!(
        rail(json!([{"move": "panel.sessions", "to": "panel.rail", "order": 1}])),
        ids(&[
            "panel.files",
            "panel.sessions",
            "panel.changes",
            "panel.comments",
            "panel.scripts",
            "panel.references",
            "panel.pulls",
            "panel.actions",
        ])
    );
    // Past the end: the last; first stays first.
    assert_eq!(
        rail(json!([
            {"move": "panel.files", "to": "panel.rail", "order": 99},
            {"move": "panel.changes", "to": "panel.rail", "order": 7},
        ])),
        ids(&[
            "panel.comments",
            "panel.scripts",
            "panel.references",
            "panel.pulls",
            "panel.actions",
            "panel.sessions",
            "panel.changes",
            "panel.files",
        ])
    );
    // Two at the same place: the one moved first comes first, at the end too.
    let left = |user: Json| resolved(&none, user).0["statusbar.left"].clone();
    assert_eq!(
        left(json!([
            {"move": "statusbar.usage", "to": "statusbar.left", "order": 1},
            {"move": "statusbar.version", "to": "statusbar.left", "order": 1},
            {"move": "statusbar.joined", "to": "statusbar.left", "order": 0},
        ])),
        ids(&[
            "statusbar.joined",
            "statusbar.usage",
            "statusbar.version",
            "statusbar.connection",
        ])
    );
    assert_eq!(
        left(json!([
            {"move": "statusbar.usage", "to": "statusbar.left", "order": 50},
            {"move": "statusbar.version", "to": "statusbar.left", "order": 50},
        ])),
        ids(&[
            "statusbar.connection",
            "statusbar.usage",
            "statusbar.version"
        ])
    );
    // Exactly at the end: after the last one there.
    assert_eq!(
        left(json!([{"move": "statusbar.version", "to": "statusbar.left", "order": 1}])),
        ids(&["statusbar.connection", "statusbar.version"])
    );
}

#[test]
fn plugins_merge_in_id_order_and_the_user_wins() {
    let a = plugin(
        "a",
        json!({"layout": [
            {"hide": "titlebar.pending"},
            {"move": "statusbar.version", "to": "statusbar.left"},
            {"hide": "panel.pulls"},
        ]}),
        true,
    );
    let b = plugin(
        "b",
        json!({"layout": [
            {"move": "titlebar.pending", "to": "titlebar.left"},
            {"hide": "panel.actions"},
        ]}),
        true,
    );
    // Switched off: none of its changes.
    let c = plugin("c", json!({"layout": [{"hide": "panel.files"}]}), false);
    let both = catalog(vec![a, b, c]);
    let user = json!([
        {"hide": "statusbar.version"},
        {"move": "panel.pulls", "to": "panel.rail", "order": 0},
    ]);
    let (slots, changes, problems) = resolved(&both, user);
    assert_eq!(slots["titlebar.left"], ids(&["titlebar.pending"]));
    assert_eq!(slots["statusbar.left"], ids(&["statusbar.connection"]));
    assert!(!slots["statusbar.right"].contains(&"statusbar.version".to_owned()));
    assert_eq!(slots["panel.rail"][0], "panel.pulls");
    assert!(slots["panel.rail"].contains(&"panel.files".to_owned()));
    assert!(!slots["panel.rail"].contains(&"panel.actions".to_owned()));
    assert_eq!(
        changes,
        [
            change("titlebar.pending", "b", Some("titlebar.left"), 0),
            change("statusbar.version", "", None, 0),
            change("panel.pulls", "", Some("panel.rail"), 0),
            change("panel.actions", "b", None, 0),
        ]
    );
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn plugin_views_and_status_items_are_elements() {
    let views = json!([
        {"id": "containers", "label": "Containers", "icon": "box", "place": "panel"},
        {"id": "logs", "label": "Logs", "icon": "box", "place": "tab"},
    ]);
    let status = json!([{"id": "running", "side": "left"}, {"id": "count", "side": "right"}]);
    let docker = plugin("docker", json!({"views": views, "status": status}), true);
    let off = plugin(
        "off",
        json!({"status": [{"id": "s", "side": "left"}]}),
        false,
    );
    let all = catalog(vec![docker, off]);
    let (slots, ..) = resolved(&all, json!([]));
    let rail = &slots["panel.rail"];
    assert_eq!(rail.last().unwrap(), "docker.containers");
    assert_eq!(rail.len(), 9);
    assert_eq!(
        slots["statusbar.left"],
        ids(&["statusbar.connection", "docker.running"])
    );
    assert_eq!(slots["statusbar.right"].last().unwrap(), "docker.count");
    // Moved and hidden as Hive's are; a tab view, or a plugin off, is not in the layout.
    let user = json!([
        {"move": "docker.running", "to": "statusbar.right", "order": 0},
        {"hide": "docker.containers"},
        {"hide": "docker.logs"},
        {"hide": "off.s"},
        {"move": "docker.running", "to": "titlebar.left"},
    ]);
    let (slots, changes, problems) = resolved(&all, user);
    assert_eq!(slots["statusbar.right"][0], "docker.running");
    assert!(!slots["panel.rail"].contains(&"docker.containers".to_owned()));
    assert_eq!(changes.len(), 2);
    assert_eq!(
        problems,
        [
            "layout[2].hide: docker.logs is a tab view, which has no place in the layout",
            "layout[3].hide: no plugin in use has off.s",
            "layout[4].to: docker.running goes in statusbar.left or statusbar.right only (got \"titlebar.left\")",
        ]
    );
}

#[test]
fn the_users_changes_that_cant_be_made_are_refused() {
    let none = catalog(Vec::new());
    let problems = |user: Json| resolved(&none, user).2;
    assert_eq!(
        problems(json!([
            {"hide": "titlebar.brand"},
            {"move": "statusbar.version", "to": "statusbar.middle"},
            {"move": "statusbar.version", "to": "titlebar.left"},
            {"move": "panel.files", "to": "statusbar.left"},
            {"move": "titlebar.update", "to": "panel.rail"},
            {"hide": "statusbar.connection"},
            {"move": "statusbar.connection", "to": "statusbar.right"},
            {"hide": "docker.containers"},
            {"hide": "Bad"},
            {"hide": "titlebar.update", "to": "x"},
        ])),
        [
            "layout[8].hide must be an element's or a slot's id, like \"statusbar.version\" (got \"Bad\")",
            "layout[9].to is not a key of a layout change",
            "layout[0].hide: titlebar.brand is not an element that can be hidden or moved",
            "layout[1].to must be a slot: titlebar.left, titlebar.right, statusbar.left, statusbar.right or panel.rail (got \"statusbar.middle\")",
            "layout[2].to: statusbar.version goes in statusbar.left or statusbar.right only (got \"titlebar.left\")",
            "layout[3].to: panel.files goes in panel.rail only (got \"statusbar.left\")",
            "layout[4].to: titlebar.update goes in titlebar.left or titlebar.right only (got \"panel.rail\")",
            "layout[5].hide: statusbar.connection may be moved, but never hidden",
            "layout[7].hide: no plugin in use has docker.containers",
        ]
    );
    // The connection moved: allowed. Nothing refused changes nothing.
    let (slots, changes, _) = resolved(
        &none,
        json!([{"hide": "statusbar.connection"}, {"move": "statusbar.connection", "to": "statusbar.right"}]),
    );
    assert_eq!(slots["statusbar.left"], Vec::<String>::new());
    assert_eq!(slots["statusbar.right"][0], "statusbar.connection");
    assert_eq!(changes.len(), 1);
    // Not a list.
    assert_eq!(
        problems(json!({"hide": "titlebar.update"})),
        ["layout must be a list of changes (got {\"hide\":\"titlebar.update\"})"]
    );
    // At most 64 read.
    let many: Vec<Json> = (0..65)
        .map(|_| json!({"hide": "titlebar.update"}))
        .collect();
    assert_eq!(
        problems(json!(many)),
        ["layout holds 65 changes: only the first 64 are used"]
    );
    assert_eq!(problems(json!(many[..64])), Vec::<String>::new());
    // Problems are capped, then counted.
    let keys: serde_json::Map<String, Json> = (0..40)
        .map(|i| (format!("k{i}"), json!(1)))
        .chain([("hide".to_owned(), json!("titlebar.update"))])
        .collect();
    let capped = problems(json!([keys]));
    assert_eq!(capped.len(), 33);
    assert_eq!(capped[32], "… and 8 more");
    let mut over: Vec<Json> = (0..64)
        .map(|_| json!({"hide": "titlebar.update"}))
        .collect();
    over.push(json!({"hide": "titlebar.pending"}));
    let (slots, ..) = resolved(&none, json!(over));
    assert!(slots["titlebar.right"].contains(&"titlebar.pending".to_owned()));
}

#[test]
fn a_manifest_names_known_elements_and_slots() {
    let problems = |layout: Json| {
        let views = json!([
            {"id": "list", "label": "L", "icon": "box", "place": "panel"},
            {"id": "tab", "label": "T", "icon": "box", "place": "tab"},
        ]);
        let json = json!({"schema": 1, "api": "1.0", "id": "dock", "name": "D", "version": "1.0.0",
            "views": views, "status": [{"id": "n", "side": "left"}], "layout": layout});
        manifest::parse(json.to_string().as_bytes()).1
    };
    let fine = json!([
        {"hide": "titlebar.pending"},
        {"move": "dock.list", "to": "panel.rail"},
        {"move": "dock.n", "to": "statusbar.right"},
        // Another plugin's: checked once the plugins in use are known.
        {"hide": "other.thing"},
    ]);
    assert_eq!(problems(fine), Vec::<String>::new());
    assert_eq!(
        problems(json!([
            {"hide": "dock.missing"},
            {"hide": "dock.tab"},
            {"move": "dock.n", "to": "panel.rail"},
            {"hide": "statusbar.connection"},
            {"hide": "panel.nothing"},
            {"move": "titlebar.update", "to": "nowhere"},
        ])),
        [
            "hive-plugin.json: layout[0].hide: this plugin has no panel view or status item dock.missing",
            "hive-plugin.json: layout[1].hide: dock.tab is a tab view, which has no place in the layout",
            "hive-plugin.json: layout[2].to: dock.n goes in statusbar.left or statusbar.right only (got \"panel.rail\")",
            "hive-plugin.json: layout[3].hide: statusbar.connection may be moved, but never hidden",
            "hive-plugin.json: layout[4].hide: panel.nothing is not an element that can be hidden or moved",
            "hive-plugin.json: layout[5].to must be a slot: titlebar.left, titlebar.right, statusbar.left, statusbar.right or panel.rail (got \"nowhere\")",
        ]
    );
}

#[test]
fn another_plugins_element_is_refused_while_no_plugin_in_use_has_it() {
    let mover = || {
        plugin(
            "mover",
            json!({"layout": [{"hide": "titlebar.pending"}, {"move": "dock.n", "to": "statusbar.right"}]}),
            true,
        )
    };
    let dock = |enabled| {
        plugin(
            "dock",
            json!({"status": [{"id": "n", "side": "left"}]}),
            enabled,
        )
    };
    let off = catalog(vec![dock(false), mover()]);
    let refused = problems(&off);
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].plugin, "mover");
    assert_eq!(
        refused[0].message,
        "hive-plugin.json: layout[1].move: no plugin in use has dock.n"
    );
    // Its other changes are made.
    let (slots, changes, problems_of_user) = resolved(&off, json!([]));
    assert!(!slots["titlebar.right"].contains(&"titlebar.pending".to_owned()));
    assert_eq!(changes, [change("titlebar.pending", "mover", None, 0)]);
    assert_eq!(problems_of_user, Vec::<String>::new());
    // With the other plugin in use, it is made.
    let on = catalog(vec![dock(true), mover()]);
    assert_eq!(problems(&on), Vec::new());
    let (slots, ..) = resolved(&on, json!([]));
    assert_eq!(slots["statusbar.right"][0], "dock.n");
}

#[test]
fn lists_in_words() {
    assert_eq!(or(&[]), "");
    assert_eq!(or(&["a"]), "a");
    assert_eq!(or(&["a", "b"]), "a or b");
    assert_eq!(or(&["a", "b", "c"]), "a, b or c");
    assert_eq!(plugin_of("dock.n"), Some("dock"));
    for not in [
        "panel.files",
        "titlebar.x",
        "statusbar.x",
        "dock",
        "dock.",
        ".n",
        "a.b.c",
    ] {
        assert_eq!(plugin_of(not), None, "{not}");
    }
}

#[test]
fn sent_tells_the_layout_only_when_it_changed() {
    let user = json!([{"hide": "titlebar.update"}]);
    let mut sent = Sent::new(&user);
    let [.., layout] = sent.messages();
    assert_eq!(*layout, resolve(&catalog(Vec::new()), &user));
    assert_eq!(sent.relayout(&user), None);
    let shown = sent.relayout(&json!([])).unwrap();
    assert_eq!(shown, resolve(&catalog(Vec::new()), &json!([])));
    assert_eq!(*sent.messages()[3], shown);
    assert_eq!(sent.relayout(&json!([])), None);
    // A plugin read again that changes it: sent with the list.
    let hider = plugin("hider", json!({"layout": [{"hide": "panel.files"}]}), true);
    let changed = sent.update(catalog(vec![hider]), &json!([]));
    assert_eq!(changed.len(), 2, "{changed:?}");
    assert!(matches!(&changed[1], Control::Layout { changes, .. } if changes.len() == 1));
    assert_eq!(
        Sent::default().messages()[3],
        Sent::new(&json!([])).messages()[3]
    );
}

#[test]
fn hives_element_prefixes_are_never_a_plugins_id() {
    for id in RESERVED {
        let json = json!({"schema": 1, "api": "1.0", "id": id, "name": "P", "version": "1.0.0"});
        let (manifest, problems) = manifest::parse(json.to_string().as_bytes());
        assert_eq!(
            problems,
            [format!(
                "hive-plugin.json: id {id} is Hive's own: titlebar, statusbar, panel are reserved"
            )]
        );
        assert_eq!(manifest.unwrap().id, "");
    }
    // An element named as a plugin of one of them is not a plugin's: Hive has no such element.
    let none = catalog(Vec::new());
    assert_eq!(
        resolved(&none, json!([{"hide": "panel.extra"}])).2,
        ["layout[0].hide: panel.extra is not an element that can be hidden or moved"]
    );
}

#[test]
fn a_plugins_refused_changes_are_capped_as_its_other_problems() {
    let many: Vec<Json> = (0..40)
        .map(|i| json!({"hide": format!("gone.v{i}")}))
        .collect();
    let mover = plugin("mover", json!({ "layout": many }), true);
    let refused = problems(&catalog(vec![mover]));
    assert_eq!(refused.len(), 33);
    assert!(refused.iter().all(|p| p.plugin == "mover"));
    assert_eq!(
        refused[0].message,
        "hive-plugin.json: layout[0].hide: no plugin in use has gone.v0"
    );
    assert_eq!(refused[32].message, "… and 8 more");
}

#[test]
fn a_plugin_moves_the_teammates_and_update_elements_but_never_hides_them() {
    // 32.7's Q16: that a teammate is present or joined, and that an update waits, stay shown.
    let kept = ["titlebar.presence", "titlebar.update", "statusbar.joined"];
    let manifest = |layout: Json| {
        let json = json!({"schema": 1, "api": "1.0", "id": "dock", "name": "D",
            "version": "1.0.0", "layout": layout});
        manifest::parse(json.to_string().as_bytes())
    };
    for id in kept {
        let (read, problems) = manifest(json!([{ "hide": id }]));
        assert_eq!(
            problems,
            [format!(
                "hive-plugin.json: layout[0].hide: {id} may be moved by a plugin, but never hidden"
            )]
        );
        assert_eq!(read.unwrap().layout, []);
    }
    // Moved: allowed, in the manifest and once merged.
    let moves = json!([
        {"move": "titlebar.presence", "to": "titlebar.left"},
        {"move": "titlebar.update", "to": "titlebar.left", "order": 1},
        {"move": "statusbar.joined", "to": "statusbar.left"},
    ]);
    assert_eq!(manifest(moves.clone()).1, Vec::<String>::new());
    let mover = plugin("mover", json!({ "layout": moves }), true);
    let (slots, changes, _) = resolved(&catalog(vec![mover]), json!([]));
    assert_eq!(
        slots["titlebar.left"],
        ids(&["titlebar.presence", "titlebar.update"])
    );
    assert_eq!(slots["statusbar.left"][0], "statusbar.joined");
    assert_eq!(changes.len(), 3);
    // A plugin's hide that reached the merge is refused there too: none is made.
    let mut hider = plugin("hider", json!({}), true);
    let hides = kept.map(|id| Layout::Hide { id: id.into() });
    hider.manifest.as_mut().unwrap().layout = hides.to_vec();
    let hiders = catalog(vec![hider]);
    let (slots, changes, _) = resolved(&hiders, json!([]));
    assert_eq!(slots, defaults());
    assert_eq!(changes, []);
    assert_eq!(problems(&hiders).len(), 3);
    // The user's own layout hides them: they are the user's to hide.
    let user = json!(kept.map(|id| json!({ "hide": id })));
    let (slots, changes, problems) = resolved(&catalog(Vec::new()), user);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(changes.len(), 3);
    assert_eq!(slots["titlebar.right"], ids(&["titlebar.pending"]));
    assert!(!slots["statusbar.right"].contains(&"statusbar.joined".to_owned()));
    // The connection is no one's to hide.
    let connection = json!([{"hide": "statusbar.connection"}]);
    assert_eq!(
        resolved(&catalog(Vec::new()), connection).2,
        ["layout[0].hide: statusbar.connection may be moved, but never hidden"]
    );
}

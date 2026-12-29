use std::collections::BTreeMap;
use std::path::Path;

use hive_protocol::theme::{Appearance, ContrastWarning, ResolvedTheme, Shown, ThemePlugin};
use hive_protocol::{AppearanceSettings, Control};
use serde_json::json;

use super::keys::{self, Kind, Out};
use super::*;

/// A folder holding `files` (name → contents).
fn folder(files: &[(&str, String)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (name, contents) in files {
        std::fs::write(dir.path().join(name), contents).unwrap();
    }
    dir
}

/// The catalog of a folder holding one `dusk.json`.
fn dusk(theme: serde_json::Value) -> (tempfile::TempDir, Catalog) {
    let dir = folder(&[("dusk.json", theme.to_string())]);
    let catalog = Catalog::read(dir.path());
    (dir, catalog)
}

fn resolve(catalog: &Catalog, id: &str) -> ResolvedTheme {
    catalog.resolve(id, Appearance::Dark)
}

fn builtin_values(id: &str) -> BTreeMap<&'static str, Value> {
    let index = builtin(id).unwrap();
    parse(id, &format!("{id}.json"), BUILTINS[index].1.as_bytes())
        .unwrap()
        .values
}

/// The custom properties of the rule of `src/styles.css` whose selector is `selector`, as the
/// theme writes them (hex and `rgba(…)` as `#rrggbb[aa]`).
fn css(selector: &str) -> BTreeMap<String, String> {
    let sheet = include_str!("../../../../src/styles.css");
    let start = sheet.find(&format!("\n{selector} {{\n")).unwrap();
    let body = &sheet[start..start + sheet[start..].find("\n}").unwrap()];
    let mut vars = BTreeMap::new();
    for line in body.lines() {
        let Some((name, value)) = line.trim().split_once(": ") else {
            continue;
        };
        let value = value.split(';').next().unwrap().trim();
        let written = match value.strip_prefix("rgba(") {
            Some(rgba) => {
                let parts: Vec<f64> = rgba
                    .trim_end_matches(')')
                    .split(',')
                    .map(|p| p.trim().parse().unwrap())
                    .collect();
                let alpha = (parts[3] * 255.0).round() as u8;
                format!(
                    "{}{alpha:02x}",
                    contrast::to_hex([parts[0] as u8, parts[1] as u8, parts[2] as u8])
                )
            }
            None => value.to_owned(),
        };
        if name.starts_with("--") {
            vars.insert(name.to_owned(), written);
        }
    }
    vars
}

#[test]
fn the_built_ins_have_no_problem_only_the_identitys_hint_and_only_their_accepted_warnings() {
    let catalog = Catalog::default();
    for (id, name, appearance, hive) in [
        (ONE_DARK, "One Dark", Appearance::Dark, false),
        (ONE_LIGHT, "One Light", Appearance::Light, false),
        (HIVE_DARK, "Hive Dark", Appearance::Dark, true),
        (HIVE_LIGHT, "Hive Light", Appearance::Light, true),
    ] {
        let theme = resolve(&catalog, id);
        assert_eq!(
            (theme.id.as_str(), theme.name.as_str(), theme.appearance),
            (id, name, appearance)
        );
        assert!(!theme.fallback);
        assert_eq!(theme.problems, Vec::<String>::new(), "{id}");
        // Under One Dark and One Light, the hint that Hive's own colours are its pair's (Q8).
        let hints: &[&str] = if hive { &[] } else { &[IDENTITY_HINT] };
        assert_eq!(theme.hints, hints, "{id}");
        assert_eq!(theme.warnings, Vec::new(), "{id}");
        // Every key but the optional colour-blind ones and the linked ones is set by the file;
        // One Dark and One Light set no linked key, Hive's pair those whose colour is its own.
        let values = builtin_values(id);
        for key in keys::all().filter(|key| !matches!(key.out, Out::Colorblind(_))) {
            if !matches!(key.kind, Kind::Flag(_)) {
                let set = values.contains_key(key.path);
                let expected = key.link.is_none() || hive && set;
                assert_eq!(set, expected, "{id} {}", key.path);
            }
        }
    }
    // One Dark's three pairs under AA are accepted (Q10): without that, exactly these.
    let raw = |id: &str| warnings(&builtin_values(id), "none", &BTreeMap::new());
    let warning = |text: &str, background: &str, ratio: f64, needs: f64| ContrastWarning {
        text: text.into(),
        background: background.into(),
        ratio: Some(ratio),
        needs,
    };
    assert_eq!(
        raw(ONE_DARK),
        vec![
            warning("colors.text-2", "colors.selected", 4.03, 4.5),
            warning("syntax.name", "colors.bg", 4.38, 4.5),
            warning("syntax.comment", "colors.bg", 3.73, 4.5),
        ]
    );
    assert_eq!(raw(ONE_LIGHT), Vec::new());
}

/// The floors 33.19 set on the built-ins (33.1's changes #2–#4 and the update button, approved by
/// the human 2026-12-20), measured on what the app is given: each failing pair with its ratio.
#[test]
fn the_built_ins_keep_the_floors_33_19_set() {
    const SURFACES: [&str; 5] = ["--bg", "--panel", "--bar", "--hover", "--selected"];
    let catalog = Catalog::default();
    for id in [ONE_DARK, ONE_LIGHT, HIVE_DARK, HIVE_LIGHT] {
        let theme = resolve(&catalog, id);
        let ratio = |text: &str, on: &str| {
            let colour = |var: &str| contrast::parse_hex(&theme.vars[var]).unwrap();
            let ratio = contrast::ratio(colour(text), colour(on)).unwrap();
            (ratio * 100.0).floor() / 100.0
        };
        let under = |pairs: &[(&str, &str)], floor: f64| -> Vec<String> {
            pairs
                .iter()
                .map(|(text, on)| (text, on, ratio(text, on)))
                .filter(|(_, _, r)| *r < floor)
                .map(|(text, on, r)| format!("{id}: {text} on {on} {r}"))
                .collect()
        };
        let on_every = |text: &'static str| SURFACES.map(|on| (text, on));
        // #2: the tertiary text is AA on the background and the panel, and 3:1 on every surface.
        assert_eq!(
            under(&[("--text-3", "--bg"), ("--text-3", "--panel")], 4.5),
            Vec::<String>::new()
        );
        assert_eq!(under(&on_every("--text-3"), 3.0), Vec::<String>::new());
        // #4: the focus ring is the accent, 2px, and 3:1 on every surface.
        assert_eq!(theme.vars["--focus"], theme.vars["--accent"], "{id}");
        assert_eq!(theme.vars["--focus-w"], "2px", "{id}");
        assert_eq!(under(&on_every("--focus"), 3.0), Vec::<String>::new());
        // The update button, filled with the primary's colours: AA at rest and under the pointer.
        assert_eq!(
            under(
                &[
                    ("--on-accent", "--accent"),
                    ("--on-accent", "--accent-hover")
                ],
                4.5
            ),
            Vec::<String>::new()
        );
        // The state cell (33.20): the amber edge a mark on every surface, each ink 3:1 on its
        // cell, at rest and under the pointer.
        assert_eq!(under(&on_every("--amber-edge"), 3.0), Vec::<String>::new());
        let inks = [
            ("--amber-ink", "--amber"),
            ("--amber-ink", "--amber-hover"),
            ("--error-ink", "--state-error"),
        ];
        assert_eq!(under(&inks, 3.0), Vec::<String>::new());
        // What is not an agent's (33.20): the marks 3:1 on every surface; a pull request's
        // labels AA on their fills; a danger button's hover as far from its rest as before.
        // One Dark's merged purple is its subagents' colour, 2.73:1 on --selected, as it was
        // (the #3 check below leaves One Dark's state colours out too).
        let marks = on_every("--merged")
            .into_iter()
            .chain(on_every("--connected"))
            .filter(|pair| id != ONE_DARK || *pair != ("--merged", "--selected"))
            .collect::<Vec<_>>();
        assert_eq!(under(&marks, 3.0), Vec::<String>::new());
        let labels = [
            ("--on-accent", "--diff-added"),
            ("--on-accent", "--diff-removed"),
            ("--on-accent", "--merged"),
        ];
        assert_eq!(under(&labels, 4.5), Vec::<String>::new());
        assert!(ratio("--git-deleted", "--danger-hover") >= 1.24, "{id}");
        // The identity's surfaces are the theme's own three in every built-in: the frame is
        // the bars' surface in Hive's pair, and One's sidebar surface where it is unset (34.1).
        let frame = if id == HIVE_DARK || id == HIVE_LIGHT {
            "--bar"
        } else {
            "--panel"
        };
        for (name, surface) in [
            ("--window", frame),
            // The scrim behind a dialog is the frame's colour (36.1).
            ("--backdrop", frame),
            ("--pane", "--bg"),
            ("--raised", "--panel"),
        ] {
            assert_eq!(theme.vars[name], theme.vars[surface], "{id} {name}");
        }
    }
    // Unset in One Dark and One Light, the keys of what is not an agent's are the state colours
    // those sites showed (33.20).
    for id in [ONE_DARK, ONE_LIGHT] {
        let theme = resolve(&catalog, id);
        for (key, was) in [
            ("--warning", "--state-permission"),
            ("--pending", "--state-permission"),
            ("--progress", "--state-working"),
            ("--connected", "--state-idle"),
            ("--error", "--state-error"),
            ("--merged", "--state-subagents"),
        ] {
            assert_eq!(theme.vars[key], theme.vars[was], "{id} {key}");
        }
    }
    // #3: One Light's state and git colours, drawn as icons, are 3:1 on every surface; Hive
    // Dark's and Hive Light's too (33.20).
    let mut under = Vec::new();
    for id in [ONE_LIGHT, HIVE_DARK, HIVE_LIGHT] {
        let theme = resolve(&catalog, id);
        let marks = theme
            .vars
            .keys()
            .filter(|var| var.starts_with("--state-") || var.starts_with("--git-"));
        for mark in marks {
            for on in SURFACES {
                let colour = |var: &str| contrast::parse_hex(&theme.vars[var]).unwrap();
                let ratio = contrast::ratio(colour(mark), colour(on)).unwrap();
                if ratio < 3.0 {
                    under.push(format!("{id}: {mark} on {on} {ratio:.2}"));
                }
            }
        }
    }
    assert_eq!(under, Vec::<String>::new());
    let light = resolve(&catalog, ONE_LIGHT);
    // The colours the human approved, as the app is given them.
    let dark = resolve(&catalog, ONE_DARK);
    assert_eq!(dark.vars["--text-3"], "#9a9eab");
    let approved = [
        ("--text-3", "#626469"),
        ("--state-permission", "#887215"),
        ("--state-error", "#cb4633"),
        ("--state-you", "#a06622"),
        ("--state-working", "#4c6adf"),
        ("--state-subagents", "#a449ab"),
        ("--state-idle", "#527e47"),
        ("--state-ended", "#717379"),
        ("--git-modified", "#887215"),
        ("--git-added", "#527e47"),
        ("--git-deleted", "#cb4633"),
        ("--git-renamed", "#4c6adf"),
    ];
    assert_eq!(
        approved.map(|(var, _)| (var, light.vars[var].as_str())),
        approved
    );
}

/// Hive Dark and Hive Light (33.20, `docs/review/design/identity.md` §5): built-ins that set
/// every key themselves, with no pair under its floor, no problem and no hint; the colours are
/// the R sheet's, three state colours (neutral, amber, red) and a frame without an accent.
#[test]
fn hive_dark_and_hive_light_are_whole_built_ins_at_the_floors() {
    let catalog = Catalog::default();
    let one = resolve(&catalog, ONE_DARK);
    for (id, name, appearance) in [
        (HIVE_DARK, "Hive Dark", Appearance::Dark),
        (HIVE_LIGHT, "Hive Light", Appearance::Light),
    ] {
        let theme = catalog.resolve(id, Appearance::Dark);
        assert_eq!(
            (theme.id.as_str(), theme.name.as_str(), theme.appearance),
            (id, name, appearance)
        );
        assert!(!theme.fallback, "{id}");
        assert_eq!(theme.problems, Vec::<String>::new(), "{id}");
        assert_eq!(theme.hints, Vec::<String>::new(), "{id}");
        assert_eq!(theme.warnings, Vec::<ContrastWarning>::new(), "{id}");
        // Every key of the table is its own: nothing is taken from One Dark.
        let own = builtin_values(id);
        let missing: Vec<&str> = builtin_values(ONE_DARK)
            .into_keys()
            .filter(|path| !own.contains_key(path))
            .collect();
        assert_eq!(missing, Vec::<&str>::new(), "{id}");
        assert_eq!(
            theme.vars.keys().collect::<Vec<_>>(),
            one.vars.keys().collect::<Vec<_>>(),
            "{id}"
        );
        assert_eq!(
            theme.terminal.colors.keys().collect::<Vec<_>>(),
            one.terminal.colors.keys().collect::<Vec<_>>(),
            "{id}"
        );
        // The colour rule: "permission" and "your turn" are the one amber, "working" and "with
        // subagents" the one neutral, and the frame has no accent colour (it is the text's).
        assert_eq!(theme.vars["--state-permission"], theme.vars["--state-you"]);
        assert_eq!(
            theme.vars["--state-working"],
            theme.vars["--state-subagents"]
        );
        assert_eq!(theme.vars["--accent"], theme.vars["--text"], "{id}");
        assert_eq!(theme.vars["--syn-comment-style"], "normal", "{id}");
    }
    let dark = resolve(&catalog, HIVE_DARK);
    let light = resolve(&catalog, HIVE_LIGHT);
    let of = |theme: &ResolvedTheme, vars: [&str; 6]| vars.map(|var| theme.vars[var].clone());
    let vars = [
        "--bg",
        "--bar",
        "--state-permission",
        "--state-error",
        "--state-working",
        "--state-idle",
    ];
    assert_eq!(
        of(&dark, vars),
        [
            "#282829", "#1b1c1c", "#f9b434", "#f66c6d", "#dcdddf", "#939496"
        ]
    );
    assert_eq!(
        of(&light, vars),
        [
            "#fdfdfe", "#f0f0f1", "#a36a00", "#cc323e", "#333436", "#66676a"
        ]
    );
    assert_eq!(dark.terminal.colors["foreground"], "#e7e8e9");
    assert_eq!(dark.terminal.colors["background"], "#282829");
    assert_eq!(light.terminal.colors["blue"], "#2765a5");
}

/// One Dark and One Light stay the roots of the user's themes (33.20): a theme with no
/// `extends` is on top of the One of its appearance, one that can't be used shows it, and a
/// Hive theme is a parent only when a theme names it.
#[test]
fn the_ones_stay_the_roots_and_a_hive_theme_is_a_parent_only_by_name() {
    let dir = folder(&[
        ("bare.json", json!({"appearance": "light"}).to_string()),
        (
            "ember.json",
            json!({"name": "Ember", "extends": "hive-dark", "colors": {"bg": "#101010"}})
                .to_string(),
        ),
        (
            "lost.json",
            json!({"appearance": "light", "extends": "nowhere"}).to_string(),
        ),
        ("hive-light.json", json!({"name": "Mine"}).to_string()),
    ]);
    let catalog = Catalog::read(dir.path());
    let one_light = resolve(&catalog, ONE_LIGHT);
    assert_eq!(resolve(&catalog, "bare").vars, one_light.vars);
    let lost = resolve(&catalog, "lost");
    assert!(lost.fallback);
    assert_eq!(lost.vars, one_light.vars);
    assert_eq!(
        catalog.resolve("gone", Appearance::Dark).vars,
        resolve(&catalog, ONE_DARK).vars
    );
    let ember = resolve(&catalog, "ember");
    let hive = resolve(&catalog, HIVE_DARK);
    assert_eq!(ember.vars["--bg"], "#101010");
    assert_eq!(ember.vars["--bar"], hive.vars["--bar"]);
    assert_eq!(ember.vars["--state-you"], hive.vars["--state-you"]);
    assert_eq!(ember.terminal.colors["red"], hive.terminal.colors["red"]);
    // On Hive's pair, as Hive Dark itself: no identity hint; on One's, the hint (33.20).
    assert_eq!(ember.hints, Vec::<String>::new());
    assert_eq!(one_light.hints, [IDENTITY_HINT]);
    // A file with a built-in's name is not read, Hive's as One's.
    assert_eq!(resolve(&catalog, HIVE_LIGHT).name, "Hive Light");
    let Control::Themes { problems, .. } = catalog.list() else {
        panic!()
    };
    assert_eq!(
        problems,
        [
            "hive-light is a built-in theme: name yours otherwise and set \"extends\": \"hive-light\""
        ]
    );
}

/// The drift guard of §8: `src/styles.css`'s `:root`, the look before the service answers, is
/// Hive Dark's, a new install's (33.20), every variable of it.
#[test]
fn the_style_sheets_root_is_hive_dark() {
    let dark = resolve(&Catalog::default(), HIVE_DARK);
    let root = css(":root");
    let mut compared = 0;
    for (name, value) in &dark.vars {
        if let Some(today) = root.get(name) {
            assert_eq!(value, today, "{name}");
            compared += 1;
        }
    }
    assert_eq!(compared, dark.vars.len());
}

/// The mock transport's themes (30.5d, `src/transport/mockThemes.json`), written by the service's
/// own code so the app's tests never use a hand-written theme: the `themes` list of a folder
/// holding a fine theme (`dusk`: a hint and contrast warnings) and one that can't be used
/// (`broken`: a missing parent); every theme resolved for each slot; and `dusk` after an edit,
/// for the mock's live reload. The bun tests also read the built-ins from it.
#[test]
fn the_mock_transports_themes_are_written_by_the_service() {
    let dusk = |accent: &str| {
        json!({
            "name": "Dusk",
            "extends": "one-dark",
            "colors": { "bg": "#1e2127", "accent": accent, "text-3": "#4b5263", "bgg": "#000" }
        })
        .to_string()
    };
    let broken = json!({ "name": "Broken", "extends": "nowhere" }).to_string();
    let dir = folder(&[("dusk.json", dusk("#e5c07b")), ("broken.json", broken)]);
    // A plugin's theme (31.2c): "Dawn" of the plugin "Dusk Pack".
    let dawn = json!({ "name": "Dawn", "extends": "one-light", "colors": { "accent": "#a626a4" } });
    let (_pack, dusk_pack) = pack("dusk-pack", "Dusk Pack", &[("dawn.json", dawn.to_string())]);
    let plugins = in_use(&[dusk_pack]);
    let catalog = Catalog::read_with(dir.path(), &plugins);
    let ids = [
        ONE_DARK,
        ONE_LIGHT,
        HIVE_DARK,
        HIVE_LIGHT,
        "dusk",
        "broken",
        "dusk-pack.dawn",
    ];
    let slot = |appearance: Appearance| -> BTreeMap<&str, ResolvedTheme> {
        ids.iter()
            .map(|id| (*id, catalog.resolve(id, appearance)))
            .collect()
    };
    std::fs::write(dir.path().join("dusk.json"), dusk("#c678dd")).unwrap();
    let edited = Catalog::read_with(dir.path(), &plugins).resolve("dusk", Appearance::Dark);
    let fixture = json!({
        "themes": catalog.list(),
        "dark": slot(Appearance::Dark),
        "light": slot(Appearance::Light),
        "edited": edited,
    });
    let dusk = &fixture["dark"]["dusk"];
    assert_eq!(dusk["fallback"], false);
    // Its unknown key, and the identity's hint (33.20).
    assert_eq!(dusk["hints"].as_array().map(Vec::len), Some(2));
    // Its focus ring follows its gold accent (33.19), which passes on its background.
    assert_eq!(dusk["warnings"].as_array().map(Vec::len), Some(3));
    assert_eq!(fixture["light"]["broken"]["name"], "Broken");
    assert_eq!(fixture["light"]["broken"]["appearance"], "light");
    assert_ne!(fixture["edited"]["vars"], dusk["vars"]);
    assert_eq!(fixture["dark"]["dusk-pack.dawn"]["appearance"], "light");
    assert_eq!(fixture["themes"]["themes"][6]["plugin"]["id"], "dusk-pack");

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../src/transport/mockThemes.json"
    );
    let before = std::fs::read_to_string(path).unwrap_or_default();
    let now = serde_json::to_string_pretty(&fixture).unwrap() + "\n";
    // Written only when it changed: a file left as it was keeps its mtime, so a running dev
    // server does not reload for nothing.
    let stale = before != now;
    stale.then(|| std::fs::write(path, &now).unwrap());
    assert!(!stale, "{path} was stale and has been rewritten: commit it");
}

#[test]
fn a_built_in_is_written_out_through_the_fixed_table() {
    let dark = resolve(&Catalog::default(), ONE_DARK);
    let var = |name: &str| dark.vars.get(name).map(String::as_str);
    assert_eq!(var("--bg"), Some("#282c33"));
    assert_eq!(var("--active-line"), Some("#ffffff0a"));
    assert_eq!(var("--radius"), Some("4px"));
    assert_eq!(var("--fs-mono"), Some("12.5px"));
    assert_eq!(var("--lh-code"), Some("18px"));
    assert_eq!(var("--space-1"), Some("2px"));
    assert_eq!(var("--bar-h"), Some("34px"));
    assert_eq!(var("--focus-w"), Some("2px"));
    assert_eq!(var("--syn-comment"), Some("#7f848e"));
    assert_eq!(var("--syn-comment-style"), Some("italic"));
    assert_eq!(var("--syn-comment-weight"), Some("normal"));
    assert_eq!(var("--syn-keyword-style"), Some("normal"));
    assert_eq!(
        var("--font-code"),
        Some(r#""Hive Mono", "Symbols Nerd Font", "Twemoji Text", monospace"#)
    );
    assert_eq!(
        var("--font-sans"),
        Some(r#""Atkinson Hyperlegible Next", system-ui, sans-serif"#)
    );
    // One variable per key, but the terminal's and the colour-blind ones.
    let vars = keys::all()
        .filter(|key| matches!(key.out, Out::Var(_)))
        .count();
    assert_eq!(dark.vars.len(), vars);
    assert_eq!(dark.colorblind_vars.len(), 8);
    let term = &dark.terminal;
    let colour = |field: &str| term.colors.get(field).map(String::as_str);
    // The linked keys follow the colours (§4.1).
    assert_eq!(colour("background"), Some("#282c33"));
    assert_eq!(colour("cursorAccent"), Some("#282c33"));
    assert_eq!(colour("foreground"), Some("#dce0e5"));
    assert_eq!(colour("scrollbarSliderHoverBackground"), Some("#4f5563"));
    assert_eq!(colour("scrollbarSliderActiveBackground"), Some("#4f5563"));
    assert_eq!(colour("brightWhite"), Some("#dce0e5"));
    assert_eq!(colour("activeMatchColorOverviewRuler"), Some("#e08a5a"));
    assert_eq!(term.colors.len(), 29);
    assert_eq!(term.line_height, 1.2);
    assert_eq!(term.font_size, 13.0);
    assert_eq!(
        term.font_family,
        r#""Hive Mono", "Symbols Nerd Font", "Twemoji", monospace"#
    );
    let light = resolve(&Catalog::default(), ONE_LIGHT);
    assert_eq!(
        light
            .terminal
            .colors
            .get("scrollbarSliderBackground")
            .unwrap(),
        "#383a414c"
    );
}

#[test]
fn a_theme_sets_only_what_it_changes_and_the_rest_is_its_parents() {
    let (_dir, catalog) = dusk(json!({
        "$schema": 1,
        "name": "  Dusk  ",
        "appearance": "dark",
        "colors": {"bg": "#1E2127", "accent": "#abc"},
        "syntax": {"comment": "#6b7280", "keyword": {"bold": true}},
        "radius": {"md": 8.5},
        "fonts": {"ui": {"family": "Inter, 'Helvetica Neue' ,system-ui"}, "terminal": {"size": 14.5}},
        "terminal": {"line-height": 1.25, "foreground": "#ffffff"},
    }));
    let theme = resolve(&catalog, "dusk");
    assert_eq!((theme.name.as_str(), theme.fallback), ("Dusk", false));
    assert_eq!(theme.problems, Vec::<String>::new());
    // Only the identity's: it is on One Dark (33.20).
    assert_eq!(theme.hints, [IDENTITY_HINT]);
    let var = |name: &str| theme.vars[name].as_str();
    assert_eq!(var("--bg"), "#1e2127");
    assert_eq!(var("--accent"), "#aabbcc");
    assert_eq!(var("--panel"), "#2f343e");
    // A syntax colour given alone keeps the parent's italic.
    assert_eq!(var("--syn-comment"), "#6b7280");
    assert_eq!(var("--syn-comment-style"), "italic");
    assert_eq!(var("--syn-keyword"), "#c678dd");
    assert_eq!(var("--syn-keyword-weight"), "bold");
    assert_eq!(var("--radius-md"), "8.5px");
    assert_eq!(var("--font-sans"), r#"Inter, "Helvetica Neue", system-ui"#);
    let term = &theme.terminal;
    assert_eq!((term.font_size, term.line_height), (14.5, 1.25));
    assert_eq!(term.colors["background"], "#1e2127");
    assert_eq!(term.colors["cursorAccent"], "#1e2127");
    assert_eq!(term.colors["foreground"], "#ffffff");
}

#[test]
fn extends_resolves_the_chain_key_by_key_and_links_follow_the_nearest_colour() {
    let dir = folder(&[
        (
            "base.json",
            json!({"appearance": "light", "colors": {"bg": "#fafafa", "text": "#111111", "focus": "#123456"},
                   "terminal": {"background": "#ffffff"}})
            .to_string(),
        ),
        (
            "child.json",
            json!({"extends": "base", "colors": {"bg": "#eeeeee"}}).to_string(),
        ),
        (
            "dark-child.json",
            json!({"extends": "base", "appearance": "dark"}).to_string(),
        ),
        (
            "of-builtin.json",
            json!({"extends": "one-light", "colors": {"accent": "#000000"}}).to_string(),
        ),
    ]);
    let catalog = Catalog::read(dir.path());
    let child = resolve(&catalog, "child");
    assert_eq!(child.name, "child");
    assert_eq!(child.appearance, Appearance::Light);
    assert_eq!(child.vars["--bg"], "#eeeeee");
    assert_eq!(child.vars["--text"], "#111111");
    // One Light's, under base.
    assert_eq!(child.vars["--panel"], "#e6e6e3");
    // base set the terminal's background: it no longer follows `colors.bg`.
    assert_eq!(child.terminal.colors["background"], "#ffffff");
    assert_eq!(child.terminal.colors["cursorAccent"], "#eeeeee");
    assert_eq!(child.terminal.colors["foreground"], "#111111");
    assert_eq!(resolve(&catalog, "dark-child").appearance, Appearance::Dark);
    let of_builtin = resolve(&catalog, "of-builtin");
    assert_eq!(of_builtin.appearance, Appearance::Light);
    assert_eq!(of_builtin.vars["--accent"], "#000000");
    assert_eq!(of_builtin.vars["--bg"], "#f0f0ee");
    // The focus ring is the accent's while no theme in the chain sets it (33.19, changes #4).
    assert_eq!(of_builtin.vars["--focus"], "#000000");
    assert_eq!(child.vars["--focus"], "#123456");
}

#[test]
fn a_theme_that_cannot_be_used_shows_the_built_in_of_its_appearance_with_the_reason() {
    let file = |extends: &str| json!({"name": "Name", "extends": extends}).to_string();
    let mut files = vec![
        (
            "broken.json",
            "{\n  \"name\": \"x\"\n  \"b\": 1}".to_string(),
        ),
        ("list.json", "[]".to_string()),
        (
            "odd.json",
            json!({"name": "Odd", "appearance": "dim"}).to_string(),
        ),
        ("nothing.json", json!({"name": "No look"}).to_string()),
        (
            "bad-parent.json",
            json!({"appearance": "light", "extends": "Up"}).to_string(),
        ),
        (
            "orphan.json",
            json!({"appearance": "light", "extends": "gone"}).to_string(),
        ),
        (
            "on-broken.json",
            json!({"extends": "broken", "appearance": "light"}).to_string(),
        ),
        ("self.json", file("self")),
        (
            "a.json",
            json!({"extends": "b", "appearance": "light"}).to_string(),
        ),
        ("b.json", file("a")),
        (
            "on-bad-parent.json",
            json!({"extends": "bad-parent"}).to_string(),
        ),
    ];
    // Nine themes in a row (`deep-1` extends `deep-2` … `deep-9` extends One Light).
    let deep: Vec<(String, String)> = (1..=9)
        .map(|i| {
            let parent = if i == 9 {
                "one-light".to_string()
            } else {
                format!("deep-{}", i + 1)
            };
            (
                format!("deep-{i}.json"),
                json!({"extends": parent}).to_string(),
            )
        })
        .collect();
    for (name, contents) in &deep {
        files.push((name.as_str(), contents.clone()));
    }
    let dir = folder(&files);
    let catalog = Catalog::read(dir.path());
    let fallback = |id: &str| {
        let theme = resolve(&catalog, id);
        assert!(theme.fallback, "{id}");
        assert_eq!(theme.id, id);
        assert_eq!(theme.problems.len(), 1, "{id}");
        // What is shown is One Dark or One Light: the identity's hint.
        assert_eq!(theme.hints, [IDENTITY_HINT]);
        assert_eq!(theme.warnings, Vec::new());
        (
            theme.problems[0].clone(),
            theme.appearance,
            theme.name,
            theme.vars["--bg"].clone(),
        )
    };
    let dark = |problem: &str, name: &str| {
        (
            problem.to_string(),
            Appearance::Dark,
            name.to_string(),
            "#282c33".to_string(),
        )
    };
    let light = |problem: &str, name: &str| {
        (
            problem.to_string(),
            Appearance::Light,
            name.to_string(),
            "#f0f0ee".to_string(),
        )
    };
    assert_eq!(
        fallback("broken"),
        dark(
            "broken cannot be used: broken.json line 3, column 3: expected `,` or `}`. Showing One Dark.",
            "broken"
        )
    );
    assert_eq!(
        fallback("list"),
        dark(
            "list cannot be used: list.json: a theme is a JSON object. Showing One Dark.",
            "list"
        )
    );
    assert_eq!(
        fallback("odd"),
        dark(
            "Odd cannot be used: odd.json: appearance must be \"dark\" or \"light\" (got \"dim\"). Showing One Dark.",
            "Odd"
        )
    );
    assert_eq!(
        fallback("nothing"),
        dark(
            "No look cannot be used: nothing.json: a theme without \"extends\" needs \"appearance\": \"dark\" or \"light\". Showing One Dark.",
            "No look"
        )
    );
    assert_eq!(
        fallback("bad-parent"),
        light(
            "bad-parent cannot be used: bad-parent.json: extends must be a theme's id (got \"Up\"). Showing One Light.",
            "bad-parent"
        )
    );
    assert_eq!(
        fallback("orphan"),
        light(
            "orphan cannot be used: orphan.json: extends gone, which is not a theme. Showing One Light.",
            "orphan"
        )
    );
    assert_eq!(
        fallback("on-broken"),
        light(
            "on-broken cannot be used: on-broken.json: extends broken, which cannot be used. Showing One Light.",
            "on-broken"
        )
    );
    // No appearance of its own: its unusable parent's.
    assert_eq!(
        fallback("on-bad-parent"),
        light(
            "on-bad-parent cannot be used: on-bad-parent.json: extends bad-parent, which cannot be used. Showing One Light.",
            "on-bad-parent"
        )
    );
    assert_eq!(
        fallback("self"),
        dark(
            "Name cannot be used: \"extends\" goes round: self → self. Showing One Dark.",
            "Name"
        )
    );
    // The cycle's appearance is the nearest one known.
    assert_eq!(
        fallback("b"),
        light(
            "Name cannot be used: \"extends\" goes round: b → a → b. Showing One Light.",
            "Name"
        )
    );
    assert_eq!(
        fallback("deep-1"),
        dark(
            "deep-1 cannot be used: more than 8 themes extend each other. Showing One Dark.",
            "deep-1"
        )
    );
    // Eight in a row are fine.
    let deep_2 = resolve(&catalog, "deep-2");
    assert!(!deep_2.fallback);
    assert_eq!(deep_2.appearance, Appearance::Light);
    // A theme that is not there: the appearance asked for.
    let gone = catalog.resolve("gone", Appearance::Light);
    assert!(gone.fallback);
    assert_eq!(
        gone.problems,
        ["gone cannot be used: there is no gone.json in ~/.hive/themes. Showing One Light."]
    );
    assert_eq!(gone.vars["--bg"], "#f0f0ee");
    let long = "x".repeat(QUOTE_LIMIT + 1);
    let clipped = format!("{}…", "x".repeat(QUOTE_LIMIT));
    assert_eq!(
        resolve(&catalog, &long).problems,
        [format!(
            "{clipped} cannot be used: there is no {clipped}.json in ~/.hive/themes. Showing One Dark."
        )]
    );
    // The id echoed is clipped too.
    assert_eq!(resolve(&catalog, &long).id, clipped);
}

#[test]
fn a_bad_value_keeps_its_parents_and_the_rest_of_the_theme_applies() {
    let (_dir, catalog) = dusk(json!({
        "name": 7,
        "appearance": "dark",
        "colors": {"accent": "blu", "bg": "#000000", "bgg": "#000000"},
        "radius": {"md": 99},
        "states": 3,
        "syntax": {"comment": {"color": "#123456", "italic": "yes", "underline": true}},
        "fonts": {"code": {"family": "url(x)"}, "nope": {"family": "x"}},
        "terminal": {"search-match": "#11223344"},
        "colorblind": {"git": {"added": "#0000ff"}, "foo": {"a": 1}},
        "colours": {"bg": "#000"},
    }));
    let theme = resolve(&catalog, "dusk");
    assert!(!theme.fallback);
    assert_eq!(theme.name, "dusk");
    assert_eq!(theme.vars["--accent"], "#74ade8");
    assert_eq!(theme.vars["--bg"], "#000000");
    assert_eq!(theme.vars["--radius-md"], "6px");
    assert_eq!(theme.vars["--syn-comment"], "#123456");
    assert_eq!(theme.vars["--syn-comment-style"], "italic");
    assert_eq!(theme.terminal.colors["matchBackground"], "#5f594b");
    assert_eq!(theme.colorblind_vars["--git-added"], "#0000ff");
    assert_eq!(
        theme.problems,
        [
            "dusk.json: name must be 1 to 64 characters, without control characters (got 7)",
            "dusk.json: colors.accent must be a color like #rrggbb (got \"blu\")",
            "dusk.json: fonts.code.family must be font families separated by commas, each a plain name or quoted, at most 256 bytes (got \"url(x)\")",
            "dusk.json: radius.md must be a number from 0 to 16, whole or with one decimal (got 99)",
            "dusk.json: states must be an object",
            "dusk.json: syntax.comment.italic must be true or false (got \"yes\")",
            "dusk.json: terminal.search-match must be an opaque color like #rrggbb (got \"#11223344\")",
        ]
    );
    assert_eq!(
        theme.hints,
        [
            "dusk.json: colorblind.foo is not a theme key",
            "dusk.json: colors.bgg is not a theme key",
            "dusk.json: colours is not a theme key",
            "dusk.json: fonts.nope is not a theme key",
            "dusk.json: syntax.comment.underline is not a theme key",
            IDENTITY_HINT,
        ]
    );
    // The list counts errors only.
    let Control::Themes { themes, problems } = catalog.list() else {
        panic!()
    };
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(themes[BUILTINS.len()].problems, 7);
}

#[test]
fn problems_and_hints_of_a_file_stop_at_their_limit() {
    let many: serde_json::Map<String, serde_json::Value> = (0..NOTE_LIMIT + 5)
        .map(|i| (format!("k{i}"), json!(1)))
        .collect();
    // Every colour of `colors` and `states` wrong: more than the limit.
    let mut bad = json!({"appearance": "dark"});
    let mut count = 0;
    for key in keys::all() {
        if let Some((section @ ("colors" | "states"), name)) = key.path.split_once('.') {
            bad[section][name] = json!("x");
            count += 1;
        }
    }
    assert!(count > NOTE_LIMIT);
    bad["radius"] = json!(many);
    let (_dir, catalog) = dusk(bad);
    let theme = resolve(&catalog, "dusk");
    // The file's, and the identity's (it is on One Dark).
    assert_eq!(theme.hints.len(), NOTE_LIMIT + 1);
    assert_eq!(theme.hints[NOTE_LIMIT], IDENTITY_HINT);
    assert_eq!(theme.problems.len(), NOTE_LIMIT);
    // In the file's key order: k0, k1, k10 to k19, k2, k20 and so on.
    assert_eq!(
        theme.hints[NOTE_LIMIT - 1],
        "dusk.json: radius.k4 is not a theme key"
    );
    // An unknown section is one hint, however much it holds.
    let (_dir, catalog) = dusk(json!({"appearance": "dark", "x": many}));
    assert_eq!(
        resolve(&catalog, "dusk").hints,
        ["dusk.json: x is not a theme key", IDENTITY_HINT]
    );
}

#[test]
fn every_key_takes_its_range_and_type_only() {
    for key in keys::all() {
        let layer = |value: serde_json::Value| {
            let mut layer = Layer {
                file: "t.json".into(),
                ..Layer::default()
            };
            layer.set(key, &value);
            (layer.values.get(key.path).cloned(), layer.problems.len())
        };
        let kept = |value: serde_json::Value| {
            let (kept, problems) = layer(value.clone());
            assert_eq!(problems, 0, "{} {value}", key.path);
            kept.map(|v| text(key.kind, &v))
        };
        let refused = |value: serde_json::Value| {
            assert_eq!(layer(value.clone()), (None, 1), "{} {value}", key.path);
        };
        match key.kind {
            Kind::Px { min, max } => {
                assert_eq!(kept(json!(min)), Some(format!("{min}px")));
                assert_eq!(kept(json!(max)), Some(format!("{max}px")));
                assert_eq!(kept(json!(min as f64 + 0.5)), Some(format!("{min}.5px")));
                refused(json!(min as f64 - 0.1));
                refused(json!(max as f64 + 0.1));
                refused(json!(min as f64 + 0.25));
                refused(json!(format!("{min}")));
            }
            Kind::LineHeight => {
                assert_eq!(kept(json!(1)), Some("1".into()));
                assert_eq!(kept(json!(2.0)), Some("2".into()));
                assert_eq!(kept(json!(1.25)), Some("1.25".into()));
                refused(json!(0.99));
                refused(json!(2.01));
                refused(json!(1.234));
                refused(json!("1.2"));
            }
            Kind::Color | Kind::Opaque => {
                assert_eq!(kept(json!("#ABC")), Some("#aabbcc".into()));
                assert_eq!(kept(json!("#123456ff")), Some("#123456".into()));
                for bad in [
                    json!("blu"),
                    json!("#12345"),
                    json!("rgb(1,2,3)"),
                    json!(12),
                ] {
                    refused(bad);
                }
                let translucent = [json!("#abcd"), json!("#11223344")];
                if key.kind == Kind::Color {
                    assert_eq!(kept(translucent[0].clone()), Some("#aabbccdd".into()));
                    assert_eq!(kept(translucent[1].clone()), Some("#11223344".into()));
                } else {
                    translucent.into_iter().for_each(refused);
                }
            }
            Kind::Family => {
                assert_eq!(kept(json!("monospace")), Some("monospace".into()));
                refused(json!(3));
            }
            Kind::Flag(word) => {
                assert_eq!(kept(json!(true)), Some(word.into()));
                assert_eq!(kept(json!(false)), Some("normal".into()));
                refused(json!("true"));
            }
        }
    }
}

#[test]
fn colours_are_parsed_in_their_four_forms_only() {
    let parsed = |text: &str| color(text).map(|value| text_of(&value));
    fn text_of(value: &Value) -> String {
        text(Kind::Color, value)
    }
    assert_eq!(parsed("#fff").as_deref(), Some("#ffffff"));
    assert_eq!(parsed("#FFF0").as_deref(), Some("#ffffff00"));
    assert_eq!(parsed("#0a0B0c").as_deref(), Some("#0a0b0c"));
    assert_eq!(parsed("#0a0b0c0d").as_deref(), Some("#0a0b0c0d"));
    for bad in [
        "",
        "#",
        "#f",
        "#ff",
        "#fffff",
        "#fffffff",
        "#fffffffff",
        "fff",
        " #fff",
        "#ggg",
        "#ｆｆｆ",
    ] {
        assert_eq!(parsed(bad), None, "{bad:?}");
    }
}

#[test]
fn a_font_family_is_names_bare_or_quoted_and_nothing_that_leaves_the_declaration() {
    assert_eq!(
        family(r#" "IBM Plex Sans" ,system-ui,  'Fira Code'"#).as_deref(),
        Some(r#""IBM Plex Sans", system-ui, "Fira Code""#)
    );
    assert_eq!(
        family("Hive Mono-2, ünï").as_deref(),
        Some("Hive Mono-2, ünï")
    );
    let longest = format!("\"{}\"", "a".repeat(FAMILY_LIMIT - 2));
    assert_eq!(family(&longest), Some(longest.clone()));
    for bad in [
        "",
        "a,,b",
        "a, ",
        "url(x)",
        "a; color: red",
        "\"a",
        "'a\"",
        "\"\"",
        "\" \"",
        "\"a\\\"",
        "\"a;b\"",
        "\"a{b\"",
        "\"a}b\"",
        "\"</style>\"",
        "\"a'b\"",
        "\"a\u{7}b\"",
        "a_b",
        "a.b",
        &format!("{longest}a"),
    ] {
        assert_eq!(family(bad), None, "{bad:?}");
    }
}

#[test]
fn ids_names_and_quotes_have_their_limits() {
    for good in ["a", "0", "dusk", "my.theme_2-x", &"a".repeat(NAME_LIMIT)] {
        assert!(is_id(good), "{good}");
    }
    for bad in [
        "",
        ".a",
        "-a",
        "_a",
        "A",
        "dusK",
        "a b",
        "a/b",
        "á",
        &"a".repeat(NAME_LIMIT + 1),
    ] {
        assert!(!is_id(bad), "{bad}");
    }
    assert_eq!(name(&json!(" Dusk ")).as_deref(), Some("Dusk"));
    assert_eq!(
        name(&json!("é".repeat(NAME_LIMIT))),
        Some("é".repeat(NAME_LIMIT))
    );
    for bad in [
        json!(""),
        json!("  "),
        json!("a\tb"),
        json!(1),
        json!("é".repeat(NAME_LIMIT + 1)),
    ] {
        assert_eq!(name(&bad), None, "{bad}");
    }
    let exact = "é".repeat(QUOTE_LIMIT);
    assert_eq!(clip(&exact), exact);
    assert_eq!(clip(&format!("{exact}z")), format!("{exact}…"));
}

#[test]
fn numbers_take_only_the_decimals_their_scale_allows() {
    assert_eq!(decimals(12.5, 10), Some(125));
    assert_eq!(decimals(0.3, 10), Some(3));
    assert_eq!(decimals(1.15, 100), Some(115));
    assert_eq!(decimals(-2.0, 10), Some(-20));
    assert_eq!(decimals(12.55, 10), None);
    assert_eq!(decimals(12.50001, 10), None);
    assert_eq!(decimals(1e9, 10), None);
    assert_eq!(decimals(1e8, 10), None);
    assert_eq!(decimals(1e8 - 0.1, 10), Some(999_999_999));
    assert_eq!(decimals(99_999_999.0, 10), Some(999_999_990));
    assert_eq!(decimals(f64::NAN, 10), None);
}

#[test]
fn contrast_warnings_name_the_pair_its_ratio_and_threshold() {
    let (_dir, catalog) = dusk(json!({
        "extends": "one-dark",
        "colors": {"text-3": "#444444", "text-2": "#a9afbd", "hover": "#36383d80"},
        "syntax": {"name": "#e06c76"},
        "diff": {"hunk-text": "#74ade8", "hunk": "#74ade8"},
    }));
    let theme = resolve(&catalog, "dusk");
    let found: Vec<(&str, &str, Option<f64>, f64)> = theme
        .warnings
        .iter()
        .map(|w| (w.text.as_str(), w.background.as_str(), w.ratio, w.needs))
        .collect();
    assert_eq!(
        found,
        [
            ("colors.text", "colors.hover", None, 4.5),
            ("colors.text-2", "colors.hover", None, 4.5),
            // `text-2` changed: One Dark's accepted pair no longer is.
            ("colors.text-2", "colors.selected", Some(4.03), 4.5),
            ("diff.added", "colors.hover", None, 4.5),
            ("diff.modified", "colors.hover", None, 4.5),
            ("diff.removed", "colors.hover", None, 4.5),
            ("diff.renamed", "colors.hover", None, 4.5),
            ("colorblind.diff.added", "colors.hover", None, 4.5),
            ("colorblind.diff.modified", "colors.hover", None, 4.5),
            ("colorblind.diff.removed", "colors.hover", None, 4.5),
            ("colorblind.diff.renamed", "colors.hover", None, 4.5),
            ("syntax.name", "colors.bg", Some(4.38), 4.5),
            ("colors.text-3", "colors.bg", Some(1.43), 3.0),
            ("colors.text-3", "colors.panel", Some(1.28), 3.0),
            ("diff.hunk-text", "colors.bg + diff.hunk", Some(1.0), 3.0),
        ]
    );
}

#[test]
fn the_frame_is_checked_once_it_is_not_the_panel() {
    let frame = |theme: serde_json::Value| -> Vec<(String, Option<f64>)> {
        let (_dir, catalog) = dusk(theme);
        resolve(&catalog, "dusk")
            .warnings
            .into_iter()
            .filter(|w| w.background == "colors.window")
            .map(|w| (w.text, w.ratio))
            .collect()
    };
    // Unset, or set to the panel's colour: the frame is the panel, checked there (34.1).
    let quiet = json!({"extends": "one-dark", "colors": {"text-3": "#444444"}});
    assert_eq!(frame(quiet), []);
    let same = json!({"extends": "one-dark", "colors": {"text-3": "#444444", "window": "#2f343e"}});
    assert_eq!(frame(same), []);
    // Its own colour: what is drawn on it is checked on it.
    let own = json!({"extends": "one-dark", "colors": {"window": "#9a9eab"}});
    let found = frame(own);
    assert!(
        found.contains(&("colors.text-3".into(), Some(1.0))),
        "{found:?}"
    );
    assert!(
        found.iter().any(|(text, _)| text == "colors.text"),
        "{found:?}"
    );
    assert!(
        found.iter().any(|(text, _)| text == "states.working"),
        "{found:?}"
    );
    assert!(
        found.iter().any(|(text, _)| text == "states.amber-edge"),
        "{found:?}"
    );
}

#[test]
fn a_ratio_is_shown_rounded_down_so_a_failing_pair_never_shows_as_passing() {
    // 4.4998 against One Dark's background: 4.50 rounded, 4.49 shown.
    let (_dir, catalog) = dusk(json!({"extends": "one-dark", "syntax": {"name": "#1da2a2"}}));
    let warning = resolve(&catalog, "dusk")
        .warnings
        .into_iter()
        .find(|w| w.text == "syntax.name")
        .unwrap();
    assert_eq!((warning.ratio, warning.needs), (Some(4.49), 4.5));
}

#[test]
fn a_tint_is_composited_over_the_surface_under_it_before_the_ratio() {
    let theme = |line: &str| {
        let (_dir, catalog) = dusk(json!({
            "extends": "one-light",
            "diff": {"added-line": line, "added-text": "#00000000"},
            "colorblind": {"diff": {"added-line": line}},
        }));
        resolve(&catalog, "dusk").warnings
    };
    assert_eq!(theme("#00000000"), Vec::new());
    let dark = theme("#000000cc");
    let backgrounds: Vec<&str> = dark.iter().map(|w| w.background.as_str()).collect();
    assert_eq!(
        backgrounds,
        [
            "colors.bg + diff.added-line",
            "colors.bg + diff.added-line + diff.added-text",
            "colors.bg + colorblind.diff.added-line",
            "colors.bg + colorblind.diff.added-line + colorblind.diff.added-text",
        ]
    );
    assert!(
        dark.iter()
            .all(|w| w.text == "colors.text" && w.ratio < Some(4.5))
    );
}

#[test]
fn only_the_built_ins_own_pairs_are_accepted_not_another_pair_left_unchanged() {
    // A One Dark whose `text-3` fails, taken as the built-in itself: the pair is not one it
    // accepts, so it warns though both colours are the built-in's.
    let mut values = builtin_values(ONE_DARK);
    values.insert("colors.text-3", Value::Color([0x44, 0x44, 0x44], 255));
    let found: Vec<(String, String)> = warnings(&values, ONE_DARK, &values)
        .into_iter()
        .map(|w| (w.text, w.background))
        .collect();
    let pair = |text: &str, on: &str| (text.to_string(), on.to_string());
    assert_eq!(
        found,
        [
            pair("colors.text-3", "colors.bg"),
            pair("colors.text-3", "colors.panel")
        ]
    );
    // The same pairs under another root are not accepted.
    assert_eq!(warnings(&values, ONE_LIGHT, &values).len(), 5);
}

#[test]
fn a_pair_whose_colours_are_missing_is_not_checked() {
    assert_eq!(
        warnings(&BTreeMap::new(), ONE_DARK, &BTreeMap::new()),
        Vec::new()
    );
    let mut values = BTreeMap::new();
    values.insert("colors.text", Value::Color([0, 0, 0], 255));
    values.insert("colors.bg", Value::Tenths(3));
    assert_eq!(warnings(&values, ONE_DARK, &BTreeMap::new()), Vec::new());
    assert_eq!(get(&values, "colors.nope"), None);
}

#[test]
fn the_folder_reads_json_files_named_as_ids_and_lists_the_rest_as_problems() {
    let theme = json!({"appearance": "light"}).to_string();
    let dir = folder(&[
        (
            "zeta.json",
            json!({"name": "Zeta", "extends": "one-dark"}).to_string(),
        ),
        ("alpha.json", theme.clone()),
        ("Solarized.json", theme.clone()),
        ("one-dark.json", theme.clone()),
        (".hidden.json", theme.clone()),
        ("README.md", "x".into()),
        ("notes.txt", "x".into()),
    ]);
    std::fs::create_dir(dir.path().join("folder.json")).unwrap();
    let catalog = Catalog::read(dir.path());
    let Control::Themes { themes, problems } = catalog.list() else {
        panic!()
    };
    let listed: Vec<(&str, &str, Appearance, bool, u32)> = themes
        .iter()
        .map(|t| {
            (
                t.id.as_str(),
                t.name.as_str(),
                t.appearance,
                t.builtin,
                t.problems,
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            ("one-dark", "One Dark", Appearance::Dark, true, 0),
            ("one-light", "One Light", Appearance::Light, true, 0),
            ("hive-dark", "Hive Dark", Appearance::Dark, true, 0),
            ("hive-light", "Hive Light", Appearance::Light, true, 0),
            ("alpha", "alpha", Appearance::Light, false, 0),
            ("folder", "folder", Appearance::Dark, false, 1),
            ("zeta", "Zeta", Appearance::Dark, false, 0),
        ]
    );
    assert_eq!(
        problems,
        [
            "Solarized.json: a theme's file name is lower case letters, digits, '.', '_' and '-'",
            "one-dark is a built-in theme: name yours otherwise and set \"extends\": \"one-dark\"",
        ]
    );
    assert_eq!(
        resolve(&catalog, "folder").problems,
        [
            "folder cannot be used: folder.json: not a regular file (links are not followed). Showing One Dark."
        ]
    );
    assert!(catalog.has("alpha") && catalog.has("folder") && catalog.has(ONE_LIGHT));
    assert!(!catalog.has("Solarized") && !catalog.has("readme") && !catalog.has(".hidden"));
}

#[test]
fn a_missing_folder_has_only_the_built_ins_and_an_unreadable_one_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let missing = Catalog::read(&dir.path().join("themes"));
    let Control::Themes { themes, problems } = missing.list() else {
        panic!()
    };
    assert_eq!((themes.len(), problems.len()), (BUILTINS.len(), 0));
    let file = dir.path().join("file");
    std::fs::write(&file, "").unwrap();
    let Control::Themes { themes, problems } = Catalog::read(&file).list() else {
        panic!()
    };
    assert_eq!(themes.len(), BUILTINS.len());
    assert_eq!(problems.len(), 1);
    assert!(problems[0].starts_with(&format!("Cannot read {}: ", file.display())));
    // The default: the built-ins alone, nothing read.
    let builtins = Catalog::default();
    assert!(builtins.files.is_empty());
    let Control::Themes { themes, problems } = builtins.list() else {
        panic!()
    };
    assert_eq!((themes.len(), problems.len()), (BUILTINS.len(), 0));
}

#[test]
fn the_folders_bad_names_stop_at_their_limit_and_the_rest_are_counted() {
    let names = |count: usize| -> Vec<(String, String)> {
        (0..count)
            .map(|i| (format!("Bad{i:02}.json"), String::new()))
            .collect()
    };
    let problems = |files: &[(String, String)]| {
        let named: Vec<(&str, String)> =
            files.iter().map(|(n, c)| (n.as_str(), c.clone())).collect();
        let dir = folder(&named);
        match Catalog::read(dir.path()).list() {
            Control::Themes { problems, .. } => problems,
            _ => panic!(),
        }
    };
    let exact = problems(&names(NOTE_LIMIT));
    assert_eq!(exact.len(), NOTE_LIMIT);
    assert!(exact[0].starts_with("Bad00.json: "));
    let over = problems(&names(NOTE_LIMIT + 3));
    assert_eq!(over.len(), NOTE_LIMIT + 1);
    // The first by name are listed.
    assert!(over[NOTE_LIMIT - 1].starts_with("Bad31.json: "));
    assert_eq!(over[NOTE_LIMIT], "… and 3 more");
}

#[test]
fn the_64_themes_read_are_the_first_by_id_not_by_file_name() {
    // `z-a.json` sorts before `z.json`, but the id `z` before `z-a`.
    let mut files: Vec<(String, String)> = (0..THEME_LIMIT - 1)
        .map(|i| (format!("t{i:02}.json"), String::new()))
        .collect();
    files.push(("z-a.json".into(), String::new()));
    files.push(("z.json".into(), String::new()));
    let named: Vec<(&str, String)> = files.iter().map(|(n, c)| (n.as_str(), c.clone())).collect();
    let dir = folder(&named);
    let catalog = Catalog::read(dir.path());
    assert!(catalog.has("z") && !catalog.has("z-a"));
    let Control::Themes { problems, .. } = catalog.list() else {
        panic!()
    };
    assert_eq!(problems, ["Only 64 themes are read: z-a ignored"]);
}

#[test]
fn the_ids_kept_while_listing_are_those_read_and_enough_ignored_to_fill_their_problem() {
    // 32 ids of one character and ", " are past the 80 characters quoted: never more needed.
    assert_eq!(KEPT_IDS, THEME_LIMIT + NOTE_LIMIT);
}

#[test]
fn only_the_first_64_themes_are_read() {
    let files: Vec<(String, String)> = (0..=THEME_LIMIT)
        .map(|i| {
            (
                format!("t{i:02}.json"),
                json!({"appearance": "dark"}).to_string(),
            )
        })
        .collect();
    let named: Vec<(&str, String)> = files.iter().map(|(n, c)| (n.as_str(), c.clone())).collect();
    let dir = folder(&named);
    let catalog = Catalog::read(dir.path());
    let Control::Themes { themes, problems } = catalog.list() else {
        panic!()
    };
    assert_eq!(themes.len(), BUILTINS.len() + THEME_LIMIT);
    assert_eq!(themes.last().unwrap().id, "t63");
    assert_eq!(problems, ["Only 64 themes are read: t64 ignored"]);
    assert!(!catalog.has("t64"));
    // Exactly 64: no problem.
    std::fs::remove_file(dir.path().join("t64.json")).unwrap();
    let Control::Themes { problems, .. } = Catalog::read(dir.path()).list() else {
        panic!()
    };
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn a_file_of_64_kib_is_read_and_one_byte_more_is_not() {
    let theme = json!({"appearance": "light"}).to_string();
    let pad = |size: usize| format!("{theme}{}", " ".repeat(size - theme.len()));
    let dir = folder(&[
        ("exact.json", pad(FILE_LIMIT as usize)),
        ("over.json", pad(FILE_LIMIT as usize + 1)),
    ]);
    let catalog = Catalog::read(dir.path());
    assert!(!resolve(&catalog, "exact").fallback);
    assert_eq!(
        resolve(&catalog, "over").problems,
        ["over cannot be used: over.json: input larger than 65536 bytes. Showing One Dark."]
    );
}

#[cfg(unix)]
#[test]
fn a_link_is_never_followed_and_an_unreadable_file_says_why() {
    use std::os::unix::fs::PermissionsExt;
    let theme = json!({"appearance": "light", "colors": {"bg": "#123456"}}).to_string();
    let dir = folder(&[("real.json", theme.clone()), ("locked.json", theme)]);
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("t.json"), "{}").unwrap();
    std::os::unix::fs::symlink(dir.path().join("real.json"), dir.path().join("link.json")).unwrap();
    let locked = dir.path().join("locked.json");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    let catalog = Catalog::read(dir.path());
    assert_eq!(
        resolve(&catalog, "link").problems,
        [
            "link cannot be used: link.json: not a regular file (links are not followed). Showing One Dark."
        ]
    );
    assert_eq!(resolve(&catalog, "real").vars["--bg"], "#123456");
    let problem = &resolve(&catalog, "locked").problems[0];
    assert!(
        problem.starts_with("locked cannot be used: locked.json: Permission denied"),
        "{problem}"
    );
    // A file gone between the listing and the read.
    let gone = read_file(&dir.path().join("gone.json"), "gone.json").unwrap_err();
    assert!(
        gone.reason.starts_with("gone.json: No such file"),
        "{}",
        gone.reason
    );
    // A link swapped in after the check is not opened either.
    let swapped = open(&dir.path().join("link.json")).unwrap_err();
    assert_eq!(swapped.raw_os_error(), Some(nix::libc::ELOOP));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_fifo_swapped_in_after_the_check_opens_at_once_and_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("fifo.json");
    nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
    // On another thread, so a blocking open fails the test instead of hanging it.
    let (tx, rx) = std::sync::mpsc::channel();
    let opener =
        std::thread::spawn(move || tx.send(open(&fifo).map(drop).map_err(|e| e.to_string())));
    let opened = rx.recv_timeout(std::time::Duration::from_secs(5));
    assert_eq!(opened, Ok(Err("not a regular file".into())));
    assert!(opener.join().unwrap().is_ok());
}

#[test]
fn the_theme_message_fills_the_slot_of_the_theme_shown() {
    let (_dir, catalog) = dusk(json!({"extends": "one-light"}));
    let settings = |theme: &str| AppearanceSettings {
        theme: theme.into(),
        dark_theme: "dusk".into(),
        light_theme: "gone".into(),
        ..AppearanceSettings::default()
    };
    let slots = |message: Control| match message {
        Control::Theme { shown, dark, light } => (
            shown,
            dark.map(|t| (t.id, t.appearance, t.fallback)),
            light.map(|t| (t.id, t.appearance, t.fallback)),
        ),
        _ => panic!(),
    };
    assert_eq!(
        slots(catalog.message(&settings(ONE_DARK))),
        (
            Shown::Dark,
            Some((ONE_DARK.into(), Appearance::Dark, false)),
            None
        )
    );
    assert_eq!(
        slots(catalog.message(&settings("dusk"))),
        (
            Shown::Light,
            None,
            Some(("dusk".into(), Appearance::Light, false))
        )
    );
    assert_eq!(
        slots(catalog.message(&settings("gone"))),
        (
            Shown::Dark,
            Some(("gone".into(), Appearance::Dark, true)),
            None
        )
    );
    // With `system` both, each from its setting; a missing one is the built-in of its slot.
    assert_eq!(
        slots(catalog.message(&settings(SYSTEM))),
        (
            Shown::System,
            Some(("dusk".into(), Appearance::Light, false)),
            Some(("gone".into(), Appearance::Light, true)),
        )
    );
    let defaults = slots(catalog.message(&AppearanceSettings {
        theme: SYSTEM.into(),
        ..AppearanceSettings::default()
    }));
    assert_eq!(
        defaults,
        (
            Shown::System,
            Some((ONE_DARK.into(), Appearance::Dark, false)),
            Some((ONE_LIGHT.into(), Appearance::Light, false)),
        )
    );
}

#[test]
fn the_built_ins_are_read_from_their_files_not_the_folder() {
    let dir = folder(&[("one-light.json", json!({"appearance": "dark"}).to_string())]);
    let catalog = Catalog::read(dir.path());
    assert_eq!(resolve(&catalog, ONE_LIGHT).appearance, Appearance::Light);
    assert_eq!(builtin(ONE_DARK), Some(0));
    assert_eq!(builtin(ONE_LIGHT), Some(1));
    assert_eq!(builtin("system"), None);
    assert!(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("themes/one-dark.json")
            .is_file()
    );
}

/// `docs/themes.md`'s reference ("## Every key", up to the next section): each key or section
/// it names in backticks (a word with a dot, starting with a letter).
fn documented_keys(doc: &str) -> Vec<&str> {
    let start = doc.find("\n## Every key\n").unwrap();
    let section = &doc[start + 1..];
    let section = &section[..section.find("\n## ").unwrap_or(section.len())];
    section
        .split('`')
        .skip(1)
        .step_by(2)
        .filter(|word| {
            word.starts_with(|c: char| c.is_ascii_lowercase())
                && word.contains('.')
                && !word.contains(char::is_whitespace)
        })
        .collect()
}

/// The user's reference names every key of the service's table, and nothing that is not one.
#[test]
fn the_themes_doc_names_every_key_and_no_other() {
    let doc = include_str!("../../../../docs/themes.md");
    let named = documented_keys(doc);
    let missing: Vec<&str> = keys::all()
        .map(|key| key.path)
        .filter(|path| !named.contains(path))
        .collect();
    let stale: Vec<&str> = named
        .iter()
        .copied()
        .filter(|word| keys::find(word).is_none() && !keys::is_section(word))
        .collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "not in docs/themes.md: {missing:?}; in it, not theme keys: {stale:?}"
    );
    // The reading itself: a section's words only, and a key gone from the code is caught.
    let fake = "`colors.bg`\n## Every key\n`colors.gone` `x.y z` `--bg` `.5` `Run.it`\n## Next\n`colors.bg`";
    assert_eq!(documented_keys(fake), ["colors.gone"]);
}

/// The doc's worked example is a theme with no problem and no hint of its own (only the
/// identity's: it is on One Dark).
#[test]
fn the_themes_docs_worked_example_applies_cleanly() {
    let doc = include_str!("../../../../docs/themes.md");
    let example = doc.split("\n## A worked example\n").nth(1).unwrap();
    let json = example.split("```json\n").nth(1).unwrap();
    let json = &json[..json.find("```").unwrap()];
    let (_dir, catalog) = dusk(serde_json::from_str(json).unwrap());
    let theme = resolve(&catalog, "dusk");
    assert_eq!((theme.name.as_str(), theme.fallback), ("Dusk", false));
    assert_eq!(theme.problems, Vec::<String>::new());
    assert_eq!(theme.hints, [IDENTITY_HINT]);
    assert_eq!(theme.vars["--accent"], "#e5c07b");
    assert_eq!(theme.terminal.colors["background"], "#1e2127");
    assert_eq!(theme.warnings, vec![]);
}

/// A plugin `id` named `name` whose folder holds `themes` (name → contents) under `themes/`.
fn pack(id: &str, name: &str, themes: &[(&str, String)]) -> (tempfile::TempDir, PluginThemes) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("themes")).unwrap();
    let mut files = Vec::new();
    for (file, contents) in themes {
        std::fs::write(dir.path().join("themes").join(file), contents).unwrap();
        files.push(format!("themes/{file}"));
    }
    let plugin = PluginThemes {
        id: id.into(),
        name: name.into(),
        dir: dir.path().to_owned(),
        files,
    };
    (dir, plugin)
}

/// `themes`, of plugins all in use.
fn in_use(themes: &[PluginThemes]) -> Plugins {
    Plugins {
        known: themes.iter().map(|p| p.id.clone()).collect(),
        themes: themes.to_vec(),
    }
}

fn of(id: &str, name: &str) -> Option<ThemePlugin> {
    Some(ThemePlugin {
        id: id.into(),
        name: name.into(),
    })
}

#[test]
fn a_plugins_themes_are_listed_after_yours_by_plugin_and_resolve_as_files_do() {
    let yours = folder(&[
        (
            "zeta.json",
            json!({"extends": "dusk-pack.dawn", "colors": {"bg": "#010203"}}).to_string(),
        ),
        ("alpha.json", json!({"appearance": "dark"}).to_string()),
    ]);
    let dawn = json!({"name": "Dawn", "extends": "alpha", "colors": {"accent": "#a626a4"}});
    let (_a, dusk_pack) = pack(
        "dusk-pack",
        "Dusk Pack",
        &[
            ("dawn.json", dawn.to_string()),
            (
                "noon.json",
                json!({"extends": "dusk-pack.dawn"}).to_string(),
            ),
            ("bad.json", "{".into()),
        ],
    );
    let (_b, other) = pack(
        "a-pack",
        "A Pack",
        &[("one.json", json!({"appearance": "light"}).to_string())],
    );
    let catalog = Catalog::read_with(yours.path(), &in_use(&[dusk_pack, other]));
    let Control::Themes { themes, problems } = catalog.list() else {
        panic!()
    };
    assert_eq!(problems, Vec::<String>::new());
    let listed: Vec<(&str, Option<ThemePlugin>, u32)> = themes
        .iter()
        .map(|t| (t.id.as_str(), t.plugin.clone(), t.problems))
        .collect();
    assert_eq!(
        listed,
        [
            ("one-dark", None, 0),
            ("one-light", None, 0),
            ("hive-dark", None, 0),
            ("hive-light", None, 0),
            ("alpha", None, 0),
            ("zeta", None, 0),
            ("a-pack.one", of("a-pack", "A Pack"), 0),
            ("dusk-pack.bad", of("dusk-pack", "Dusk Pack"), 1),
            ("dusk-pack.dawn", of("dusk-pack", "Dusk Pack"), 0),
            ("dusk-pack.noon", of("dusk-pack", "Dusk Pack"), 0),
        ]
    );
    // A plugin's theme on top of a theme of yours, and yours on top of it.
    let dawn = resolve(&catalog, "dusk-pack.dawn");
    assert_eq!((dawn.name.as_str(), dawn.fallback), ("Dawn", false));
    assert_eq!(dawn.vars["--accent"], "#a626a4");
    let noon = resolve(&catalog, "dusk-pack.noon");
    assert_eq!(noon.vars["--accent"], "#a626a4");
    let zeta = resolve(&catalog, "zeta");
    assert_eq!(zeta.vars["--bg"], "#010203");
    assert_eq!(zeta.vars["--accent"], "#a626a4");
    assert_eq!(
        catalog.plugin("dusk-pack.dawn"),
        of("dusk-pack", "Dusk Pack").as_ref()
    );
    assert_eq!(catalog.plugin("zeta"), None);
    // Its file is named by the plugin's id in a problem.
    let bad = resolve(&catalog, "dusk-pack.bad").problems;
    assert_eq!(bad.len(), 1);
    assert!(
        bad[0].starts_with("dusk-pack.bad cannot be used: dusk-pack/themes/bad.json line 1, "),
        "{bad:?}"
    );
}

#[test]
fn a_theme_no_longer_there_is_told_as_a_plugins_only_when_a_plugin_has_its_id() {
    let yours = folder(&[("alpha.json", json!({"appearance": "dark"}).to_string())]);
    // The plugin read but off: its theme falls back as a deleted file's does.
    let off = Plugins {
        themes: Vec::new(),
        known: vec!["dusk-pack".into()],
    };
    let catalog = Catalog::read_with(yours.path(), &off);
    assert!(!catalog.has("dusk-pack.dawn"));
    assert!(catalog.plugins_name("dusk-pack.dawn") && !catalog.plugins_name("dusk-pack"));
    assert!(!catalog.plugins_name("other.dawn"));
    assert_eq!(
        resolve(&catalog, "dusk-pack.dawn").problems,
        [
            "dusk-pack.dawn cannot be used: no plugin in use has the theme dusk-pack.dawn. Showing One Dark."
        ]
    );
    // A dotted id no plugin has is a file of yours that is not there.
    assert_eq!(
        catalog.nowhere("my.dusk"),
        "there is no my.dusk.json in ~/.hive/themes"
    );
    // No plugin at all: the same.
    let none = Catalog::read(yours.path());
    assert_eq!(
        none.nowhere("dusk-pack.dawn"),
        "there is no dusk-pack.dawn.json in ~/.hive/themes"
    );
}

#[test]
fn a_file_of_yours_with_a_plugin_themes_id_wins_and_the_plugins_is_left_out() {
    let mine = json!({"name": "My Dawn", "appearance": "light"}).to_string();
    let yours = folder(&[("dusk-pack.dawn.json", mine)]);
    let dawn = json!({"name": "Dawn", "appearance": "dark"}).to_string();
    let (_a, dusk_pack) = pack("dusk-pack", "Dusk Pack", &[("dawn.json", dawn)]);
    let catalog = Catalog::read_with(yours.path(), &in_use(&[dusk_pack]));
    let Control::Themes { themes, problems } = catalog.list() else {
        panic!()
    };
    assert_eq!(
        problems,
        ["dusk-pack.dawn: your dusk-pack.dawn.json is shown, not dusk-pack's themes/dawn.json"]
    );
    let dawn = themes.iter().find(|t| t.id == "dusk-pack.dawn").unwrap();
    assert_eq!(
        (dawn.name.as_str(), dawn.plugin.as_ref()),
        ("My Dawn", None)
    );
    assert_eq!(themes.len(), BUILTINS.len() + 1);
    assert_eq!(catalog.plugin("dusk-pack.dawn"), None);
}

#[test]
fn a_plugins_theme_never_extends_another_plugins_as_its_check_says() {
    let yours = folder(&[("other.mine.json", json!({"appearance": "dark"}).to_string())]);
    let theme = |parent: &str| json!({"extends": parent}).to_string();
    let (_a, dusk_pack) = pack(
        "dusk-pack",
        "Dusk Pack",
        &[
            ("a.json", theme("other.one")),
            ("b.json", theme("dusk-pack.gone")),
            ("c.json", theme("other.mine")),
            ("d.json", theme("one-light")),
        ],
    );
    let (_b, other) = pack(
        "other",
        "Other",
        &[("one.json", json!({"appearance": "light"}).to_string())],
    );
    let catalog = Catalog::read_with(yours.path(), &in_use(&[dusk_pack, other]));
    let problems = |id: &str| resolve(&catalog, id).problems;
    assert_eq!(
        problems("dusk-pack.a"),
        [
            "dusk-pack.a cannot be used: dusk-pack/themes/a.json: extends other.one, another plugin's theme: a plugin's theme extends a built-in, a theme of yours or one of its own. Showing One Dark."
        ]
    );
    assert_eq!(
        problems("dusk-pack.b"),
        [
            "dusk-pack.b cannot be used: dusk-pack/themes/b.json: extends dusk-pack.gone, which is not one of the hive-plugin.json file's themes. Showing One Dark."
        ]
    );
    // A file of yours may be extended, whatever its id.
    assert_eq!(problems("dusk-pack.c"), Vec::<String>::new());
    assert_eq!(problems("dusk-pack.d"), Vec::<String>::new());
}

#[test]
fn only_the_first_64_plugins_themes_are_read_and_a_file_not_a_theme_is_skipped() {
    let theme = json!({"appearance": "dark"}).to_string();
    let named: Vec<(String, String)> = (0..=THEME_LIMIT)
        .map(|i| (format!("t{i:02}.json"), theme.clone()))
        .collect();
    let files: Vec<(&str, String)> = named.iter().map(|(n, c)| (n.as_str(), c.clone())).collect();
    let (_dir, mut many) = pack("p", "P", &files);
    many.files.insert(0, "grammars/x.json".into());
    let empty = tempfile::tempdir().unwrap();
    let catalog = Catalog::read_with(empty.path(), &in_use(std::slice::from_ref(&many)));
    let Control::Themes { themes, problems } = catalog.list() else {
        panic!()
    };
    assert_eq!(themes.len(), BUILTINS.len() + THEME_LIMIT);
    assert_eq!(
        problems,
        ["Only 64 plugins' themes are read: p.t64 ignored"]
    );
    assert!(catalog.has("p.t63") && !catalog.has("p.t64") && !catalog.has("p.x"));
    // Exactly 64: no problem.
    many.files.pop();
    let catalog = Catalog::read_with(empty.path(), &in_use(&[many]));
    let Control::Themes { problems, .. } = catalog.list() else {
        panic!()
    };
    assert_eq!(problems, Vec::<String>::new());
}

#[test]
fn a_theme_files_errors_and_what_it_extends_are_told_alone() {
    let (found, parent) = errors(
        "themes/a.json",
        br#"{"extends": "dusk.b", "colors": {"bg": "red"}}"#,
    );
    assert_eq!(
        found,
        [r#"themes/a.json: colors.bg must be a color like #rrggbb (got "red")"#]
    );
    assert_eq!(parent.as_deref(), Some("dusk.b"));
    let (found, parent) = errors("themes/x.json", b"{");
    assert_eq!((found.len(), parent), (1, None));
    let fine = errors("themes/x.json", br#"{"appearance": "dark"}"#);
    assert_eq!(fine, (vec![], None));
}

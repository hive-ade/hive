use serde_json::json;

use super::*;
use crate::code::languages::Plugged;

/// An executable at `path`, its `--version` ending with `code`.
fn program(path: &Path, code: i32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    crate::program::write_program(path, format!("#!/bin/sh\nexit {code}\n"));
}

/// Settings whose projects are `projects`, on top of `code`.
fn settings(code: Value, projects: Value) -> Settings {
    serde_json::from_value(json!({"code": code, "projects": projects})).unwrap()
}

/// [`answers`] as JSON, on `path`, each project's folder its id.
fn said(settings: &Settings, path: &Path) -> Value {
    let folders = |id: &str| vec![PathBuf::from(id)];
    json!(answers(
        settings,
        &Languages::default(),
        path.as_os_str(),
        &folders,
        &|_| true
    ))
}

#[test]
fn a_project_allowed_before_allows_each_language_whose_server_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    program(&bin.join("rust-analyzer"), 0);
    program(&bin.join("zls"), 0);
    let root = |name: &str| {
        let root = dir.path().join(name);
        std::fs::create_dir_all(&root).unwrap();
        root.to_string_lossy().into_owned()
    };
    let (yes, py, no, never) = (root("yes"), root("py"), root("no"), root("never"));
    program(&Path::new(&py).join(".venv/bin/pyright-langserver"), 0);
    let code = json!({"servers": [
        {"language": "zig", "files": ["*.zig"], "program": "zls", "plugin": true},
        {"language": "mine", "files": ["*.m"], "program": "/nowhere/ls"},
    ]});
    let projects = json!({
        (yes.clone()): {"code": true, "code_languages": {"zig": "later"}},
        (py.clone()): {"code_languages": {
            "python": "before", "rust": false, "go": "before",
        }},
        (no.clone()): {"code": false, "code_languages": {"rust": "before"}},
        (never.clone()): {},
    });
    let mut settings = settings(code, projects);
    // The plugins' `servers` are among those that ran. A newer Hive's answer is left as it is.
    settings.code.servers[0].plugin = true;
    // TypeScript's server is Hive's copy alone: it starts in the sandbox, or asks.
    let on_mac = json!({"rust": true});
    assert_eq!(
        said(&settings, &bin),
        json!({(yes.clone()): on_mac, (py.clone()): {"python": true}})
    );
    settings
        .projects
        .get_mut(&yes)
        .unwrap()
        .code_languages
        .clear();
    program(&bin.join("typescript-language-server"), 0);
    let zig = json!({"rust": true, "typescript": true, "zig": true});
    assert_eq!(said(&settings, &bin)[&yes], zig);
    // Off, a language is given no answer: turned on later, it asks.
    settings.code.off = vec!["rust".into(), "typescript".into()];
    assert_eq!(said(&settings, &bin)[&yes], json!({"zig": true}));
}

#[test]
fn a_program_that_is_not_right_is_no_server() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    let settings = settings(json!({}), json!({(root.clone()): {"code": true}}));
    program(&dir.path().join("bin/rust-analyzer"), 1);
    let said = said(&settings, &dir.path().join("bin"));
    assert_eq!(said, json!({root: {}}));
}

/// With TypeScript off, Deno's server, which takes the same files, is not turned on by the change.
#[test]
fn denos_server_is_not_turned_on_where_typescript_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    let bin = dir.path().join("bin");
    program(&bin.join("deno"), 0);
    let mut settings = settings(json!({}), json!({(root.clone()): {"code": true}}));
    let deno = json!({(root.clone()): {"deno": true}});
    assert_eq!(said(&settings, &bin), deno);
    settings.code.off = vec!["typescript".into()];
    assert_eq!(said(&settings, &bin), json!({root: {}}));
}

#[test]
fn a_folder_that_is_not_there_keeps_what_was_said_of_what_it_may_hold() {
    let dir = tempfile::tempdir().unwrap();
    let away = dir.path().join("away").to_string_lossy().into_owned();
    let settings = settings(json!({}), json!({(away.clone()): {"code": true}}));
    let nowhere = Path::new("/nowhere");
    let kept = json!({"python": "before", "typescript": "before"});
    assert_eq!(said(&settings, nowhere), json!({(away.clone()): kept}));
    // The user's own server is not looked for in a project.
    let mut own = settings.clone();
    own.code.servers = serde_json::from_value(json!([
        {"language": "python", "files": ["*.py"], "program": "pyls"},
    ]))
    .unwrap();
    assert_eq!(said(&own, nowhere), json!({away: {"typescript": "before"}}));
}

/// A plugin's `languages` never ran under the one answer: it asks.
#[test]
fn a_plugins_language_is_given_no_answer() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    program(&dir.path().join("bin/rust-analyzer"), 0);
    let hives = Languages::default();
    let rust = hives.iter().find(|l| l.language.id == "rust").unwrap();
    let mut theirs = Plugged::clone(rust);
    theirs.shipped = false;
    theirs.plugin = "ferris".into();
    theirs.language.id = "ferris".into();
    theirs.language.name = "Ferris".into();
    let (languages, refused) = Languages::new(vec![theirs]);
    assert_eq!(refused, []);
    let settings = settings(json!({}), json!({(root.clone()): {"code": true}}));
    let path = dir.path().join("bin");
    let folders = |_: &str| vec![dir.path().to_owned()];
    let said = answers(&settings, &languages, path.as_os_str(), &folders, &|_| true);
    assert_eq!(json!(said), json!({root: {"rust": true}}));
}

#[test]
fn it_is_due_while_an_answer_from_before_stands_and_then_says_nothing_more() {
    let due = |project: Value| is_due(&settings(json!({}), json!({"/r": project})));
    assert!(due(json!({"code": true})));
    assert!(due(json!({"code_languages": {"go": "before"}})));
    for project in [
        json!({}),
        json!({"code": false}),
        json!({"code_languages": {"go": true, "rust": false}}),
    ] {
        assert!(!due(project.clone()), "{project}");
    }
    let projects = json!({"/yes": {"code": true}, "/no": {"code": false}});
    let after = changed(settings(json!({}), projects));
    assert_eq!(after.projects["/yes"].code, None);
    assert_eq!(after.projects["/no"].code, Some(false));
}

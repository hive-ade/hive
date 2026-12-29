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
    told(settings, (path, true), &discover::check)
}

/// [`said`], the user's shell having said its `PATH` or not, and `check` what programs say.
fn told(settings: &Settings, (path, said): (&Path, bool), check: &dyn Fn(&Path) -> Check) -> Value {
    let folders = |id: &str| vec![PathBuf::from(id)];
    let path = (path.as_os_str(), said);
    json!(answers(
        settings,
        &Languages::default(),
        path,
        &folders,
        check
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
        {"language": "mine", "files": ["*.m"], "program": "gone-ls"},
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
    // TypeScript's server is not there: the project's own may come back, and Hive's copy, which
    // that answer does not cover, starts in the sandbox, or asks.
    let on_mac = json!({"rust": true, "typescript": "before"});
    assert_eq!(
        said(&settings, &bin),
        json!({(yes.clone()): on_mac, (py.clone()): {"python": "before"}})
    );
    settings
        .projects
        .get_mut(&yes)
        .unwrap()
        .code_languages
        .clear();
    program(&bin.join("typescript-language-server"), 0);
    let zig = json!({"rust": true, "typescript": "before", "zig": true});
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
    assert_eq!(said, json!({root: {"typescript": "before"}}));
}

/// With TypeScript off, Deno's server, which takes the same files, is not turned on by the change.
#[test]
fn denos_server_is_not_turned_on_where_typescript_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    let bin = dir.path().join("bin");
    program(&bin.join("deno"), 0);
    let mut settings = settings(json!({}), json!({(root.clone()): {"code": true}}));
    let deno = json!({(root.clone()): {"deno": true, "typescript": "before"}});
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
    // Nor is one of the user's own, by its path, on a disk that is not mounted.
    let program = |program: &Path| {
        let mut own = settings.clone();
        own.code.servers = serde_json::from_value(json!([
            {"language": "python", "files": ["*.py"], "program": program},
        ]))
        .unwrap();
        said(&own, nowhere)[&away]["python"].clone()
    };
    assert_eq!(program(Path::new("/nowhere/bin/pyls")), json!("before"));
    assert_eq!(program(&dir.path().join("pyls")), Value::Null);
    // One known by its name is not looked for in a project.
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
    let said = answers(
        &settings,
        &languages,
        (path.as_os_str(), true),
        &folders,
        &discover::check,
    );
    let rust = json!({"rust": true, "typescript": "before"});
    assert_eq!(json!(said), json!({root: rust}));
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

/// What cannot be told now is not recorded as "no server": the answer from before goes on for that
/// language, so what the user has asks nothing, and there is nothing to try again.
#[test]
fn what_could_not_be_told_keeps_the_answer_from_before() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    let bin = dir.path().join("bin");
    program(&bin.join("rust-analyzer"), 0);
    program(&bin.join("gopls"), 0);
    let code = json!({"servers": [
        {"language": "mine", "files": ["*.m"], "program": "mine-ls"},
        {"language": "zig", "files": ["*.zig"], "program": "zls"},
    ]});
    let mut settings = settings(code, json!({(root.clone()): {"code": true}}));
    settings.code.servers[1].plugin = true;
    // Its `--version` did not end in time.
    let late = told(&settings, (&bin, true), &|_| Check::Unsaid);
    assert_eq!(
        late,
        json!({(root.clone()): {"go": true, "rust": "before", "typescript": "before"}})
    );
    // The shell did not say its `PATH`: any other may be there. A plugin's entry, which the answer
    // from before does not cover since 38.21d, is allowed as it was.
    let unsaid = told(&settings, (&bin, false), &discover::check);
    let kept = json!({
        "deno": "before", "go": true, "mine": "before", "python": "before", "rust": true,
        "typescript": "before", "zig": true,
    });
    assert_eq!(unsaid, json!({root: kept}));
}

/// A plugin's `servers` entry for a language whose copy of Hive's only reads is asked about unless
/// it is allowed by name.
#[test]
fn a_plugins_entry_for_a_language_that_reads_is_allowed_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    program(&dir.path().join("bin/pyls"), 0);
    let code = json!({"servers": [{"language": "python", "files": ["*.py"], "program": "pyls"}]});
    let mut settings = settings(code, json!({(root.clone()): {"code": true}}));
    let bin = dir.path().join("bin");
    let own = json!({(root.clone()): {"python": "before", "typescript": "before"}});
    assert_eq!(said(&settings, &bin), own);
    settings.code.servers[0].plugin = true;
    assert_eq!(
        said(&settings, &bin),
        json!({root: {"python": true, "typescript": "before"}})
    );
}

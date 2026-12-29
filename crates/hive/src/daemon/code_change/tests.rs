use std::ffi::OsString;

use hive_protocol::{Control, Settings};
use serde_json::{Value, json};

use super::*;

/// A service in `<dir>/hive` whose user's `PATH` is `<dir>/bin`, started with `settings` and
/// `plugins` as its files, and the project `<dir>/shop` followed; its id.
fn service(dir: &Path, settings: Option<&str>, plugins: Option<&str>) -> (Arc<State>, String) {
    let shop = crate::paths::canonical(dir).unwrap().join("shop");
    let hive = dir.join("hive");
    for folder in [&shop, &hive, &dir.join("bin")] {
        std::fs::create_dir_all(folder).unwrap();
    }
    for (name, text) in [("settings.json", settings), ("plugins.json", plugins)] {
        if let Some(text) = text {
            std::fs::write(hive.join(name), text).unwrap();
        }
    }
    let mut git = std::process::Command::new("git");
    git.env("GIT_CONFIG_GLOBAL", "/dev/null");
    git.env("GIT_CONFIG_NOSYSTEM", "1");
    let made = git.args(["init", "-q"]).arg(&shop).status().unwrap();
    assert!(made.success());
    let state = super::super::test_state(&hive);
    let shop = shop.to_string_lossy().into_owned();
    state.projects.add(&shop).unwrap();
    let path = OsString::from(dir.join("bin"));
    login(&state, path, true);
    (state, shop)
}

/// The user's `PATH` is `path`, `said` by their shell or not.
fn login(state: &State, path: OsString, said: bool) {
    let path = crate::wrapper::UserPath { path, said };
    state.user_path.send_replace(Some(path));
}

/// The settings that allow the project `<dir>/shop` as before, with `code`.
fn allowed(dir: &Path, code: Value) -> String {
    let shop = crate::paths::canonical(dir).unwrap().join("shop");
    let projects = json!({shop.to_string_lossy(): {"code": true}});
    json!({"code": code, "projects": projects}).to_string()
}

/// `name` in `<dir>/<folder>`, which notes in `<dir>/ran` that it ran.
fn program(dir: &Path, folder: &str, name: &str) {
    std::fs::create_dir_all(dir.join(folder)).unwrap();
    let script = format!(
        "#!/bin/sh\necho {name} >> '{}'\n",
        dir.join("ran").display()
    );
    crate::program::write_program(&dir.join(folder).join(name), script);
}

fn file(dir: &Path, name: &str) -> Option<String> {
    std::fs::read_to_string(dir.join("hive").join(name)).ok()
}

fn json_of(dir: &Path, name: &str) -> Value {
    serde_json::from_str(&file(dir, name).unwrap()).unwrap()
}

/// Reads the plugins, as at start, and waits for the change it begins.
async fn read(state: &Arc<State>) -> Change {
    state.reload_plugins().await;
    state.code_change_tried().await;
    *state.code_change.borrow()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_change_is_made_once_and_an_older_hive_finds_what_it_knew() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    program(dir, "bin", "rust-analyzer");
    let text = allowed(dir, json!({"off": ["go", "swift", "My_lang"]}));
    let (state, shop) = service(dir, Some(&text), None);
    let (_app, mut told, _) = super::super::test_app(&state, None);
    // Before: the one answer is about every language of Hive's.
    assert_eq!(state.code_view().projects[&shop].code, Some(true));
    assert_eq!(read(&state).await, Change::Made);
    // Off, Go has no answer. One off with no plugin is not offered later.
    let answers = json!({"rust": true, "typescript": "before"});
    let kept = || json_of(dir, "settings.json")["projects"][&shop].clone();
    assert_eq!(kept()["code_languages"], answers);
    assert_eq!(kept()["code"], json!(true));
    let recorded = json!({"languages_changed": true, "offered": ["swift"]});
    assert_eq!(json_of(dir, "plugins.json"), recorded);
    // The apps have the settings; nothing more is allowed by the old answer.
    let mut sent = Vec::new();
    while let Ok(frame) = told.try_recv() {
        if let Ok(Control::Settings { settings, .. }) = frame.to_control() {
            sent.push(settings);
        }
    }
    assert_eq!(sent, [state.settings.get().0]);
    let view = state.code_view();
    assert_eq!(view.projects[&shop].code, None);
    assert_eq!(view.projects[&shop].answer("rust"), Some(true));
    assert!(!view.projects[&shop].before("python"));
    // A server added since asks: read again, or started again, nothing is changed.
    program(dir, "bin", "gopls");
    program(dir, "bin", "pyright-langserver");
    let settled = (file(dir, "settings.json"), file(dir, "plugins.json"));
    assert_eq!(read(&state).await, Change::Made);
    let (again, _) = service(dir, None, None);
    assert_eq!(*again.code_change.borrow(), Change::NotYet);
    assert_eq!(read(&again).await, Change::Made);
    assert_eq!(
        settled,
        (file(dir, "settings.json"), file(dir, "plugins.json"))
    );
}

/// 38.21d asks for a plugin's `servers` entry, which ran under the project's one answer: the
/// change answers for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugins_server_that_ran_has_its_answer() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    program(dir, "bin", "zls");
    let zig = json!({
        "schema": 1, "api": "1.0", "id": "rust", "name": "Zig", "version": "1.0.0",
        "permissions": {"process": ["zls"]},
        "servers": [{"language": "zig", "files": ["*.zig"], "program": "zls"}],
    });
    let plugin = dir.join("hive/plugins/rust");
    std::fs::create_dir_all(&plugin).unwrap();
    std::fs::write(plugin.join("hive-plugin.json"), zig.to_string()).unwrap();
    // Of the id of one of Hive's: its entry is as it was, and says nothing of Hive's.
    let entry = json!({
        "enabled": true, "source": {"kind": "folder", "path": "/src/zig"},
        "granted": {"process": ["zls"]},
    });
    let plugins = json!({"plugins": {"rust": entry}}).to_string();
    let text = allowed(dir, json!({}));
    let (state, shop) = service(dir, Some(&text), Some(&plugins));
    assert_eq!(read(&state).await, Change::Made);
    let kept = &state.settings.get().0.projects[&shop];
    let answers = json!({"typescript": "before", "zig": true});
    assert_eq!(json!(kept.code_languages), answers);
    let recorded = json!({"languages_changed": true, "plugins": {"rust": entry}});
    assert_eq!(json_of(dir, "plugins.json"), recorded);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_of_a_project_runs_for_the_change() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    program(dir, "shop/bin", "rust-analyzer");
    let text = allowed(dir, json!({}));
    let (state, shop) = service(dir, Some(&text), None);
    let host = super::super::code::host(&state, dir.join("cache"), false);
    state.code.set_host(host);
    let bin = Path::new(&shop).join("bin");
    login(&state, bin.into_os_string(), true);
    assert_eq!(read(&state).await, Change::Made);
    let kept = &state.settings.get().0.projects[&shop];
    assert_eq!(kept.answer("rust"), Some(true));
    assert!(!dir.join("ran").exists());
}

/// `plugins.json` has one writer at a time.
#[tokio::test(flavor = "multi_thread")]
async fn the_change_is_recorded_after_a_change_of_the_plugins_under_way() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let (state, _) = service(dir, Some(&allowed(dir, json!({}))), None);
    let changing = state.plugin_changes.lock().await;
    state.reload_plugins().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(file(dir, "plugins.json"), None);
    assert_eq!(*state.code_change.borrow(), Change::Trying);
    drop(changing);
    state.code_change_tried().await;
    assert_eq!(*state.code_change.borrow(), Change::Made);
    let recorded = json!({"languages_changed": true});
    assert_eq!(json_of(dir, "plugins.json"), recorded);
}

/// Nothing refused, off or never asked is turned on, and no settings are written for nothing.
#[tokio::test(flavor = "multi_thread")]
async fn where_nothing_was_allowed_nothing_is_written_but_that_it_was_done() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    program(dir, "bin", "rust-analyzer");
    let (state, _) = service(dir, None, None);
    assert_eq!(read(&state).await, Change::Made);
    assert_eq!(file(dir, "settings.json"), None);
    let recorded = json!({"languages_changed": true});
    assert_eq!(json_of(dir, "plugins.json"), recorded);
    let refused = allowed(dir, json!({})).replace("true", "false");
    std::fs::remove_file(dir.join("hive/plugins.json")).unwrap();
    let (state, shop) = service(dir, Some(&refused), None);
    assert_eq!(read(&state).await, Change::Made);
    assert_eq!(file(dir, "settings.json").unwrap(), refused);
    assert_eq!(
        state.code_view().projects[&shop].answer("rust"),
        Some(false)
    );
}

/// A file that cannot be used stops the change whole: what was allowed stands as it did, and the
/// next start, the file mended, makes it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_cannot_be_used_leaves_everything_as_it_was() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let text = allowed(dir, json!({}));
    for plugins in ["{", r#"{"offered": {}}"#] {
        // The second is read, and found wrong only once the settings are saved.
        let off = allowed(dir, json!({"off": ["swift"]}));
        let (state, shop) = service(dir, Some(&off), Some(plugins));
        assert_eq!(read(&state).await, Change::Failed, "{plugins}");
        assert_eq!(file(dir, "plugins.json").unwrap(), plugins);
        let kept: Settings = serde_json::from_str(&file(dir, "settings.json").unwrap()).unwrap();
        assert_eq!(kept.projects[&shop].code_languages, Default::default());
        assert!(state.code_view().projects[&shop].before("rust"));
        // Not tried again by this service.
        std::fs::remove_file(dir.join("hive/plugins.json")).unwrap();
        assert_eq!(read(&state).await, Change::Failed);
        assert_eq!(file(dir, "plugins.json"), None);
    }
    let (state, _) = service(dir, Some("{"), None);
    assert_eq!(read(&state).await, Change::Failed);
    assert_eq!(file(dir, "plugins.json"), None);
    assert_eq!(file(dir, "settings.json").unwrap(), "{");
    program(dir, "bin", "rust-analyzer");
    let (state, shop) = service(dir, Some(&text), None);
    assert_eq!(read(&state).await, Change::Made);
    let kept = &state.settings.get().0.projects[&shop];
    assert_eq!(kept.answer("rust"), Some(true));
}

/// What an older Hive saves of both files (the keys it knows alone): the next start makes the
/// change again, and what was refused since stays so.
#[tokio::test(flavor = "multi_thread")]
async fn after_an_older_hive_wrote_the_files_what_was_refused_stays_so() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    program(dir, "bin", "rust-analyzer");
    program(dir, "bin", "pyright-langserver");
    let text = allowed(dir, json!({"off": ["go"]}));
    let (state, shop) = service(dir, Some(&text), None);
    assert_eq!(read(&state).await, Change::Made);
    let (session, mut told, _) = super::super::test_app(&state, None);
    let refuse = (shop.clone(), Some("rust".to_owned()));
    state.trust_project(&session, refuse, false).await;
    let reply = told.try_recv().unwrap().to_control().unwrap();
    assert!(matches!(reply, Control::Settings { .. }), "{reply:?}");
    // The old "allowed" went, said of nothing else.
    let kept = &json_of(dir, "settings.json")["projects"][&shop];
    assert_eq!(kept["code"], Value::Null);
    let answers = json!({"python": "before", "rust": false, "typescript": "before"});
    assert_eq!(kept["code_languages"], answers);
    let older = json!({"code": {"off": ["go"]}, "projects": {(shop.clone()): {"code": null}}});
    let (state, _) = service(dir, Some(&older.to_string()), Some(r#"{"plugins": {}}"#));
    assert_eq!(read(&state).await, Change::Made);
    let kept = &state.settings.get().0;
    assert_eq!(kept.projects[&shop].answer("rust"), None);
    assert_eq!(kept.code.off, ["go"]);
}

/// A remote service reads no plugins and has no `plugins.json`: nothing is changed.
#[tokio::test(flavor = "multi_thread")]
async fn a_remote_service_keeps_the_answer_from_before() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let text = allowed(dir, json!({}));
    let (mut state, shop) = service(dir, Some(&text), None);
    Arc::get_mut(&mut state).unwrap().plugins_dir = None;
    assert_eq!(read(&state).await, Change::NotYet);
    state.clone().change_code().await;
    assert_eq!(*state.code_change.borrow(), Change::Failed);
    assert_eq!(file(dir, "settings.json").unwrap(), text);
    assert!(state.code_view().projects[&shop].before("rust"));
}

/// What waits for the change waits so long at most, and nothing waits again then.
#[tokio::test]
async fn a_change_that_never_ends_holds_no_file_for_long() {
    let temp = tempfile::tempdir().unwrap();
    let (state, _) = service(temp.path(), None, None);
    assert!(state.code_change_due(false));
    assert!(!state.code_change_due(false));
    state.code_change_within(Duration::from_millis(20)).await;
    assert_eq!(*state.code_change.borrow(), Change::Failed);
    let again = state.code_change_within(Duration::MAX);
    let again = tokio::time::timeout(Duration::from_secs(10), again).await;
    assert_eq!(again, Ok(()));
    // Written, it means the new already; what waits still waits for the servers, so long at most.
    state.code_change.send_replace(Change::Applying);
    assert!(state.code_changed());
    let waiting = state.code_change_within(Duration::MAX);
    let waiting = tokio::time::timeout(Duration::from_millis(50), waiting).await;
    assert!(waiting.is_err());
    state.code_change_within(Duration::from_millis(20)).await;
    assert_eq!(*state.code_change.borrow(), Change::Made);
    // One that ended just then stays as it ended.
    state.code_change.send_replace(Change::Made);
    state.give_up_code_change();
    assert_eq!(*state.code_change.borrow(), Change::Made);
}

/// A project of the settings that is no longer followed is changed too, by what its folder has.
#[tokio::test(flavor = "multi_thread")]
async fn a_project_no_longer_followed_is_changed_by_its_own_folder() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    program(dir, "left/.venv/bin", "pyright-langserver");
    let left = dir.join("left").to_string_lossy().into_owned();
    let text = json!({"projects": {(left.clone()): {"code": true}}}).to_string();
    let (state, _) = service(dir, Some(&text), None);
    assert_eq!(read(&state).await, Change::Made);
    let kept = &state.settings.get().0.projects[&left];
    let answers = json!({"python": "before", "typescript": "before"});
    assert_eq!(json!(kept.code_languages), answers);
    assert!(!dir.join("ran").exists());
}

/// The user's shell does not say its `PATH`, at this start or ever: what is not found keeps the
/// answer from before, and the change is made all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_shell_that_does_not_answer_takes_no_answer_away() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    program(dir, "bin", "rust-analyzer");
    let (state, shop) = service(dir, Some(&allowed(dir, json!({}))), None);
    login(&state, "/nowhere".into(), false);
    assert_eq!(read(&state).await, Change::Made);
    let recorded = json!({"languages_changed": true});
    assert_eq!(json_of(dir, "plugins.json"), recorded);
    let project = &state.code_view().projects[&shop];
    assert!(project.before("rust") && project.before("python"));
    // It answers at the next start: the server there is still allowed.
    let (again, _) = service(dir, None, None);
    assert_eq!(read(&again).await, Change::Made);
    assert!(again.code_view().projects[&shop].before("rust"));
}

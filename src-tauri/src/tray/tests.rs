use super::*;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, Channel, InvokeBody, InvokeResponseBody};
use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, INVOKE_KEY};
use tauri::webview::InvokeRequest;

fn agent(id: &str, title: &str, state: AgentState, space: Option<&str>) -> Agent {
    (id.into(), title.into(), state, space.map(Into::into))
}

/// An enabled menu item.
fn item(id: &str, text: &str) -> Entry {
    Entry::Item {
        id: id.into(),
        text: text.into(),
        enabled: true,
    }
}

/// A disabled line of text, its id `note:<name>`.
fn text(name: &str, text: &str) -> Entry {
    Entry::Item {
        id: format!("note:{name}"),
        text: text.into(),
        enabled: false,
    }
}

fn show() -> Entry {
    item("show", "Show Hive")
}

#[test]
fn the_menu_lists_the_pending_agents_then_the_usage_then_show_hive() {
    let agents = [
        agent("a1", "fix login", AgentState::WaitingPermission, None),
        agent("a2", "Claude", AgentState::WaitingYou, Some("Work")),
    ];
    let usage = [
        "Session 42% · resets 14:30".to_owned(),
        "Week 41% · resets Mon 09:00".to_owned(),
    ];
    assert_eq!(
        entries(&agents, &usage),
        [
            item("agent:a1", "fix login — waiting for permission"),
            item("agent:a2", "Claude — Work · waiting for you"),
            Entry::Separator,
            text("usage0", "Session 42% · resets 14:30"),
            text("usage1", "Week 41% · resets Mon 09:00"),
            Entry::Separator,
            show(),
        ]
    );
}

#[test]
fn with_nobody_pending_and_no_usage_the_menu_says_so() {
    assert_eq!(
        entries(&[], &[]),
        [text("none", "No agent needs you"), Entry::Separator, show()]
    );
}

#[test]
fn the_menu_lists_at_most_max_agents_and_counts_the_rest() {
    let many: Vec<Agent> = (0..MAX_AGENTS + 2)
        .map(|i| agent(&format!("a{i}"), "Claude", AgentState::Error, None))
        .collect();
    let all = entries(&many[..MAX_AGENTS], &[]);
    assert_eq!(all.len(), MAX_AGENTS + 2, "no count when every one fits");
    assert_eq!(all[MAX_AGENTS - 1], item("agent:a19", "Claude — error"));
    let cut = entries(&many, &[]);
    assert_eq!(cut.len(), MAX_AGENTS + 3);
    assert_eq!(cut[MAX_AGENTS], text("more", "2 more in Hive"));
}

#[test]
fn the_menu_shows_at_most_max_usage_lines() {
    let usage: Vec<String> = (0..=MAX_USAGE).map(|i| format!("line {i}")).collect();
    let menu = entries(&[], &usage);
    assert_eq!(menu.len(), 1 + 1 + MAX_USAGE + 2);
    assert_eq!(menu[1 + MAX_USAGE], text("usage3", "line 3"));
}

#[test]
fn menu_texts_lose_control_characters_and_long_ones_are_cut() {
    let exact = "x".repeat(MAX_TEXT - 3);
    let agents = [
        agent("a1", "fix\u{7} login\n", AgentState::Error, None),
        agent("a2", &exact, AgentState::Idle, None),
        agent("a3", &"y".repeat(MAX_TEXT), AgentState::Idle, None),
    ];
    let menu = entries(&agents, &["Session\u{1b} 1%".to_owned()]);
    assert_eq!(menu[0], item("agent:a1", "fix login — error"));
    // MAX_TEXT - 3 characters and " — idle" are four too many: cut to MAX_TEXT, "…" last.
    let Entry::Item { text: long, .. } = &menu[1] else {
        panic!("an item")
    };
    assert_eq!(long.chars().count(), MAX_TEXT);
    assert!(long.ends_with("x —…"), "{long}");
    let Entry::Item { text: cut, .. } = &menu[2] else {
        panic!("an item")
    };
    assert_eq!(*cut, format!("{}…", "y".repeat(MAX_TEXT - 1)));
    assert_eq!(menu[4], text("usage0", "Session 1%"));
    // A text of exactly MAX_TEXT characters is kept whole.
    let whole = "z".repeat(MAX_TEXT);
    assert_eq!(
        entries(&[], std::slice::from_ref(&whole))[2],
        text("usage0", &whole)
    );
}

#[test]
fn each_state_reads_as_the_sidebar_says_it() {
    let texts = [
        (AgentState::WaitingPermission, "waiting for permission"),
        (AgentState::WaitingPlan, "waiting for plan approval"),
        (AgentState::WaitingAnswer, "waiting for your answer"),
        (AgentState::Error, "error"),
        (AgentState::WaitingYou, "waiting for you"),
        (AgentState::Working, "working"),
        (AgentState::WithSubagents, "running subagents"),
        (AgentState::Idle, "idle"),
        (AgentState::Ended, "ended"),
    ];
    for (state, text) in texts {
        assert_eq!(state_text(state), text);
    }
}

const AMBER: [u8; 3] = [0xa3, 0x6a, 0x00];
const RED: [u8; 3] = [0xcc, 0x32, 0x3e];

#[test]
fn the_icon_is_amber_when_an_agent_needs_you_red_on_error_else_a_template() {
    // 33.20 (identity.md §5.1, the human's Q2): Hive Light's amber and red; neutral while
    // agents only work.
    for state in [
        AgentState::WaitingPermission,
        AgentState::WaitingPlan,
        AgentState::WaitingAnswer,
        AgentState::WaitingYou,
        // One the user keeps pending, or whose reminder came (36.9).
        AgentState::Idle,
    ] {
        assert_eq!(tint(state, true), Some(AMBER), "{state:?}");
        // Seen (15.6), put off (36.9) or a teammate's (29.16): as the bell's count, nothing.
        assert_eq!(tint(state, false), None, "{state:?}");
    }
    assert_eq!(tint(AgentState::Error, true), Some(RED));
    assert_eq!(tint(AgentState::Error, false), None);
    // Working, with subagents and ended are calm.
    for state in [
        AgentState::Working,
        AgentState::WithSubagents,
        AgentState::Ended,
    ] {
        assert_eq!(tint(state, true), None, "{state:?}");
        assert_eq!(tint(state, false), None, "{state:?}");
    }
}

/// The alpha of the pixel at (`x`, `y`).
fn alpha(icon: &Icon, x: u32, y: u32) -> u8 {
    icon.rgba[((y * SIZE + x) * 4 + 3) as usize]
}

fn total_alpha(icon: &Icon) -> u64 {
    icon.rgba
        .iter()
        .skip(3)
        .step_by(4)
        .map(|a| u64::from(*a))
        .sum()
}

/// The pixel at (`x`, `y`) of the icon shown on a 1x screen, at half its size: the average of
/// its 2×2 pixels.
fn alpha_1x(icon: &Icon, x: u32, y: u32) -> u32 {
    let (x, y) = (x * 2, y * 2);
    [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)]
        .into_iter()
        .map(|(x, y)| u32::from(alpha(icon, x, y)))
        .sum::<u32>()
        / 4
}

#[test]
fn a_calm_icon_is_the_anel_as_a_template() {
    for calm in [
        None,
        Some((AgentState::Idle, false)),
        Some((AgentState::Working, true)),
        Some((AgentState::WaitingPermission, false)),
    ] {
        let icon = icon(calm);
        assert!(icon.template);
        assert_eq!(icon.rgba.len(), (SIZE * SIZE * 4) as usize);
        assert!(icon.rgba.chunks(4).all(|p| p[..3] == [0, 0, 0]));
        // Five walls in one piece: the left and right walls and the bottom corner.
        assert_eq!(alpha(&icon, 5, 18), 255, "the left wall");
        assert_eq!(alpha(&icon, 29, 18), 255, "the right wall");
        assert_eq!(alpha(&icon, 17, 30), 255, "the bottom corner");
        assert_eq!(alpha(&icon, 6, 26), 239, "an edge, anti-aliased");
        // The sixth wall at the upper right, apart: open on both of its sides.
        assert_eq!(alpha(&icon, 22, 6), 255, "the sixth wall");
        assert_eq!(alpha(&icon, 17, 7), 0, "the opening before it");
        assert_eq!(alpha(&icon, 28, 12), 0, "the opening after it");
        // Hollow in the middle, empty at the corners.
        assert_eq!(alpha(&icon, SIZE / 2, SIZE / 2), 0);
        assert_eq!(alpha(&icon, 0, 0), 0);
        assert_eq!(alpha(&icon, SIZE - 1, SIZE - 1), 0);
        assert_eq!(total_alpha(&icon), 71_432, "the Anel's area");
    }
}

#[test]
fn a_point_on_an_edge_is_inside_on_the_left_outside_on_the_right() {
    // Half-open, as a pixel's samples between two shapes count once: a square's left edge is its
    // own, its right edge is not; inside is inside, beyond is not.
    let square = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
    assert!(inside(&square, (0.0, 1.0)));
    assert!(!inside(&square, (2.0, 1.0)));
    assert!(inside(&square, (1.0, 1.0)));
    assert!(!inside(&square, (3.0, 1.0)));
    assert!(!inside(&square, (-1.0, 1.0)));
    // A corner level with the point is crossed once: left of a triangle's tip is outside it.
    let arrow = [(0.0, 0.0), (2.0, 1.0), (0.0, 2.0)];
    assert!(!inside(&arrow, (-1.0, 1.0)));
    assert!(inside(&arrow, (0.5, 1.0)));
    // No polygon, nothing inside (and no panic).
    assert!(!inside(&[], (0.0, 0.0)));
}

#[test]
fn at_1x_the_sixth_wall_stays_apart() {
    // A 1x screen shows the icon at half its pixels: the walls stay solid and both openings
    // stay open (identity.md §3: the mark is never used below 16 px; here it is 18).
    let icon = icon(None);
    for (x, y) in [(3, 8), (14, 9), (11, 3), (8, 15)] {
        assert!(alpha_1x(&icon, x, y) >= 250, "a wall at ({x}, {y})");
    }
    for (x, y) in [(8, 3), (13, 6)] {
        assert!(alpha_1x(&icon, x, y) < 16, "an opening at ({x}, {y})");
    }
}

/// The icon's alpha mask: its shape, whatever its colour.
fn mask(icon: &Icon) -> Vec<u8> {
    icon.rgba.iter().skip(3).step_by(4).copied().collect()
}

#[test]
fn an_urgent_icon_is_the_same_anel_only_in_its_colour() {
    let calm = icon(None);
    let urgent = [
        (AgentState::WaitingPermission, true, AMBER),
        (AgentState::WaitingPlan, true, AMBER),
        (AgentState::WaitingAnswer, true, AMBER),
        (AgentState::WaitingYou, true, AMBER),
        (AgentState::Idle, true, AMBER),
        (AgentState::Error, true, RED),
    ];
    for (state, pending, colour) in urgent {
        let icon = icon(Some((state, pending)));
        assert!(!icon.template, "{state:?} carries a colour");
        assert_eq!(icon.rgba.len(), calm.rgba.len());
        assert!(icon.rgba.chunks(4).all(|p| p[..3] == colour), "{state:?}");
        // The same shape as the calm template, so never filled.
        assert_eq!(mask(&icon), mask(&calm), "{state:?}");
        assert_eq!(alpha(&icon, SIZE / 2, SIZE / 2), 0, "{state:?} is hollow");
        assert_eq!(total_alpha(&icon), 71_432);
    }
}

#[test]
fn the_tooltip_counts_the_pending_agents() {
    assert_eq!(tooltip(0), "Hive");
    assert_eq!(tooltip(1), "Hive — 1 agent needs you");
    assert_eq!(tooltip(3), "Hive — 3 agents need you");
}

/// The views a test tray was asked to show.
type Shown = Arc<Mutex<Vec<Tray>>>;

fn with_tray() -> (Hive, Shown) {
    let shown = Shown::default();
    let seen = Arc::clone(&shown);
    let hive = Hive::new("/nonexistent/hive-test".into(), vec![]).with_tray(move |view| {
        seen.lock().unwrap().push(view);
        Ok(())
    });
    (hive, shown)
}

#[test]
fn set_tray_shows_the_view_or_removes_the_tray_when_the_setting_is_off() {
    let (hive, shown) = with_tray();
    let agents = [agent("a1", "fix login", AgentState::Error, None)];
    let urgent = Some((AgentState::Error, true));
    assert_eq!(hive.set_tray(true, urgent, &agents, &[]), Ok(()));
    assert_eq!(hive.set_tray(false, urgent, &agents, &[]), Ok(()));
    let shown = shown.lock().unwrap();
    assert_eq!(
        *shown,
        [
            Tray::Show(view(Some(icon(urgent)), &agents, &[])),
            Tray::Remove
        ]
    );
    let Tray::Show(view) = &shown[0] else {
        panic!("shown")
    };
    assert_eq!(view.tooltip, "Hive — 1 agent needs you");
    assert!(!view.icon.as_ref().unwrap().template);
    assert_eq!(view.entries[0], item("agent:a1", "fix login — error"));
}

/// Whether each view the tray was asked to show carried an icon.
fn icons(shown: &Shown) -> Vec<bool> {
    let shown = shown.lock().unwrap();
    let carried = |tray: &Tray| matches!(tray, Tray::Show(View { icon: Some(_), .. }));
    shown.iter().map(carried).collect()
}

#[test]
fn the_icon_is_drawn_again_only_when_the_most_urgent_state_changes() {
    let (hive, shown) = with_tray();
    let error = Some((AgentState::Error, true));
    for urgent in [None, None, error, error, None] {
        assert_eq!(hive.set_tray(true, urgent, &[], &[]), Ok(()));
    }
    assert_eq!(icons(&shown), [true, false, true, false, true]);
    // Once removed, the next tray is new: it gets the icon again.
    assert_eq!(hive.set_tray(false, None, &[], &[]), Ok(()));
    assert_eq!(hive.set_tray(true, None, &[], &[]), Ok(()));
    assert!(icons(&shown)[6]);
    // A tray the OS refused shows nothing: the next view draws it again.
    let fails = Mutex::new(true);
    let tried = Shown::default();
    let seen = Arc::clone(&tried);
    let hive = Hive::new("/nonexistent/hive-test".into(), vec![]).with_tray(move |view| {
        seen.lock().unwrap().push(view);
        match std::mem::replace(&mut *fails.lock().unwrap(), false) {
            true => Err("no status bar".into()),
            false => Ok(()),
        }
    });
    assert!(hive.set_tray(true, None, &[], &[]).is_err());
    assert_eq!(hive.set_tray(true, None, &[], &[]), Ok(()));
    assert_eq!(hive.set_tray(true, None, &[], &[]), Ok(()));
    assert_eq!(icons(&tried), [true, true, false]);
}

#[test]
fn set_tray_refuses_an_agent_id_longer_than_max_id() {
    let (hive, shown) = with_tray();
    let fits = [agent(
        &"a".repeat(MAX_ID),
        "Claude",
        AgentState::Error,
        None,
    )];
    assert_eq!(hive.set_tray(true, None, &fits, &[]), Ok(()));
    let long = [
        agent("a1", "Claude", AgentState::Error, None),
        agent(&"a".repeat(MAX_ID + 1), "Claude", AgentState::Error, None),
    ];
    assert_eq!(
        hive.set_tray(true, None, &long, &[]),
        Err(format!("an agent id is longer than {MAX_ID} bytes"))
    );
    assert_eq!(shown.lock().unwrap().len(), 1, "nothing shown for it");
}

/// A platform tray that records each call, the tray `found` (its id), and fails the call that
/// starts with `fail`.
#[derive(Default)]
struct FakeHost {
    found: Option<u8>,
    fail: Option<&'static str>,
    calls: std::cell::RefCell<Vec<String>>,
}

impl FakeHost {
    fn found(found: u8) -> Self {
        let found = Some(found);
        Self {
            found,
            ..Self::default()
        }
    }

    fn call(&self, call: String) -> Result<(), String> {
        let failed = self.fail.is_some_and(|fail| call.starts_with(fail));
        self.calls.borrow_mut().push(call.clone());
        match failed {
            true => Err(format!("refused {call}")),
            false => Ok(()),
        }
    }

    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl Host for FakeHost {
    type Shown = u8;
    /// A menu is its number among those made.
    type Menu = usize;

    fn find(&self) -> Option<u8> {
        self.calls.borrow_mut().push("find".into());
        self.found
    }

    fn remove(&self) {
        self.calls.borrow_mut().push("remove".into());
    }

    fn menu(&self) -> Result<usize, String> {
        let made = self.calls().iter().filter(|c| *c == "menu").count();
        self.call("menu".into()).map(|()| made)
    }

    fn item(&self, menu: &usize, id: &str, text: &str, enabled: bool) -> Result<(), String> {
        self.call(format!("item {menu} {id} {text} {enabled}"))
    }

    fn separator(&self, menu: &usize) -> Result<(), String> {
        self.call(format!("separator {menu}"))
    }

    fn set_icon(&self, shown: &u8, icon: Icon) -> Result<(), String> {
        let tinted = icon.rgba.chunks(4).any(|pixel| pixel[..3] != [0, 0, 0]);
        let (size, template) = (icon.rgba.len(), icon.template);
        self.call(format!("icon {shown} {size} {tinted} {template}"))
    }

    fn set_tooltip(&self, shown: &u8, tooltip: String) -> Result<(), String> {
        self.call(format!("tooltip {shown} {tooltip}"))
    }

    fn set_menu(&self, shown: &u8, menu: usize) -> Result<(), String> {
        self.call(format!("menu of {shown} {menu}"))
    }

    fn create(&self, icon: Icon, tooltip: String, menu: usize) -> Result<(), String> {
        let (size, template) = (icon.rgba.len(), icon.template);
        self.call(format!("create {size} {template} {tooltip} {menu}"))
    }
}

/// What the fake tray recorded for each entry of a view with one agent and one usage line.
fn one_agent() -> (View, [String; 5]) {
    let agents = [agent("a1", "fix", AgentState::Error, None)];
    let entries = [
        "item 0 agent:a1 fix — error true".to_owned(),
        "separator 0".into(),
        "item 0 note:usage0 Session 1% false".into(),
        "separator 0".into(),
        "item 0 show Show Hive true".into(),
    ];
    (view(None, &agents, &["Session 1%".into()]), entries)
}

#[test]
fn a_view_updates_the_tray_found_or_creates_one() {
    let urgent = Some((AgentState::Error, true));
    let bytes = (SIZE * SIZE * 4) as usize;
    // Found: its menu made first, then the icon (only when the view has one), the tooltip and
    // the menu set.
    let (calm, entries) = one_agent();
    let tray = FakeHost::found(7);
    assert_eq!(place(&tray, calm.clone()), Ok(()));
    let mut want = vec!["find".to_owned(), "menu".into()];
    want.extend(entries.clone());
    want.extend([
        "tooltip 7 Hive — 1 agent needs you".into(),
        "menu of 7 0".into(),
    ]);
    assert_eq!(tray.calls(), want);
    let tray = FakeHost::found(7);
    let tinted = View {
        icon: Some(icon(urgent)),
        ..calm.clone()
    };
    assert_eq!(place(&tray, tinted.clone()), Ok(()));
    assert_eq!(tray.calls()[7..8], [format!("icon 7 {bytes} true false")]);
    assert_eq!(tray.calls().len(), 10);
    // None found: a new one with the icon, the tooltip and the menu.
    let tray = FakeHost::default();
    assert_eq!(place(&tray, tinted), Ok(()));
    let mut want = vec!["find".to_owned(), "menu".into()];
    want.extend(entries);
    want.push(format!("create {bytes} false Hive — 1 agent needs you 0"));
    assert_eq!(tray.calls(), want);
    let tray = FakeHost::default();
    let template = View {
        icon: Some(icon(None)),
        ..calm.clone()
    };
    assert_eq!(place(&tray, template.clone()), Ok(()));
    let created = format!("create {bytes} true Hive — 1 agent needs you 0");
    assert_eq!(tray.calls().last(), Some(&created));
    // Back to calm on the tray found: the icon is set again, drawn as a template.
    let tray = FakeHost::found(7);
    assert_eq!(place(&tray, template), Ok(()));
    assert_eq!(tray.calls()[7..8], [format!("icon 7 {bytes} false true")]);
    // No new tray without an icon: nothing made.
    let tray = FakeHost::default();
    let gone = Err("the menu bar icon is gone".into());
    assert_eq!(place(&tray, calm), gone);
    assert_eq!(tray.calls(), ["find"]);
}

#[test]
fn a_tray_call_that_fails_stops_the_view_there() {
    let (_, entries) = one_agent();
    let tinted = || View {
        icon: Some(icon(Some((AgentState::Error, true)))),
        ..one_agent().0
    };
    let failing = |found: Option<u8>, fail: &'static str| {
        let tray = FakeHost {
            found,
            fail: Some(fail),
            ..FakeHost::default()
        };
        let result = place(&tray, tinted());
        let last = tray.calls().last().cloned().unwrap();
        (result, last, tray.calls().len())
    };
    for (fail, step) in [
        ("menu", 2),
        ("item 0 agent", 3),
        ("separator", 4),
        ("icon", 8),
        ("tooltip", 9),
        ("menu of", 10),
    ] {
        let (result, last, calls) = failing(Some(7), fail);
        assert_eq!(result, Err(format!("refused {last}")), "{fail}");
        assert!(last.starts_with(fail), "{fail}: {last}");
        assert_eq!(calls, step, "{fail}: stops there");
    }
    let (result, last, calls) = failing(None, "create");
    assert_eq!(result, Err(format!("refused {last}")));
    assert_eq!(calls, 2 + entries.len() + 1);
    let (result, _, calls) = failing(None, "item");
    assert!(result.is_err());
    assert_eq!(calls, 3, "no tray without its menu");
}

#[test]
fn applying_shows_the_view_or_removes_the_tray() {
    let tray = FakeHost::found(7);
    assert_eq!(apply(&tray, Tray::Remove), Ok(()));
    assert_eq!(tray.calls(), ["remove"]);
    let (view, _) = one_agent();
    assert_eq!(apply(&tray, Tray::Show(view)), Ok(()));
    assert_eq!(tray.calls()[1..3], ["find", "menu"]);
    assert_eq!(tray.calls().last().map(String::as_str), Some("menu of 7 0"));
    let gone = FakeHost::default();
    let (view, _) = one_agent();
    let refused = Err("the menu bar icon is gone".into());
    assert_eq!(apply(&gone, Tray::Show(view)), refused);
}

#[test]
fn only_the_agents_and_show_hive_can_be_chosen() {
    let agents = [agent("a1", "Claude", AgentState::Error, None)];
    let menu = entries(&agents, &["Session 1%".to_owned()]);
    let enabled: Vec<(&str, bool)> = menu
        .iter()
        .filter_map(|entry| match entry {
            Entry::Item { id, enabled, .. } => Some((id.as_str(), *enabled)),
            Entry::Separator => None,
        })
        .collect();
    assert_eq!(
        enabled,
        [("agent:a1", true), ("note:usage0", false), ("show", true)]
    );
    let none = entries(&[], &[]);
    assert!(matches!(&none[0], Entry::Item { enabled: false, .. }));
}

#[test]
fn set_tray_fails_without_a_tray_or_when_the_os_refuses_it() {
    let none = Hive::new("/nonexistent/hive-test".into(), vec![]);
    let no_tray = Err("this app has no menu bar icon".to_owned());
    assert_eq!(none.set_tray(true, None, &[], &[]), no_tray);
    let refused = Hive::new("/nonexistent/hive-test".into(), vec![])
        .with_tray(|_| Err("no status bar".into()));
    assert_eq!(
        refused.set_tray(true, None, &[], &[]),
        Err("no status bar".into())
    );
}

/// A UI control channel and what it received.
fn ui() -> (Channel<Value>, std::sync::mpsc::Receiver<Value>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let channel = Channel::new(move |body| {
        let InvokeResponseBody::Json(json) = body else {
            panic!("control messages are JSON")
        };
        tx.send(serde_json::from_str(&json).unwrap()).unwrap();
        Ok(())
    });
    (channel, rx)
}

#[test]
fn the_ui_sets_the_tray_through_its_command() {
    let (hive, shown) = with_tray();
    let app = mock_builder()
        .manage(hive)
        .invoke_handler(tauri::generate_handler![crate::commands::set_tray])
        .build(mock_context(noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    let args = json!({
        "shown": true,
        "urgent": ["waiting_permission", true],
        "agents": [["a1", "fix login", "waiting_permission", "Work"]],
        "usage": ["Session 42% · resets 14:30"],
    });
    let request = InvokeRequest {
        cmd: "set_tray".into(),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: "tauri://localhost".parse().unwrap(),
        body: InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.to_string(),
    };
    let answer = get_ipc_response(&webview, request).map(|b| b.deserialize::<Value>().unwrap());
    assert_eq!(answer, Ok(Value::Null));
    let shown = shown.lock().unwrap();
    let Tray::Show(view) = &shown[0] else {
        panic!("shown")
    };
    assert_eq!(
        view.entries[..3],
        [
            item("agent:a1", "fix login — Work · waiting for permission"),
            Entry::Separator,
            text("usage0", "Session 42% · resets 14:30"),
        ]
    );
}

#[test]
fn choosing_an_agent_brings_hive_up_on_it_and_show_hive_only_brings_it_up() {
    let (channel, rx) = ui();
    let hive = Hive::new("/nonexistent/hive-test".into(), vec![]);
    crate::lock(&hive.link).ui = Some(channel);
    let app = mock_builder().build(mock_context(noop_assets())).unwrap();
    tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    // The window comes up; the mock runtime keeps no window state to check more with.
    assert!(chosen(app.handle(), &hive, "show"));
    assert!(rx.try_recv().is_err(), "nothing goes to the UI");
    assert!(!chosen(app.handle(), &hive, "elsewhere"));
    assert!(rx.try_recv().is_err());
    assert!(chosen(app.handle(), &hive, "agent:a1"));
    let clicked = json!({"type": "tray_clicked", "agent": "a1"});
    assert_eq!(rx.try_recv().unwrap(), clicked);
    // Without the window, the agent still reaches the UI (a reload brings it back).
    let windowless = mock_builder().build(mock_context(noop_assets())).unwrap();
    assert!(!chosen(windowless.handle(), &hive, "show"));
    assert!(!chosen(windowless.handle(), &hive, "agent:a1"));
    assert_eq!(rx.try_recv().unwrap(), clicked);
}

//! The menu bar icon (17.22): the agents' most urgent state as the icon, and a menu of the
//! pending agents and the usage ring's text. The UI sends what the service told it (#37); the
//! menu and the icon are built here and put on the tray through [`Host`] ([`apply`]); `main.rs`
//! holds only Tauri's side.

use hive_protocol::AgentState;
use serde_json::json;
use std::sync::{Mutex, PoisonError};
use tauri::{AppHandle, Runtime};

use crate::{bring_up, lock, printable, Hive};

/// The tray's id.
pub const TRAY: &str = "hive";
/// The menu item that only brings Hive up.
pub const SHOW: &str = "show";
/// The prefix of a pending agent's menu item id, before the agent's id.
pub const AGENT: &str = "agent:";
/// The most pending agents listed; the rest are counted in one line.
pub const MAX_AGENTS: usize = 20;
/// The most usage lines shown.
pub const MAX_USAGE: usize = 4;
/// The most characters of a menu text (an agent's title, a usage line).
pub const MAX_TEXT: usize = 80;
/// The longest agent id accepted, in bytes (the service's are UUIDs).
pub const MAX_ID: usize = 256;
/// The icon's side in pixels: 18 points at 2x, the menu bar's height for an icon.
pub const SIZE: u32 = 36;

/// A pending agent as the UI lists it: its id, its title (or "Claude"), its state and, when
/// there are several spaces, its space's name.
pub type Agent = (String, String, AgentState, Option<String>);

/// One line of the tray's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A menu item: an enabled one can be chosen (a pending agent, [`AGENT`] + its id, or "Show
    /// Hive", [`SHOW`]); a disabled one is a line of text ([`NOTE`] + a name for its id).
    Item {
        id: String,
        text: String,
        enabled: bool,
    },
    Separator,
}

/// The prefix of a disabled line's menu item id; choosing one does nothing.
pub const NOTE: &str = "note:";

/// A disabled line of text, its id [`NOTE`] + `name`.
fn note(name: &str, text: String) -> Entry {
    Entry::Item {
        id: format!("{NOTE}{name}"),
        text,
        enabled: false,
    }
}

/// The icon: `SIZE`×`SIZE` RGBA pixels of the Anel, drawn as a template (the menu bar's own
/// colour) or in the colour of the most urgent state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    pub rgba: Vec<u8>,
    pub template: bool,
}

/// What the tray shows. No `icon`: keep the one shown, as the most urgent state is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub icon: Option<Icon>,
    pub tooltip: String,
    pub entries: Vec<Entry>,
}

/// What to do with the tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tray {
    /// The setting is off: no icon.
    Remove,
    Show(View),
}

/// Applies a [`Tray`] to the platform's tray; given by `main.rs` (`with_tray`, [`apply`]).
pub type Apply = dyn Fn(Tray) -> Result<(), String> + Send + Sync;

/// The platform's tray and the most urgent state its icon shows (`None`: no icon shown yet), so
/// that the icon is drawn and set again only when that state changes.
pub struct Shown {
    apply: Box<Apply>,
    urgent: Mutex<Option<Option<(AgentState, bool)>>>,
}

/// The platform's tray, behind a trait so what the tray shows is decided and tested here
/// ([`apply`]); `main.rs` holds Tauri's side, each method one call.
pub trait Host {
    /// A tray shown.
    type Shown;
    /// A menu being made.
    type Menu;
    /// The tray [`TRAY`], if shown.
    fn find(&self) -> Option<Self::Shown>;
    /// Removes the tray [`TRAY`], if shown.
    fn remove(&self);
    /// A new, empty menu.
    fn menu(&self) -> Result<Self::Menu, String>;
    /// Adds an item to `menu`: `enabled`, it can be chosen.
    fn item(&self, menu: &Self::Menu, id: &str, text: &str, enabled: bool) -> Result<(), String>;
    fn separator(&self, menu: &Self::Menu) -> Result<(), String>;
    /// Sets the icon's pixels ([`Icon::rgba`], [`SIZE`]×[`SIZE`]).
    fn set_icon(&self, shown: &Self::Shown, rgba: Vec<u8>) -> Result<(), String>;
    /// Whether the icon is drawn as a template ([`Icon::template`]).
    fn set_template(&self, shown: &Self::Shown, template: bool) -> Result<(), String>;
    fn set_tooltip(&self, shown: &Self::Shown, tooltip: String) -> Result<(), String>;
    fn set_menu(&self, shown: &Self::Shown, menu: Self::Menu) -> Result<(), String>;
    /// Shows a new tray [`TRAY`] with `icon`, `tooltip` and `menu`, which opens on a left click
    /// too; choosing an item goes to [`chosen`].
    fn create(&self, icon: Icon, tooltip: String, menu: Self::Menu) -> Result<(), String>;
}

/// Applies `wanted` to the platform's tray: removes it, or shows the view ([`place`]).
pub fn apply<H: Host>(host: &H, wanted: Tray) -> Result<(), String> {
    match wanted {
        Tray::Remove => {
            host.remove();
            Ok(())
        }
        Tray::Show(view) => place(host, view),
    }
}

/// Shows `view` on the tray found (updated in place: the icon only when the view has one) or on
/// a new one. A new tray needs an icon: without one (the tray gone behind Hive's back) it fails,
/// and the next view draws it again. The menu is made first; the first failure stops it.
pub fn place<H: Host>(host: &H, view: View) -> Result<(), String> {
    let View {
        icon,
        tooltip,
        entries,
    } = view;
    match (host.find(), icon) {
        (None, None) => Err("the menu bar icon is gone".into()),
        (None, Some(icon)) => host.create(icon, tooltip, menu(host, &entries)?),
        (Some(shown), icon) => {
            let menu = menu(host, &entries)?;
            if let Some(icon) = icon {
                host.set_icon(&shown, icon.rgba)?;
                host.set_template(&shown, icon.template)?;
            }
            host.set_tooltip(&shown, tooltip)?;
            host.set_menu(&shown, menu)
        }
    }
}

/// The view's menu: one item per entry, in order.
fn menu<H: Host>(host: &H, entries: &[Entry]) -> Result<H::Menu, String> {
    let menu = host.menu()?;
    for entry in entries {
        match entry {
            Entry::Item { id, text, enabled } => host.item(&menu, id, text, *enabled)?,
            Entry::Separator => host.separator(&menu)?,
        }
    }
    Ok(menu)
}

/// What a state says in the menu, as the sidebar says it.
pub fn state_text(state: AgentState) -> &'static str {
    match state {
        AgentState::WaitingPermission => "waiting for permission",
        AgentState::WaitingPlan => "waiting for plan approval",
        AgentState::WaitingAnswer => "waiting for your answer",
        AgentState::Error => "error",
        AgentState::WaitingYou => "waiting for you",
        AgentState::Working => "working",
        AgentState::WithSubagents => "running subagents",
        AgentState::Idle => "idle",
        AgentState::Ended => "ended",
    }
}

/// `text` without control characters, at most [`MAX_TEXT`] characters ("…" when cut).
fn short(text: &str) -> String {
    let text = printable(text);
    if text.chars().count() <= MAX_TEXT {
        return text;
    }
    let mut cut: String = text.chars().take(MAX_TEXT - 1).collect();
    cut.push('…');
    cut
}

/// The menu: the pending agents in the UI's order (tree order, at most [`MAX_AGENTS`], "N more
/// in Hive" for the rest) or "No agent needs you", the usage lines (at most [`MAX_USAGE`]), then
/// "Show Hive".
pub fn entries(agents: &[Agent], usage: &[String]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = agents
        .iter()
        .take(MAX_AGENTS)
        .map(|(id, title, state, space)| {
            let what = [space.as_deref(), Some(state_text(*state))];
            let what: Vec<&str> = what.into_iter().flatten().collect();
            Entry::Item {
                id: format!("{AGENT}{id}"),
                text: short(&format!("{title} — {}", what.join(" · "))),
                enabled: true,
            }
        })
        .collect();
    if agents.is_empty() {
        entries.push(note("none", "No agent needs you".into()));
    }
    if agents.len() > MAX_AGENTS {
        let more = agents.len() - MAX_AGENTS;
        entries.push(note("more", format!("{more} more in Hive")));
    }
    let usage: Vec<Entry> = usage
        .iter()
        .take(MAX_USAGE)
        .enumerate()
        .map(|(i, line)| note(&format!("usage{i}"), short(line)))
        .collect();
    if !usage.is_empty() {
        entries.push(Entry::Separator);
        entries.extend(usage);
    }
    entries.push(Entry::Separator);
    entries.push(Entry::Item {
        id: SHOW.into(),
        text: "Show Hive".into(),
        enabled: true,
    });
    entries
}

/// The amber of an agent that needs you and the red of one that failed, Hive Light's state
/// colours (`crates/hive/themes/hive-light.json`), which read on a light and a dark menu bar alike
/// (about 3.5:1 on each).
const AMBER: [u8; 3] = [0xa3, 0x6a, 0x00];
const RED: [u8; 3] = [0xcc, 0x32, 0x3e];

/// The colour of a state on the icon, or `None` for a state drawn as a template, in the menu
/// bar's own colour (33.20, identity.md §5.1): amber when an agent needs you (a request, or
/// waiting for you while pending), red on error; neutral while agents only work, are idle or
/// ended, and for a waiting for you once seen (drawn muted in the sidebar, 15.6).
pub fn tint(state: AgentState, pending: bool) -> Option<[u8; 3]> {
    match state {
        AgentState::WaitingPermission | AgentState::WaitingPlan | AgentState::WaitingAnswer => {
            Some(AMBER)
        }
        AgentState::WaitingYou if pending => Some(AMBER),
        AgentState::Error => Some(RED),
        AgentState::WaitingYou
        | AgentState::Working
        | AgentState::WithSubagents
        | AgentState::Idle
        | AgentState::Ended => None,
    }
}

/// The Anel, the logo's menu bar cut (33.20; `docs/review/design/identity.md` §3, drawn in
/// `identity/img/logo/anel/menubar.svg`): five walls of a cell joined into one piece, and the
/// sixth, at the upper right, apart. Corners on the drawing's 96-unit grid; its view box starts
/// at [`ORIGIN`] and spans [`SPAN`] units across the icon's [`SIZE`] pixels. The drawing's
/// corners are rounded by 1.5 units, half a pixel here, which the samples cannot tell.
const BODY: [(f64, f64); 12] = [
    (86.66, 38.12),
    (86.66, 70.32),
    (48.0, 92.64),
    (9.34, 70.32),
    (9.34, 25.68),
    (37.23, 9.58),
    (42.98, 19.54),
    (20.84, 32.32),
    (20.84, 63.68),
    (48.0, 79.36),
    (75.16, 63.68),
    (75.16, 38.12),
];
/// The sixth wall.
const WALL: [(f64, f64); 4] = [(55.15, 7.49), (79.51, 21.55), (73.76, 31.51), (49.4, 17.45)];
const ORIGIN: f64 = -3.5;
const SPAN: f64 = 103.0;

/// Which side of the line from `a` to `b` the point `p` is on: positive on its left.
fn side(a: (f64, f64), b: (f64, f64), p: (f64, f64)) -> f64 {
    (b.0 - a.0) * (p.1 - a.1) - (p.0 - a.0) * (b.1 - a.1)
}

/// Whether the point `p` is inside `polygon`: the polygon winds around it (its winding number,
/// the edges crossing the ray to the right of `p` upwards less those crossing it downwards, is
/// not zero). Nothing is inside an empty polygon.
fn inside(polygon: &[(f64, f64)], p: (f64, f64)) -> bool {
    let Some(&last) = polygon.last() else {
        return false;
    };
    let mut winding = 0_i32;
    let mut a = last;
    for &b in polygon {
        if a.1 <= p.1 {
            if b.1 > p.1 && side(a, b, p) > 0.0 {
                winding += 1;
            }
        } else if b.1 <= p.1 && side(a, b, p) < 0.0 {
            winding -= 1;
        }
        a = b;
    }
    winding != 0
}

/// How much of the pixel at (`x`, `y`) the Anel covers, in 0..=255, from 4×4 samples.
fn coverage(x: u32, y: u32) -> u8 {
    let unit = |pixel: u32, sample: u32| {
        ORIGIN + (f64::from(pixel) + (f64::from(sample) + 0.5) / 4.0) * SPAN / f64::from(SIZE)
    };
    let mut hits = 0_u32;
    for sy in 0..4 {
        for sx in 0..4 {
            let p = (unit(x, sx), unit(y, sy));
            hits += u32::from(inside(&BODY, p) || inside(&WALL, p));
        }
    }
    u8::try_from(hits * 255 / 16).unwrap_or(u8::MAX)
}

/// The icon for the most urgent state (`None`: no agent): always the Anel, as a template when
/// calm (the menu bar's own colour) or in the state's [`tint`] otherwise; only its colour changes
/// (18.5). One bitmap of [`SIZE`] pixels, which the menu bar shows at 18 points: sharp at 2x,
/// scaled down by macOS at 1x (Tauri's tray takes one image).
pub fn icon(urgent: Option<(AgentState, bool)>) -> Icon {
    let tint = urgent.and_then(|(state, pending)| tint(state, pending));
    let colour = tint.unwrap_or([0, 0, 0]);
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            rgba.extend_from_slice(&colour);
            rgba.push(coverage(x, y));
        }
    }
    Icon {
        rgba,
        template: tint.is_none(),
    }
}

/// The tooltip: "Hive", with how many agents need you.
pub fn tooltip(pending: usize) -> String {
    match pending {
        0 => "Hive".into(),
        1 => "Hive — 1 agent needs you".into(),
        n => format!("Hive — {n} agents need you"),
    }
}

/// The whole view for what the UI sent, with `icon` if it changed.
pub fn view(icon: Option<Icon>, agents: &[Agent], usage: &[String]) -> View {
    View {
        icon,
        tooltip: tooltip(agents.len()),
        entries: entries(agents, usage),
    }
}

impl Hive {
    /// Shows the menu bar icon with `apply`, the platform's tray (17.22).
    pub fn with_tray(
        mut self,
        apply: impl Fn(Tray) -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        let urgent = Mutex::default();
        self.tray = Some(Shown {
            apply: Box::new(apply),
            urgent,
        });
        self
    }

    /// Shows the tray for what the UI sent (`shown`: the setting is on), or removes it. The icon
    /// is drawn only when `urgent` differs from the one shown. An agent id longer than
    /// [`MAX_ID`] bytes refuses the whole message.
    pub fn set_tray(
        &self,
        shown: bool,
        urgent: Option<(AgentState, bool)>,
        agents: &[Agent],
        usage: &[String],
    ) -> Result<(), String> {
        let tray = self.tray.as_ref().ok_or("this app has no menu bar icon")?;
        if agents.iter().any(|(id, ..)| id.len() > MAX_ID) {
            return Err(format!("an agent id is longer than {MAX_ID} bytes"));
        }
        // Held while applying, so two views never race on what the icon shows.
        let mut drawn = tray.urgent.lock().unwrap_or_else(PoisonError::into_inner);
        let result = (tray.apply)(match shown {
            true => Tray::Show(view(
                (*drawn != Some(urgent)).then(|| icon(urgent)),
                agents,
                usage,
            )),
            false => Tray::Remove,
        });
        // A removed or failed tray shows no icon of ours: the next view draws it.
        *drawn = (shown && result.is_ok()).then_some(urgent);
        result
    }
}

/// A menu item chosen (`id`): Hive comes to the front and, for a pending agent, the UI goes to
/// it (`tray_clicked {agent}`, as a notification's click; sent even with the window gone, as a
/// reload brings it back). An unknown id does nothing. Answers whether a window came up.
pub fn chosen<R: Runtime>(app: &AppHandle<R>, hive: &Hive, id: &str) -> bool {
    if id == SHOW {
        return bring_up(app);
    }
    let Some(agent) = id.strip_prefix(AGENT) else {
        return false;
    };
    lock(&hive.link).to_ui(json!({"type": "tray_clicked", "agent": agent}));
    bring_up(app)
}

#[cfg(test)]
mod tests;

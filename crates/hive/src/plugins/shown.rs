//! What each app shows of the plugins' views and status items (31.2h, `docs/spike/plugins.md`
//! §4.3, §5.4), and their renders: a view newly shown is rendered, and so is one shown after an
//! action, when its plugin asks (`refresh-view`) or when the plugins change. Renders of a place
//! (a view where the user is) are coalesced, one running and at most one more waiting, and the
//! renders of one view start at most [`RENDERS`] a second, so a plugin can never flood the
//! apps. A plugin with anything shown is held (its process kept while idle, `Hosts::hold`).

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use hive_protocol::plugin::view::ShownView;
use tokio::time::Instant;

/// The most renders of one view a second.
pub const RENDERS: u32 = 10;
/// The most renders of one place in one run: asked again past them, a new run renders it.
pub const PASSES: usize = 16;
/// The most places one app may show at once: a panel view, a tab, the status items (8 per
/// plugin), with room to spare.
pub const SHOWN_LIMIT: usize = 64;

/// The time between two renders of one view.
fn gap() -> Duration {
    Duration::from_secs(1) / RENDERS
}

/// What the apps show, by session, each session's handle `T` kept with it.
pub struct Shown<T> {
    sessions: HashMap<u64, (T, Vec<ShownView>)>,
    /// The places rendering, with whether another render was asked meanwhile.
    rendering: HashMap<ShownView, bool>,
    /// When the next render of each view (plugin, view) may start.
    next: HashMap<(String, String), Instant>,
    /// The plugins held, as last told.
    held: BTreeSet<String>,
}

impl<T> Default for Shown<T> {
    fn default() -> Self {
        Self {
            sessions: HashMap::new(),
            rendering: HashMap::new(),
            next: HashMap::new(),
            held: BTreeSet::new(),
        }
    }
}

/// What follows a render of a place ([`Shown::done`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// Nothing: no other was asked, or the place is no longer shown.
    Ends,
    /// Another render, in the same run.
    Again,
    /// Another render, in a new run: this one rendered [`PASSES`] times.
    Anew,
}

/// What a change of what is shown means: the places to render, and the plugins to hold or let
/// go.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub render: Vec<ShownView>,
    pub hold: Vec<String>,
    pub release: Vec<String>,
}

impl<T: Clone> Shown<T> {
    /// Session `id` (its handle `handle`) shows `now` (at most [`SHOWN_LIMIT`], each once): the
    /// places it did not show before are rendered. Only the plugins in `known` (the catalog's)
    /// are held, so one shown before it was installed is held at the next change.
    pub fn show(
        &mut self,
        id: u64,
        handle: T,
        mut now: Vec<ShownView>,
        known: &BTreeSet<String>,
    ) -> Change {
        let mut seen = BTreeSet::new();
        now.retain(|place| seen.insert(place.clone()));
        now.truncate(SHOWN_LIMIT);
        let before = self.sessions.remove(&id).map(|(_, shown)| shown);
        let before = before.unwrap_or_default();
        let new: Vec<ShownView> = (now.iter())
            .filter(|place| !before.contains(place))
            .cloned()
            .collect();
        self.sessions.insert(id, (handle, now));
        let mut change = self.held(known);
        change.render = new.into_iter().filter(|p| self.want(p)).collect();
        change
    }

    /// Session `id` is gone: what it showed is forgotten.
    pub fn forget(&mut self, id: u64) -> Change {
        self.sessions.remove(&id);
        let known = self.held.clone();
        self.held(&known)
    }

    /// The plugins held now (those shown that are in `known`) against those held before.
    fn held(&mut self, known: &BTreeSet<String>) -> Change {
        let now: BTreeSet<String> = (self.sessions.values())
            .flat_map(|(_, shown)| shown.iter().map(|place| place.plugin.clone()))
            .filter(|plugin| known.contains(plugin))
            .collect();
        let hold = now.difference(&self.held).cloned().collect();
        let release = self.held.difference(&now).cloned().collect();
        self.held = now;
        Change {
            hold,
            release,
            ..Change::default()
        }
    }

    /// The handles of the sessions showing `place`.
    pub fn showing(&self, place: &ShownView) -> Vec<T> {
        let showing = self
            .sessions
            .values()
            .filter(|(_, shown)| shown.contains(place));
        showing.map(|(handle, _)| handle.clone()).collect()
    }

    /// Where the view `view` of `plugin` is shown (any of them when `view` is `None`), each
    /// place once, those to render now: a place already rendering renders once more after.
    pub fn refresh(&mut self, plugin: &str, view: Option<&str>) -> Vec<ShownView> {
        let places: BTreeSet<ShownView> = (self.sessions.values())
            .flat_map(|(_, shown)| shown.iter())
            .filter(|place| place.plugin == plugin && view.is_none_or(|view| place.view == view))
            .cloned()
            .collect();
        places.into_iter().filter(|p| self.want(p)).collect()
    }

    /// A render of `place` is wanted: whether one is to start (none is running).
    fn want(&mut self, place: &ShownView) -> bool {
        match self.rendering.get_mut(place) {
            Some(again) => {
                *again = true;
                false
            }
            None => {
                self.rendering.insert(place.clone(), false);
                true
            }
        }
    }

    /// The render of `place` running is to be made once more (what it rendered is stale).
    pub fn again(&mut self, place: &ShownView) {
        self.rendering.insert(place.clone(), true);
    }

    /// When the next render of `place` may start, from `now`: [`RENDERS`] a second per view.
    /// What it keeps is bounded: a view's turn already past is no turn, and a view no app
    /// shows any more has none.
    pub fn start(&mut self, place: &ShownView, now: Instant) -> Instant {
        let shown: BTreeSet<(&str, &str)> = (self.sessions.values())
            .flat_map(|(_, shown)| shown.iter())
            .map(|p| (p.plugin.as_str(), p.view.as_str()))
            .collect();
        self.next.retain(|(plugin, view), next| {
            *next > now && shown.contains(&(plugin.as_str(), view.as_str()))
        });
        let key = (place.plugin.clone(), place.view.clone());
        let at = self.next.get(&key).map_or(now, |next| (*next).max(now));
        self.next.insert(key, at + gap());
        at
    }

    /// The render `pass` (from 1) of `place` ended: what comes next. Another runs when one was
    /// asked meanwhile (or this one is stale) and the place is still shown: in this run while
    /// fewer than [`PASSES`] ran in a row, else in a new one; the place stays rendering, so what
    /// is asked meanwhile waits for it.
    pub fn done(&mut self, place: &ShownView, pass: usize) -> After {
        let again = self.rendering.remove(place).unwrap_or_default();
        if !again || self.showing(place).is_empty() {
            return After::Ends;
        }
        self.rendering.insert(place.clone(), false);
        match pass < PASSES {
            true => After::Again,
            false => After::Anew,
        }
    }

    /// How many views have a turn kept ([`Shown::start`]).
    #[cfg(test)]
    fn turns(&self) -> usize {
        self.next.len()
    }
}

#[cfg(test)]
mod tests;

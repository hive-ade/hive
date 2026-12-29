//! The themes folder in the service (30.5c, `docs/spike/themes.md` §3, §6, §7): made at start,
//! watched (a burst of events is one reload), "New theme…"'s starter file (Q8, the only file
//! Hive writes there), the file "Edit theme" opens, and the `themes` and `theme` the apps were
//! last sent, so a reload or a saved setting sends only what changed.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

use hive_protocol::theme::SYSTEM;
use hive_protocol::{AppearanceSettings, Control};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use serde_json::Value as Json;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::{Catalog, builtin, clip, is_id};
use crate::files::{self, Debounce};

/// The folder is read again once its events have stopped for this long (§6)…
pub const QUIET: Duration = Duration::from_millis(150);
/// …but never later than this after the first one.
pub const MAX_DELAY: Duration = Duration::from_secs(1);

/// Events waiting to be seen; more are dropped, as a reload is already pending.
const EVENT_QUEUE: usize = 16;

/// The catalog in use and the last `themes` and `theme` the apps were sent.
#[derive(Debug)]
pub struct Sent {
    catalog: Catalog,
    list: Control,
    theme: Control,
}

/// The built-ins, with the default settings.
impl Default for Sent {
    fn default() -> Self {
        let catalog = Catalog::default();
        Self {
            list: catalog.list(),
            theme: catalog.message(&AppearanceSettings::default()),
            catalog,
        }
    }
}

impl Sent {
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// What a new app is sent: the list, then the theme.
    pub fn messages(&self) -> [&Control; 2] {
        [&self.list, &self.theme]
    }

    /// Takes `catalog` (when read again) and the settings' `appearance`; the messages that
    /// differ from the ones last sent, to send now. The list (every theme resolved) depends on
    /// the folder only: it is made again only with a catalog read again, never for a setting.
    pub fn update(
        &mut self,
        catalog: Option<Catalog>,
        appearance: &AppearanceSettings,
    ) -> Vec<Control> {
        let list = catalog.map(|catalog| {
            self.catalog = catalog;
            self.catalog.list()
        });
        let theme = Some(self.catalog.message(appearance));
        let mut changed = Vec::new();
        for (sent, now) in [(&mut self.list, list), (&mut self.theme, theme)] {
            if let Some(now) = now.filter(|now| *sent != *now) {
                *sent = now.clone();
                changed.push(now);
            }
        }
        changed
    }
}

/// Why `new` cannot be saved over `old`: a theme key it changes names no theme (§7). One left
/// as it was is never refused, so a theme file deleted while in use never blocks a save (it
/// shows its fallback with the problem).
pub fn missing(
    catalog: &Catalog,
    old: &AppearanceSettings,
    new: &AppearanceSettings,
) -> Option<String> {
    let keys = [
        (&old.theme, &new.theme, true),
        (&old.dark_theme, &new.dark_theme, false),
        (&old.light_theme, &new.light_theme, false),
    ];
    // One that is not an id at all is `settings::check`'s to refuse, with its own words.
    let unknown =
        |new: &String, system: bool| is_id(new) && !catalog.has(new) && !(system && new == SYSTEM);
    let (_, new, _) = keys
        .into_iter()
        .find(|(old, new, system)| old != new && unknown(new, *system))?;
    Some(missing_text(catalog, new))
}

/// "No theme dusk in ~/.hive/themes", or for a plugin's (`<plugin>.<name>` of a plugin read)
/// that no plugin in use has.
fn missing_text(catalog: &Catalog, id: &str) -> String {
    if catalog.plugins_name(id) {
        format!("No theme {}: no plugin in use has it", clip(id))
    } else {
        format!("No theme {} in ~/.hive/themes", clip(id))
    }
}

/// The folder at start (§3), private (0700); one there already keeps its mode.
pub fn make(dir: &Path) -> io::Result<()> {
    crate::mode::folder(std::fs::DirBuilder::new().recursive(true), 0o700).create(dir)
}

/// The file of the user theme `id`, to open in an editor: a regular file of `dir` (a link is
/// never handed to the editor), never a built-in or a plugin's (`catalog` says whose it is).
pub fn file(dir: &Path, catalog: &Catalog, id: &str) -> Result<PathBuf, String> {
    if builtin(id).is_some() {
        return Err(format!(
            "{id} is a built-in theme: make a new theme that extends it"
        ));
    }
    let path = dir.join(format!("{id}.json"));
    // An id first: nothing out of the folder is even looked at.
    let meta = is_id(id).then(|| std::fs::symlink_metadata(&path).ok());
    match (meta.flatten(), catalog.plugin(id)) {
        (Some(meta), _) if meta.file_type().is_file() => Ok(path),
        (_, Some(plugin)) => Err(format!(
            "{id} is the plugin {}'s theme: make a new theme that extends it",
            plugin.id
        )),
        _ => Err(format!("No theme {} in ~/.hive/themes", clip(id))),
    }
}

/// "New theme…" (Q8): writes `<dir>/<id>.json`, named `name`, extending `extends` and with no
/// colour of its own yet, 0600, never over an existing file, nor seen half written; its path.
pub fn create(
    dir: &Path,
    catalog: &Catalog,
    id: &str,
    name: &str,
    extends: &str,
) -> Result<PathBuf, String> {
    if !is_id(id) {
        return Err(format!(
            "A theme's id is lower case letters, digits, '.', '_' and '-', at most {} characters",
            super::NAME_LIMIT
        ));
    }
    if builtin(id).is_some() || id == SYSTEM {
        return Err(format!("{id} is a built-in name: choose another"));
    }
    let Some(named) = super::name(&Json::from(name)) else {
        return Err(format!(
            "A theme's name is 1 to {} characters, without control characters",
            super::NAME_LIMIT
        ));
    };
    if !catalog.has(extends) {
        return Err(missing_text(catalog, extends));
    }
    let exists = || format!("{id}.json already exists");
    if catalog.has(id) {
        return Err(exists());
    }
    let text = format!(
        "{{\n  \"name\": {},\n  \"extends\": {},\n  \"colors\": {{}}\n}}\n",
        Json::from(named),
        Json::from(extends)
    );
    let path = dir.join(format!("{id}.json"));
    // Written whole under a hidden name (the catalog skips it), then linked in: a link never
    // replaces a file there.
    let tmp = dir.join(format!(".{id}.json.tmp"));
    let failed = |err: io::Error| format!("Cannot write {id}.json: {err}");
    make(dir).map_err(failed)?;
    let _ = std::fs::remove_file(&tmp);
    let written = crate::mode::private(std::fs::File::options().write(true).create_new(true))
        .open(&tmp)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .and_then(|()| std::fs::hard_link(&tmp, &path));
    let _ = std::fs::remove_file(&tmp);
    match written {
        Ok(()) => Ok(path),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Err(exists()),
        Err(err) => Err(failed(err)),
    }
}

/// The folder's watch (§6): not recursive, editors saving by rename included.
pub struct Watch {
    _watcher: RecommendedWatcher,
    events: mpsc::Receiver<()>,
}

impl Watch {
    /// Watches `dir`, which must exist.
    // shortcut: a folder deleted and made again while the service runs is not watched again
    // until the next start; watch its parent if that ever matters.
    pub fn new(dir: &Path) -> io::Result<Self> {
        Self::watching(dir, RecursiveMode::NonRecursive)
    }

    /// Watches `dir` and every folder in it (a dev plugin's folder, 31.2i).
    pub fn recursive(dir: &Path) -> io::Result<Self> {
        Self::watching(dir, RecursiveMode::Recursive)
    }

    fn watching(dir: &Path, mode: RecursiveMode) -> io::Result<Self> {
        let (tx, events) = mpsc::channel(EVENT_QUEUE);
        let handler = move |event: notify::Result<Event>| {
            // Reading the files is an access (inotify only): never a reason to read them again.
            let access = matches!(&event, Ok(event) if matches!(event.kind, EventKind::Access(_)));
            // Full: a reload is already pending.
            let _ = (!access).then(|| tx.try_send(()));
        };
        let mut watcher =
            RecommendedWatcher::new(handler, files::watch_config()).map_err(io::Error::other)?;
        // FSEvents names the real path: a watch on another spelling of it would see nothing.
        let dir = crate::paths::canonical(dir)?;
        watcher.watch(&dir, mode).map_err(io::Error::other)?;
        Ok(Self {
            _watcher: watcher,
            events,
        })
    }

    /// Waits until the folder changed and the burst of events is over. Once the watcher is
    /// gone, it waits forever.
    pub async fn changed(&mut self) {
        let mut burst: Option<Debounce> = None;
        loop {
            let deadline = burst.map(|burst| burst.deadline());
            let settled = tokio::time::sleep_until(deadline.unwrap_or_else(Instant::now));
            tokio::select! {
                event = self.events.recv() => {
                    if event.is_none() {
                        return std::future::pending().await;
                    }
                    let now = Instant::now();
                    burst.get_or_insert(Debounce::new(now, QUIET, MAX_DELAY)).event(now);
                }
                () = settled, if deadline.is_some() => return,
            }
        }
    }
}

#[cfg(test)]
mod tests;

//! The one change of today's settings (38.21e, `docs/spike/plugins-languages.md` §9): a project's
//! one "allowed" for every language (`projects.<id>.code` `true`, before 38.21d) becomes an answer
//! for each language whose server is there, so what works goes on working without a question and a
//! language added later asks. A project refused, a language turned off and an answer already given
//! stay as they are; `code` itself too, for an older Hive opened afterwards.
//!
//! Here is what the answers are; [`crate::settings::Store::change_code`] writes them, and
//! `plugins.json` records that it was done ([`crate::plugins::store::changed`]).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use hive_protocol::{ProjectSettings, Settings};
use serde_json::Value;

use super::discover;
use super::languages::Languages;

/// The language that comes with Hive, so is there in every project.
const WITH_HIVE: &str = "typescript";

/// The answers to write: for each project, by language, as `code_languages` has them.
pub type Answers = BTreeMap<String, BTreeMap<String, Value>>;

/// Whether an answer from before stands in a project of `settings`.
pub fn is_due(settings: &Settings) -> bool {
    let before = |project: &ProjectSettings| {
        project.code == Some(true)
            || (project.code_languages.values()).any(|kept| *kept == ProjectSettings::BEFORE)
    };
    settings.projects.values().any(before)
}

/// Whether what was said before is all there is of `language` in `project`: no answer, of today's
/// or of a newer Hive's.
pub fn stands(project: &ProjectSettings, language: &str) -> bool {
    let kept = project.code_languages.get(language);
    project.before(language) && kept.is_none_or(|kept| *kept == ProjectSettings::BEFORE)
}

/// The answers for the projects of `settings` (as code intelligence uses them, the plugins'
/// `servers` in them). A server is there when it is found on the login `PATH` `path`, or in one of
/// the project's `folders`; a program is run to be checked only if it `may`. Blocks.
pub fn answers(
    settings: &Settings,
    languages: &Languages,
    path: &OsStr,
    folders: &dyn Fn(&str) -> Vec<PathBuf>,
    may: &dyn Fn(&Path) -> bool,
) -> Answers {
    let code = &settings.code;
    // Those that could run: the settings' own, the plugins' `servers` and Hive's.
    let own = code.servers.iter().map(|server| &*server.language);
    let hives = languages.iter().filter(|l| l.shipped);
    let ids: BTreeSet<&str> = own
        .chain(hives.map(|l| &*l.language.id))
        .filter(|id| !code.off.iter().any(|off| off == id))
        .collect();
    let on_path = |id: &str| languages.look(code, (id, None), path, may).is_some();
    let everywhere: BTreeSet<&str> = (ids.iter().copied())
        .filter(|id| *id == WITH_HIVE || on_path(id))
        .collect();
    // Nothing of a project runs.
    let in_folder = |id: &str, folder: &Path| {
        let found = languages.look(code, (id, Some(folder)), OsStr::new(""), &|_| false);
        found.is_some()
    };
    let of = |(project, kept): (&String, &ProjectSettings)| {
        let before: Vec<&str> = (ids.iter().copied())
            .filter(|id| stands(kept, id))
            .collect();
        if before.is_empty() {
            return None;
        }
        let folders = folders(project);
        let all_there = folders.iter().all(|folder| folder.is_dir());
        let answer = |id: &str| {
            let here = || folders.iter().any(|folder| in_folder(id, folder));
            if everywhere.contains(id) || here() {
                return Some(true.into());
            }
            // In a folder not mounted now it may be: what was said of it stays.
            let in_projects = discover::own(code, id).is_none() && languages.in_projects(id);
            (in_projects && !all_there).then(|| ProjectSettings::BEFORE.into())
        };
        let answers = (before.into_iter())
            .filter_map(|id| Some((id.to_owned(), answer(id)?)))
            .collect();
        Some((project.clone(), answers))
    };
    settings.projects.iter().filter_map(of).collect()
}

/// `settings` once changed: `code` `true` says nothing more of any language.
pub fn changed(mut settings: Settings) -> Settings {
    for project in settings.projects.values_mut() {
        project.code.take_if(|allowed| *allowed);
    }
    settings
}

#[cfg(test)]
#[cfg(unix)]
mod tests;

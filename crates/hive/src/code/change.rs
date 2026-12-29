//! The one change of today's settings (38.21e, `docs/spike/plugins-languages.md` §9): a project's
//! one "allowed" for every language (`projects.<id>.code` `true`, before 38.21d) becomes an answer
//! for each language whose server is there, so what works goes on working without a question and a
//! language added later asks. A project refused, a language turned off and an answer already given
//! stay as they are; `code` itself too, for an older Hive opened afterwards. Hive's own copy of a
//! server is not one that was there: it starts in the sandbox, or asks.
//!
//! Here is what the answers are; [`crate::settings::Store::change_code`] writes them, and
//! `plugins.json` records that it was done ([`crate::plugins::store::changed`]).

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use hive_protocol::{ProjectSettings, Settings};
use serde_json::Value;

use super::discover::{self, Check};
use super::languages::Languages;

/// Every project allowed before keeps that answer for it, its server there or not (§9 names it
/// alone): the project's own is in its `node_modules`, which come and go.
const ALWAYS: &str = "typescript";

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

/// Whether a language's server is there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum There {
    Yes,
    /// It could not be told now: it may be on the `PATH` of a shell that did not answer, did not
    /// say its version in time, or is in a folder that is not mounted.
    Maybe,
    No,
}

/// The answers for the projects of `settings` (as code intelligence uses them, the plugins'
/// `servers` in them). A server is there when it is found on `path`, the login `PATH` or, when the
/// user's shell has not `said` it, the service's, or in one of the project's `folders`; `check`
/// runs the program that is to be checked. Blocks.
///
/// `true` where it is there. [`ProjectSettings::BEFORE`], which allows the user's own server alone
/// and is no yes for Hive's copy, where that copy only reads (it stays in its sandbox once the
/// user's own is gone), and where it cannot be told whether one is there: nothing asks that did not,
/// and there is nothing to try again. That says nothing for a plugin's `servers` entry, which gets
/// `true` in both cases: it was in use under the old answer.
pub fn answers(
    settings: &Settings,
    languages: &Languages,
    (path, said): (&OsStr, bool),
    folders: &dyn Fn(&str) -> Vec<PathBuf>,
    check: &dyn Fn(&Path) -> Check,
) -> Answers {
    let code = &settings.code;
    // Those that could run: the settings' own, the plugins' `servers` and Hive's.
    let own = code.servers.iter().map(|server| &*server.language);
    let hives = languages.iter().filter(|l| l.shipped);
    let ids: BTreeSet<&str> = own
        .chain(hives.map(|l| &*l.language.id))
        .filter(|id| !code.off.iter().any(|off| off == id))
        .collect();
    let on_path = |id: &str| {
        let unsaid = Cell::new(false);
        let right = |program: &Path| {
            let said = check(program);
            unsaid.set(unsaid.get() || said == Check::Unsaid);
            matches!(said, Check::Right(_))
        };
        if (languages.look_for(code, (id, None), path, &right)).is_some() {
            return There::Yes;
        }
        let own = discover::own(code, id).map(|own| Path::new(&own.program));
        let maybe = match own.filter(|program| program.is_absolute()) {
            Some(program) => program.parent().is_some_and(|folder| !folder.is_dir()),
            None => unsaid.get() || !said,
        };
        if maybe { There::Maybe } else { There::No }
    };
    let everywhere: BTreeMap<&str, There> = ids.iter().map(|id| (*id, on_path(id))).collect();
    // Nothing of a project runs.
    let in_folder = |id: &str, folder: &Path| {
        let found = languages.look_for(code, (id, Some(folder)), OsStr::new(""), &|_| true);
        found.is_some()
    };
    let of = |(project, kept): (&String, &ProjectSettings)| {
        let before: Vec<(&str, There)> = (everywhere.iter())
            .map(|(id, there)| (*id, *there))
            .filter(|(id, _)| stands(kept, id))
            .collect();
        if before.is_empty() {
            return None;
        }
        let folders = folders(project);
        let all_there = folders.iter().all(|folder| folder.is_dir());
        let answer = |(id, there): (&str, There)| -> Option<Value> {
            let own = discover::own(code, id);
            let here = || folders.iter().any(|folder| in_folder(id, folder));
            let found = there == There::Yes || here();
            // In a folder not mounted now it may be.
            let away = own.is_none() && languages.in_projects(id) && !all_there;
            if !found && !away && there == There::No {
                return (id == ALWAYS).then(|| ProjectSettings::BEFORE.into());
            }
            let reads = languages.get(code, id).is_some_and(|l| l.reads());
            let theirs = own.is_some_and(|own| own.plugin);
            match theirs || (found && !reads) {
                true => Some(true.into()),
                false => Some(ProjectSettings::BEFORE.into()),
            }
        };
        let answers = (before.into_iter())
            .filter_map(|(id, there)| Some((id.to_owned(), answer((id, there))?)))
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

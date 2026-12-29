//! What a previewed page says of the element the user pointed at (38.14), checked against the
//! worktree before it is quoted for an agent ([`crate::quote`]): its page is one of the
//! worktree's own dev servers', and the file it is said to come from is one of the worktree's.
//! Whatever does not check is left out, without a word: a hint can only be missing.

use std::io;
use std::path::Path;

use hive_protocol::Quote;

use crate::paths::canonical;
use crate::projects::Projects;
use crate::scripts::{BLOCK, Ports};
use crate::{file, files};

/// `quote`, an element's page and file kept only when they check. Blocks on git.
pub fn checked(projects: &Projects, ports: &Ports, mut quote: Quote) -> Quote {
    let Quote::Element {
        worktree, picked, ..
    } = &mut quote
    else {
        return quote;
    };
    let tree = projects.tree(worktree);
    // Only a followed worktree has ports.
    let first = tree.as_ref().ok().and_then(|_| ports.port(worktree).ok());
    if !first.is_some_and(|first| served_from(&picked.page, first)) {
        picked.page.clear();
    }
    if let Some(hint) = &mut picked.hint {
        let said = hint.file.take();
        hint.file = said.zip(tree.ok()).and_then(|(said, (dir, plain))| {
            // A file that cannot be looked for is not named.
            named(&dir, plain.as_deref(), &said).ok().flatten()
        });
    }
    quote
}

/// Whether `page` is at a port of the block from `first`.
fn served_from(page: &str, first: u16) -> bool {
    let address = page.strip_prefix("http://localhost:");
    let port = address.and_then(|address| address.split_once('/'));
    port.is_some_and(|(port, _)| (first..first + BLOCK).any(|own| own.to_string() == port))
}

/// The worktree's path of the file a page calls `said`: a path of the disk inside the worktree,
/// or one of its dev server, whose root may be any folder of the worktree, so it is the end of
/// the file's path and must be of one file alone. A regular file git lists (so not an ignored
/// one, as `.env` is), inside through every link and not git's own.
fn named(dir: &Path, plain: Option<&Path>, said: &str) -> io::Result<Option<String>> {
    let inside = |root: &Path| {
        let rel = Path::new(said).strip_prefix(root).ok()?;
        rel.to_str().map(str::to_owned)
    };
    let found = match inside(dir).or_else(|| inside(&canonical(dir).ok()?)) {
        Some(path) => {
            let listed = files::ending(dir, plain, &path)?;
            listed.into_iter().find(|listed| *listed == path)
        }
        None => {
            let end = said.trim_start_matches("./").trim_start_matches('/');
            file::relative(end)?;
            let mut listed = files::ending(dir, plain, end)?.into_iter();
            listed.next().filter(|_| listed.next().is_none())
        }
    };
    let Some(path) = found else { return Ok(None) };
    Ok(file::open_outside_git(dir, &path)?.map(|_| path))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use hive_protocol::element::{Hint, Picked};

    use super::*;
    use crate::git;

    #[test]
    fn a_page_is_the_worktrees_own_only_at_its_ports() {
        for (page, own) in [
            ("http://localhost:20010/", true),
            ("http://localhost:20019/settings", true),
            ("http://localhost:20020/", false),
            ("http://localhost:20009/", false),
            ("http://localhost:20010", false),
            ("http://localhost:020010/", false),
            ("http://localhost:20010@evil.com/", false),
            ("https://localhost:20010/", false),
            ("http://localhost:/", false),
            ("", false),
        ] {
            assert_eq!(served_from(page, 20_010), own, "{page}");
        }
    }

    /// A repository with two packages, and what a page must not have named.
    fn repository() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let at = |path: &str| dir.path().join(path);
        git::output(dir.path(), &["init", "-q"], &[0]).unwrap();
        for path in ["web/src", "docs/src", "node_modules/x"] {
            fs::create_dir_all(at(path)).unwrap();
        }
        for path in [
            "web/src/Card.jsx",
            "web/src/App.jsx",
            "docs/src/App.jsx",
            "node_modules/x/index.js",
            ".env",
        ] {
            fs::write(at(path), "x").unwrap();
        }
        fs::write(at(".gitignore"), "node_modules\n.env\n").unwrap();
        dir
    }

    #[test]
    fn a_hinted_file_is_the_one_file_of_the_worktree_it_can_be() {
        let repository = repository();
        let dir = repository.path();
        let absolute = |path: &str| dir.join(path).to_str().unwrap().to_owned();
        let real = canonical(dir).unwrap();
        let real = real.join("web/src/Card.jsx").to_str().unwrap().to_owned();
        let find = |said: &str| named(dir, None, said).ok().flatten();
        let card = Some("web/src/Card.jsx".to_owned());
        for said in [
            "/src/Card.jsx",
            "src/Card.jsx",
            "./src/Card.jsx",
            "Card.jsx",
            "web/src/Card.jsx",
            &absolute("web/src/Card.jsx"),
            &real,
        ] {
            assert_eq!(find(said), card, "{said}");
        }
        // Of two files, neither; by its whole path, the one.
        assert_eq!(find("/src/App.jsx"), None);
        let app = absolute("docs/src/App.jsx");
        assert_eq!(find(&app).as_deref(), Some("docs/src/App.jsx"));
        for said in [
            "",
            "/",
            "ard.jsx",
            "/src/gone.jsx",
            "/src/../src/Card.jsx",
            "../Card.jsx",
            "/etc/passwd",
            ".git/config",
            "/.git/HEAD",
            ".env",
            "node_modules/x/index.js",
            "src",
            &absolute(".env"),
            &absolute(".git/config"),
            &"x/".repeat(4096),
        ] {
            assert_eq!(find(said), None, "{said}");
        }
        assert!(named(&dir.join("gone"), None, "a").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_out_of_the_worktree_is_not_named() {
        let repository = repository();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let link = repository.path().join("web/src/Out.jsx");
        std::os::unix::fs::symlink(outside.path(), link).unwrap();
        assert!(named(repository.path(), None, "/src/Out.jsx").is_err());
    }

    #[test]
    fn only_what_checks_of_an_element_is_kept() {
        let repository = repository();
        let data = tempfile::tempdir().unwrap();
        let at = |file: &str| data.path().join(file);
        let ports = Ports::new(at("ports.json"));
        let projects = Projects::load(at("spaces.json"), &at("projects.json"));
        let worktree = repository.path().to_str().unwrap();
        let worktree = projects.add(worktree).unwrap().id;
        let port = ports.port(&worktree).unwrap();
        let element = |worktree: &str, page: String, file: &str| Quote::Element {
            worktree: worktree.to_owned(),
            picked: Picked {
                page,
                selector: "a".into(),
                matches: 1,
                text: String::new(),
                hint: Some(Hint {
                    component: Some("Card".into()),
                    file: Some(file.into()),
                    line: Some(3),
                    used: false,
                }),
            },
            note: "n".into(),
        };
        let page = format!("http://localhost:{port}/a");
        let asked = element(&worktree, page.clone(), "/src/Card.jsx");
        let kept = element(&worktree, page.clone(), "web/src/Card.jsx");
        assert_eq!(checked(&projects, &ports, asked), kept);
        // A page that hints at nothing is given no hint.
        let mut plain = kept;
        if let Quote::Element { picked, .. } = &mut plain {
            picked.hint = None;
        }
        assert_eq!(checked(&projects, &ports, plain.clone()), plain);

        // The rest of it stays: only the page and the file are left out.
        let without = |mut quote: Quote| {
            if let Quote::Element { picked, .. } = &mut quote {
                picked.page.clear();
                picked.hint.as_mut().unwrap().file = None;
            }
            quote
        };
        let other = "http://localhost:80/".to_owned();
        let foreign = element(&worktree, other, "/etc/passwd");
        assert_eq!(
            checked(&projects, &ports, foreign.clone()),
            without(foreign)
        );
        // A folder Hive does not follow has neither, and is given no ports.
        let stranger = element("/nowhere", page, "/src/Card.jsx");
        assert_eq!(
            checked(&projects, &ports, stranger.clone()),
            without(stranger)
        );
        assert!(
            !fs::read_to_string(at("ports.json"))
                .unwrap()
                .contains("nowhere")
        );

        let log = Quote::JobLog {
            job: "j".into(),
            workflow: "w".into(),
            run: 1,
            branch: "b".into(),
            event: "push".into(),
            url: String::new(),
            log: "l".into(),
        };
        assert_eq!(checked(&projects, &ports, log.clone()), log);
    }
}

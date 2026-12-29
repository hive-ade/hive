//! A project on a TypeScript older than Hive's (38.21c, `docs/spike/plugins-languages.md` §3.3):
//! TypeScript 7 reads it, but reports errors of its own for options the project may use
//! (`baseUrl`, `moduleResolution: node`, `target: es5`). So where Hive's copy serves a file whose
//! project has `typescript` below 7 installed, everything works but the errors, which are hidden,
//! and the app is told why.

use std::path::{Component, Path};

use serde_json::Value;

use crate::file::{self, Side};

/// The language, and the first major version its errors are shown for.
const LANGUAGE: &str = "typescript";
const SINCE: u32 = 7;

/// Why the errors of the file `path` (relative) of the worktree `root`, of `language`, are hidden
/// when Hive's copy serves it: `None` when they are not. The nearest `typescript` installed above
/// the file, inside the worktree, says its version; a package manager may have linked it from
/// anywhere (a `node_modules` linked to another checkout's too), so only the two numbers of its
/// version are ever shown. Blocks on the disk, maybe a slow one: never on the frame loop.
pub fn hidden(language: &str, root: &Path, path: &str) -> Option<String> {
    let path = Path::new(path);
    let inside = (path.components()).all(|part| matches!(part, Component::Normal(_)));
    if language != LANGUAGE || !inside {
        return None;
    }
    let mut folders = path.ancestors().skip(1);
    let (major, minor) = folders.find_map(|folder| installed(&root.join(folder)))?;
    (major < SINCE).then(|| {
        format!(
            "Read with TypeScript {SINCE}; this project uses {major}.{minor}, so its errors are hidden."
        )
    })
}

/// The version of the `typescript` installed in `folder`.
fn installed(folder: &Path) -> Option<(u32, u32)> {
    let package = folder.join("node_modules/typescript/package.json");
    let package = crate::paths::canonical(&package).ok()?;
    let Side::Bytes(bytes) = file::read_external(&package).ok()? else {
        return None;
    };
    let package: Value = serde_json::from_slice(&bytes).ok()?;
    let mut numbers = package["version"].as_str()?.split('.').map(str::parse);
    Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(folder: &Path, package: &str) {
        let at = folder.join("node_modules/typescript");
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("package.json"), package).unwrap();
    }

    fn uses(version: &str) -> Option<String> {
        Some(format!(
            "Read with TypeScript 7; this project uses {version}, so its errors are hidden."
        ))
    }

    #[test]
    fn the_nearest_typescript_below_7_hides_the_errors() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("w");
        std::fs::create_dir_all(root.join("web/src")).unwrap();
        let of = |path: &str| hidden("typescript", &root, path);
        // One outside the worktree says nothing.
        install(dir.path(), r#"{"version": "4.0.0"}"#);
        assert_eq!(of("web/src/a.ts"), None);
        install(&root, r#"{"version": "5.9.3"}"#);
        assert_eq!(of("web/src/a.ts"), uses("5.9"));
        assert_eq!(of("a.ts"), uses("5.9"));
        for version in ["7.0.0", "7.1.2", "10.0.0"] {
            install(&root.join("web"), &format!(r#"{{"version": "{version}"}}"#));
            assert_eq!(of("web/src/a.ts"), None, "{version}");
        }
        install(&root.join("web"), r#"{"version": "6.0.1-beta"}"#);
        assert_eq!(of("web/src/a.ts"), uses("6.0"));
        assert_eq!(hidden("rust", &root, "a.rs"), None);
        assert_eq!(of("../w/a.ts"), None);
    }

    #[test]
    fn a_package_that_says_no_version_is_none() {
        let dir = tempfile::tempdir().unwrap();
        for package in ["", "{}", "[1]", r#"{"version": 5}"#, r#"{"version": "5"}"#]
            .into_iter()
            .chain([r#"{"version": "x.1"}"#, r#"{"version": "5.x"}"#])
        {
            install(dir.path(), package);
            assert_eq!(hidden("typescript", dir.path(), "a.ts"), None, "{package}");
        }
        // Nor is one no package has the size of.
        let huge = " ".repeat(usize::try_from(file::TEXT_LIMIT).unwrap());
        install(dir.path(), &format!(r#"{{"version": "5.9.3"}}{huge}"#));
        assert_eq!(hidden("typescript", dir.path(), "a.ts"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_package_is_read_where_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let (root, store) = (dir.path().join("w"), dir.path().join("store"));
        install(&store, r#"{"version": "5.9.3"}"#);
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        let theirs = store.join("node_modules/typescript");
        std::os::unix::fs::symlink(&theirs, root.join("node_modules/typescript")).unwrap();
        assert_eq!(hidden("typescript", &root, "a.ts"), uses("5.9"));
        std::fs::remove_dir_all(&theirs).unwrap();
        assert_eq!(hidden("typescript", &root, "a.ts"), None);
    }
}

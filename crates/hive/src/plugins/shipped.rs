//! The language plugins that come with Hive (38.21b, `docs/spike/plugins-languages.md` §3.3,
//! §9): their manifests, inside the program, read by the same parser as any plugin's
//! ([`Origin::Shipped`]). Each names the servers the user or the project may already have, and
//! how Hive's own copy starts: that is what [`crate::servers`] keeps, by the plugin's id, from
//! `servers/pins.json`. TypeScript's and Python's only read (38.21c, e), so on this Mac that copy
//! starts in the sandbox without a question.

use std::sync::LazyLock;

use super::manifest::{self, Manifest, Origin};

/// The manifests, in the order their languages are looked at and listed.
const MANIFESTS: [&str; 5] = [
    include_str!("shipped/typescript.json"),
    include_str!("shipped/rust.json"),
    include_str!("shipped/python.json"),
    include_str!("shipped/go.json"),
    include_str!("shipped/deno.json"),
];

/// Hive's own plugins; one with a problem (never: a test reads each) is left out.
pub fn manifests() -> impl Iterator<Item = Manifest> {
    MANIFESTS.iter().filter_map(|json| {
        let (manifest, problems) = manifest::parse_from(json.as_bytes(), Origin::Shipped);
        manifest.filter(|_| problems.is_empty())
    })
}

/// Their ids, which no other author's plugin with languages may have.
pub fn ids() -> &'static [String] {
    static IDS: LazyLock<Vec<String>> = LazyLock::new(|| {
        let mut ids: Vec<String> = manifests().map(|manifest| manifest.id).collect();
        ids.sort();
        ids
    });
    &IDS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::manifest::language::Access;

    /// A server that starts unasked is Hive's own copy: the store has it by the manifest's names.
    #[test]
    fn a_server_that_may_start_unasked_is_one_of_the_stores_by_its_name() {
        let pins = crate::servers::pins();
        for manifest in manifests() {
            let server = &manifest.languages[0].server;
            let pin = pins.iter().find(|pin| pin.plugin == manifest.id);
            let named = pin.is_some_and(|pin| pin.name == server.name);
            assert!(server.access != Access::Read || named, "{}", manifest.id);
        }
    }

    #[test]
    fn every_manifest_hive_ships_is_right_and_only_typescripts_and_pythons_may_start_unasked() {
        for json in MANIFESTS {
            let (manifest, problems) = manifest::parse_from(json.as_bytes(), Origin::Shipped);
            assert_eq!(problems, Vec::<String>::new());
            let manifest = manifest.unwrap();
            assert_eq!(manifest.languages.len(), 1);
            let language = &manifest.languages[0];
            assert_eq!(manifest.id, language.id);
            // What is downloaded is in `servers/pins.json` alone.
            assert!(language.server.get.is_empty());
        }
        let of = |manifest: Manifest| {
            let language = manifest.languages.into_iter().next().unwrap();
            let server = language.server;
            let needs: Vec<String> = server.needs.into_iter().map(|n| n.program).collect();
            (
                language.id,
                server.access,
                server.told,
                language.markers,
                needs,
            )
        };
        let row = |id: &str, access, told, markers: &[&str], needs: &[&str]| {
            let all = |names: &[&str]| names.iter().map(|&n| n.to_owned()).collect::<Vec<_>>();
            (id.to_owned(), access, told, all(markers), all(needs))
        };
        let deno = ["deno.json", "deno.jsonc"];
        assert_eq!(
            manifests().map(of).collect::<Vec<_>>(),
            [
                row("typescript", Access::Read, false, &[], &[]),
                row("rust", Access::Project, false, &[], &["cargo", "rustc"]),
                row("python", Access::Read, true, &[], &[]),
                row("go", Access::Project, false, &[], &[]),
                row("deno", Access::Project, true, &deno, &[]),
            ]
        );
    }

    /// Hive's own copy is offered for the plugin whose server has its name (`Offers::installable`),
    /// and starts with that server's arguments; Go has none, and says how to get it.
    #[test]
    fn a_server_hive_downloads_is_the_one_its_manifest_names() {
        let named: Vec<(String, String, Vec<String>, bool)> = manifests()
            .map(|manifest| {
                let server = manifest.languages.into_iter().next().unwrap().server;
                (
                    manifest.id,
                    server.name,
                    server.args,
                    server.setup.is_some(),
                )
            })
            .collect();
        let pins = crate::servers::pins();
        for (plugin, name, args, setup) in &named {
            let pinned = pins.iter().find(|p| p.plugin == *plugin);
            match plugin.as_str() {
                "go" => assert!(pinned.is_none() && *setup),
                _ => assert_eq!(&pinned.unwrap().name, name),
            }
            let expected: &[&str] = match plugin.as_str() {
                "python" => &["server"],
                "deno" => &["lsp"],
                "typescript" => &["--lsp", "--stdio"],
                _ => &[],
            };
            assert_eq!(args, expected, "{plugin}");
        }
    }

    /// A pyright of the user's is started as it was before `ty` came (38.21e).
    #[test]
    fn a_pyright_of_the_users_starts_as_before() {
        let python = manifests().find(|m| m.id == "python").unwrap();
        let server = &python.languages[0].server;
        let found: Vec<_> = (server.existing.iter())
            .map(|e| (&*e.program, e.project.as_deref(), e.args.join(" ")))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "basedpyright-langserver",
                    Some(".venv/bin/basedpyright-langserver"),
                    "--stdio".to_owned()
                ),
                (
                    "pyright-langserver",
                    Some(".venv/bin/pyright-langserver"),
                    "--stdio".to_owned()
                ),
            ]
        );
    }
}

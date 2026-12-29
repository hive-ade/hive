//! The language plugins that come with Hive (38.21b, `docs/spike/plugins-languages.md` §3.3,
//! §9): their manifests, inside the program, read by the same parser as any plugin's
//! ([`Origin::Shipped`]). Each names servers the user may already have, or the project's own;
//! Hive's own copy of one is what [`crate::servers`] keeps, by the plugin's id. TypeScript's only
//! reads (38.21c), so on this Mac that copy starts in the sandbox without a question.

use super::manifest::{self, Manifest, Origin};

/// The manifests, in the order their languages are looked at and listed.
const MANIFESTS: [&str; 4] = [
    include_str!("shipped/typescript.json"),
    include_str!("shipped/rust.json"),
    include_str!("shipped/python.json"),
    include_str!("shipped/go.json"),
];

/// Hive's own plugins; one with a problem (never: a test reads each) is left out.
pub fn manifests() -> impl Iterator<Item = Manifest> {
    MANIFESTS.iter().filter_map(|json| {
        let (manifest, problems) = manifest::parse_from(json.as_bytes(), Origin::Shipped);
        manifest.filter(|_| problems.is_empty())
    })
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
    fn every_manifest_hive_ships_is_right_and_only_typescripts_server_may_start_unasked() {
        for json in MANIFESTS {
            let (manifest, problems) = manifest::parse_from(json.as_bytes(), Origin::Shipped);
            assert_eq!(problems, Vec::<String>::new());
            let manifest = manifest.unwrap();
            assert_eq!(manifest.languages.len(), 1);
            let language = &manifest.languages[0];
            assert_eq!(manifest.id, language.id);
            assert!(language.server.get.is_empty());
            // Nothing else without the project's permission.
            let access = match &*manifest.id {
                "typescript" => Access::Read,
                _ => Access::Project,
            };
            assert_eq!(language.server.access, access);
            assert_eq!(language.markers, Vec::<String>::new());
        }
        let ids: Vec<String> = manifests().map(|manifest| manifest.id).collect();
        assert_eq!(ids, ["typescript", "rust", "python", "go"]);
    }
}

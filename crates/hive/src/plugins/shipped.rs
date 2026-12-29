//! The language plugins that come with Hive (38.21b, `docs/spike/plugins-languages.md` §3.3,
//! §9): their manifests, inside the program, read by the same parser as any plugin's
//! ([`Origin::Shipped`]). Today each names only servers the user already has, or the project's
//! own: nothing here is downloaded.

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

    #[test]
    fn every_manifest_hive_ships_is_right_and_starts_only_what_the_project_allows() {
        for json in MANIFESTS {
            let (manifest, problems) = manifest::parse_from(json.as_bytes(), Origin::Shipped);
            assert_eq!(problems, Vec::<String>::new());
            let manifest = manifest.unwrap();
            assert_eq!(manifest.languages.len(), 1);
            let language = &manifest.languages[0];
            assert_eq!(manifest.id, language.id);
            // As before 38.21b: nothing to download, nothing without the project's permission.
            assert!(language.server.get.is_empty());
            assert_eq!(language.server.access, manifest::language::Access::Project);
            assert_eq!(language.markers, Vec::<String>::new());
        }
        let ids: Vec<String> = manifests().map(|manifest| manifest.id).collect();
        assert_eq!(ids, ["typescript", "rust", "python", "go"]);
    }
}

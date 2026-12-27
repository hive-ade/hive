//! What a changed file is to someone reading the changes (37.14, #37): code, tests, documents
//! and settings, or nothing to read (written by a tool, or only renamed). Rules on its path, the
//! repository's `linguist-generated` attribute and its first bytes, no model. They are
//! conservative: when in doubt, it is code, since what is wrongly folded may go unread.

use std::collections::HashMap;
use std::io::{self, Read};
use std::path::Path;

use hive_protocol::FileClass;

use crate::git;

/// The first bytes of a file looked at for a tool's header.
const HEAD: u64 = 2048;

/// Lockfiles, by name.
const LOCKFILES: &[&str] = &[
    ".terraform.lock.hcl",
    "Cargo.lock",
    "Cartfile.resolved",
    "Gemfile.lock",
    "MODULE.bazel.lock",
    "Package.resolved",
    "Pipfile.lock",
    "Podfile.lock",
    "bun.lock",
    "bun.lockb",
    "composer.lock",
    "deno.lock",
    "flake.lock",
    "go.sum",
    "go.work.sum",
    "gradle.lockfile",
    "mix.lock",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "packages.lock.json",
    "pdm.lock",
    "pixi.lock",
    "pnpm-lock.yaml",
    "poetry.lock",
    "pubspec.lock",
    "uv.lock",
    "yarn.lock",
];

/// How the files code generators and minifiers write end.
const GENERATED: &[&str] = &[
    ".css.map",
    ".freezed.dart",
    ".g.cs",
    ".g.dart",
    ".js.map",
    ".min.css",
    ".min.js",
    ".pb.cc",
    ".pb.go",
    ".pb.h",
    ".pb.swift",
    "_pb2.py",
    "_pb2.pyi",
    "_pb2_grpc.py",
];

/// Folders that hold tests in every language.
const TEST_FOLDERS: &[&str] = &[
    "__mocks__",
    "__snapshots__",
    "__tests__",
    "Tests",
    "e2e",
    "test",
    "testdata",
    "tests",
];

/// How each language's test files end: the extensions, then the endings of the name before them.
const TEST_ENDINGS: &[(&[&str], &[&str])] = &[
    (
        &["cjs", "cts", "js", "jsx", "mjs", "mts", "ts", "tsx"],
        &[".cy", ".e2e", ".spec", ".test", ".test-d"],
    ),
    (&["rs"], &["_test", "_tests"]),
    (&["go", "py", "dart", "exs"], &["_test"]),
    (&["rb"], &["_spec", "_test"]),
    (
        &["c", "cc", "cpp", "cxx"],
        &["_test", "_tests", "_unittest"],
    ),
    (&["cs", "java", "kt", "php"], &["Test", "Tests"]),
    (&["scala"], &["Spec", "Test"]),
    (&["swift"], &["Tests"]),
];

/// Documents, and settings: by extension.
const DOCS: &[&str] = &[
    "adoc",
    "cfg",
    "conf",
    "ini",
    "json",
    "json5",
    "jsonc",
    "markdown",
    "md",
    "mdx",
    "plist",
    "properties",
    "rst",
    "toml",
    "txt",
    "yaml",
    "yml",
];

/// Documents and settings without an extension that says so, by name in any case.
const DOC_NAMES: &[&str] = &[
    "authors",
    "changelog",
    "codeowners",
    "contributing",
    "contributors",
    "copying",
    "go.mod",
    "licence",
    "license",
    "notice",
    "readme",
];

/// The class of the file `path` (`/`-separated, relative to its worktree). `moved`: renamed,
/// nothing in it changed. `attribute` is its `linguist-generated`, when set: what the repository
/// says wins over the name and the header. `head` reads its first bytes, only when they decide.
pub fn of(
    path: &str,
    moved: bool,
    attribute: Option<bool>,
    head: impl FnOnce() -> Vec<u8>,
) -> FileClass {
    if moved {
        return FileClass::Renamed;
    }
    let named = by_name(path);
    let generated = attribute.unwrap_or_else(|| {
        named == FileClass::Generated || says_generated(&head(), is_markup(path))
    });
    match (generated, named) {
        (true, _) => FileClass::Generated,
        // The repository says a person writes it, whatever its name.
        (false, FileClass::Generated) => FileClass::Code,
        (false, named) => named,
    }
}

/// The class `path`'s name and folders tell.
fn by_name(path: &str) -> FileClass {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    let extension = extension.to_ascii_lowercase();
    if LOCKFILES.contains(&name) || GENERATED.iter().any(|end| name.ends_with(end)) {
        FileClass::Generated
    } else if folders.split('/').any(|f| TEST_FOLDERS.contains(&f))
        || is_test(name, stem, &extension)
    {
        FileClass::Tests
    } else if name.starts_with('.')
        || (DOCS.contains(&extension.as_str()) && name != "CMakeLists.txt")
        || DOC_NAMES.contains(&name.to_ascii_lowercase().as_str())
    {
        FileClass::Docs
    } else {
        FileClass::Code
    }
}

/// Whether a file's name is the one its language gives a test.
fn is_test(name: &str, stem: &str, extension: &str) -> bool {
    let ends = |endings: &[&str]| endings.iter().any(|end| stem.ends_with(end));
    matches!(name, "conftest.py" | "tests.rs")
        || extension == "snap"
        || (extension == "py" && stem.starts_with("test_"))
        || TEST_ENDINGS
            .iter()
            .any(|(extensions, endings)| extensions.contains(&extension) && ends(endings))
}

/// Whether the comments of `path` are only `<!-- -->`: its `#` and `*` are headings and lists.
fn is_markup(path: &str) -> bool {
    let extension = path.rsplit('.').next().unwrap_or_default();
    ["htm", "html", "markdown", "md", "mdx", "xml"]
        .iter()
        .any(|markup| extension.eq_ignore_ascii_case(markup))
}

/// What starts a line of a comment in a document.
const MARKUP_COMMENTS: &[&str] = &["<!--"];
/// What starts a line of a comment in code, the longer first.
const COMMENTS: &[&str] = &[
    "\"\"\"", "'''", "//!", "///", "//", "/**", "/*", "(*", "{-", "--", "*", "#", ";", "%",
];

/// Whether the first bytes of a file hold, in a comment, a line only a tool writes: `@generated`,
/// "Code generated by … DO NOT EDIT", "This file was automatically generated" and the like.
fn says_generated(head: &[u8], markup: bool) -> bool {
    if head.contains(&0) {
        return false;
    }
    let starts = if markup { MARKUP_COMMENTS } else { COMMENTS };
    let head = String::from_utf8_lossy(head).to_lowercase();
    head.lines().any(|line| {
        let line = line.trim();
        let comment = starts.iter().find_map(|start| line.strip_prefix(start));
        comment.is_some_and(|text| tool_wrote(text.trim()))
    })
}

/// What a tool's header says, when [`HANDS_OFF`] follows it on its line.
const SAYS: &[&str] = &[
    "auto generated",
    "auto-generated",
    "autogenerated",
    "automatically generated",
    "code generated",
    "file generated",
    "generated by",
    "generated code",
    "generated file",
    "generated from",
];
const HANDS_OFF: &[&str] = &["do not edit", "do not modify", "don't edit"];
/// How a header starts that says it on a line alone.
const OPENS: &[&str] = &[
    "<auto-generated",
    "auto generated by",
    "auto-generated by",
    "autogenerated by",
    "automatically generated by",
    "this file is auto generated",
    "this file is auto-generated",
    "this file is autogenerated",
    "this file is automatically generated",
    "this file is generated",
    "this file was auto generated",
    "this file was auto-generated",
    "this file was autogenerated",
    "this file was automatically generated",
    "this file was generated",
];

/// Whether the comment line `text`, in lower case, is a tool's header.
fn tool_wrote(text: &str) -> bool {
    let holds = |phrases: &[&str]| phrases.iter().any(|phrase| text.contains(phrase));
    // The mark itself, not a word that starts as it nor one quoted in a sentence.
    let marked = text.split_whitespace().any(|word| {
        word.strip_prefix("@generated")
            .is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '`'))
    });
    marked
        || (holds(SAYS) && holds(HANDS_OFF))
        || OPENS.iter().any(|opening| text.starts_with(opening))
}

/// The first bytes of the file at `path`; none when it is not a regular file that can be read.
pub fn head(path: &Path) -> Vec<u8> {
    let mut bytes = Vec::new();
    if path.symlink_metadata().is_ok_and(|meta| meta.is_file())
        && let Ok(file) = crate::changes::open_nonblocking(path)
    {
        // What was read before an error is still its first bytes.
        let _ = file.take(HEAD).read_to_end(&mut bytes);
    }
    bytes
}

/// The `linguist-generated` attribute of each of `paths` in the worktree at `dir`, from one run
/// of git's for all of them; a path without it is left out.
pub fn attributes<'p>(
    dir: &Path,
    paths: impl Iterator<Item = &'p [u8]>,
) -> io::Result<HashMap<Vec<u8>, bool>> {
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path);
        input.push(0);
    }
    if input.is_empty() {
        return Ok(HashMap::new());
    }
    let args = ["check-attr", "-z", "--stdin", "linguist-generated"];
    git::background_with(dir, &args, &input).map(|out| parse_attributes(&out))
}

/// Parses `git check-attr -z`: path, attribute, value; `-linguist-generated` is false, a value
/// that is not a yes or a no nothing.
fn parse_attributes(out: &[u8]) -> HashMap<Vec<u8>, bool> {
    let fields: Vec<&[u8]> = out.split(|&b| b == 0).collect();
    let set = |value: &[u8]| match value {
        b"set" | b"true" => Some(true),
        b"unset" | b"false" => Some(false),
        _ => None,
    };
    let (records, _) = fields.as_chunks::<3>();
    records
        .iter()
        .filter_map(|[path, _, value]| Some((path.to_vec(), set(value)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use FileClass::{Code, Docs, Generated, Renamed, Tests};

    /// The class of `path`, with nothing else known of it.
    fn named(path: &str) -> FileClass {
        of(path, false, None, Vec::new)
    }

    #[test]
    fn a_name_tells_its_class() {
        let code = [
            "src/main.rs",
            "src/test.rs",
            "crates/hive/src/testing.rs",
            "src/latest.ts",
            "src/contest.py",
            "src/attest.go",
            "src/ABTest.swift",
            "src/Test.tsx",
            "src/protest_march.py",
            "app/specs/loader.rb",
            "spec/openapi.ts",
            "Makefile",
            "Dockerfile",
            "CMakeLists.txt",
            "src/shop.css",
            "index.html",
            "assets/logo.png",
            "vite.config.ts",
            "src/lock.rs",
            "src/generated.rs",
            "src/map.js",
            "src/snap",
            "a",
            "",
            "/",
        ];
        let tests = [
            "crates/hive/tests/integration/main.rs",
            "crates/hive/src/mentions/tests.rs",
            "src/parse_test.rs",
            "src/parse_tests.rs",
            "src/a.test.ts",
            "src/a.test.tsx",
            "src/a.spec.js",
            "src/a.e2e.mts",
            "src/a.cy.jsx",
            "src/a.test-d.ts",
            "e2e/seen.ts",
            "src/__tests__/a.js",
            "src/__mocks__/fs.js",
            "src/__snapshots__/a.js.snap",
            "src/a.snap",
            "pkg/server_test.go",
            "pkg/testdata/in.json",
            "app/test_views.py",
            "app/views_test.py",
            "app/conftest.py",
            "tests/README.md",
            "Tests/HiveTests/Parser.swift",
            "App/ParserTests.swift",
            "app/src/test/java/shop/Orders.java",
            "app/OrdersTest.java",
            "app/OrdersTests.kt",
            "Orders/OrdersTests.cs",
            "app/OrdersTest.php",
            "app/OrdersSpec.scala",
            "spec/order_spec.rb",
            "lib/order_test.dart",
            "lib/order_test.exs",
            "base/strings_unittest.cc",
        ];
        let docs = [
            "README.md",
            "README",
            "docs/api.MD",
            "docs/guide.rst",
            "LICENSE",
            "CHANGELOG.txt",
            ".github/CODEOWNERS",
            ".github/workflows/ci.yml",
            ".gitignore",
            ".env.example",
            "src/.eslintrc.js",
            "Cargo.toml",
            "package.json",
            "tsconfig.json",
            "go.mod",
            "gradle.properties",
            "setup.cfg",
            "Info.plist",
        ];
        let generated = [
            "Cargo.lock",
            "fuzz/Cargo.lock",
            "package-lock.json",
            "web/pnpm-lock.yaml",
            "bun.lock",
            "yarn.lock",
            "poetry.lock",
            "go.sum",
            "Package.resolved",
            ".terraform.lock.hcl",
            "dist/app.min.js",
            "dist/app.js.map",
            "api/orders.pb.go",
            "api/orders_pb2.py",
            "lib/order.g.dart",
            // Written by a tool wherever it is.
            "tests/fixtures/Cargo.lock",
        ];
        for (class, paths) in [
            (Code, &code[..]),
            (Tests, &tests),
            (Docs, &docs),
            (Generated, &generated),
        ] {
            for path in paths {
                assert_eq!(named(path), class, "{path}");
            }
        }
    }

    #[test]
    fn a_tools_header_makes_it_generated() {
        for head in [
            "// Code generated by protoc-gen-go. DO NOT EDIT.\npackage a",
            "// @generated by prost-build\n",
            "# This file is automatically @generated by Cargo.\n",
            "/**\n * @generated SignedSource<<0123>>\n */",
            "/* @generated */",
            "/* automatically generated by rust-bindgen 0.69.4 */",
            "//! This file is generated by build.rs.",
            "# Generated by the protocol buffer compiler.  DO NOT EDIT!\n",
            "//------\n// <auto-generated>\n//     This code was generated by a tool.\n",
            "#!/bin/sh\n# This file was generated by configure.\n",
            "/* eslint-disable */\n// This file is auto-generated.\n// Do not edit by hand\n",
            "-- Autogenerated file, do not modify\n",
            "\"\"\"This file is generated from orders.proto.\"\"\"",
            "// GENERATED CODE - DO NOT MODIFY BY HAND\r\n",
        ] {
            let class = of("src/a.rs", false, None, || head.into());
            assert_eq!(class, Generated, "{head}");
        }
        let html = || b"<!-- This file is generated by mdbook. -->".to_vec();
        assert_eq!(of("docs/a.md", false, None, html), Generated);
    }

    #[test]
    fn a_header_in_doubt_is_a_persons() {
        for head in [
            "",
            "// Reads the `@generated` header.\n",
            "// Files with a `// @generated` line.\n",
            "// The @generatedness of a file.\n",
            "const MARK: &str = \"@generated\";\n",
            "let a = 1; // Code generated by x. DO NOT EDIT.\n",
            "// Names generated by the parser.\n",
            "// Do not edit the order of these.\n",
            "// Finds what this file was generated from.\n",
            "// This file is not generated.\n",
            "// @generated\n\0",
        ] {
            let class = of("src/a.rs", false, None, || head.into());
            assert_eq!(class, Code, "{head}");
        }
        // A heading of a document is no comment.
        let heading = || b"# Generated files: do not edit\n* @generated\n".to_vec();
        assert_eq!(of("docs/a.MD", false, None, heading), Docs);
        assert_eq!(of("src/a.py", false, None, heading), Generated);
    }

    #[test]
    fn the_repository_has_the_last_word_but_on_a_move() {
        let header = || b"// @generated\n".to_vec();
        assert_eq!(of("src/a.rs", false, Some(true), Vec::new), Generated);
        assert_eq!(of("README.md", false, Some(true), Vec::new), Generated);
        assert_eq!(of("src/a.rs", false, Some(false), header), Code);
        assert_eq!(of("tests/a.rs", false, Some(false), header), Tests);
        // `-linguist-generated` on a lockfile.
        assert_eq!(of("Cargo.lock", false, Some(false), header), Code);
        assert_eq!(of("Cargo.lock", true, Some(true), header), Renamed);
        // The file is read only when its first bytes decide.
        let reads = std::cell::Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            Vec::new()
        };
        assert_eq!(of("yarn.lock", false, None, read), Generated);
        assert_eq!(of("src/a.rs", false, Some(false), read), Code);
        assert_eq!(of("src/a.rs", true, None, read), Renamed);
        assert_eq!(reads.get(), 0);
        assert_eq!(of("src/a.rs", false, None, read), Code);
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn attributes_are_parsed() {
        let out = b"a\0linguist-generated\0set\0b\nc\0linguist-generated\0unset\0\
d\0linguist-generated\0unspecified\0e\0linguist-generated\0true\0\
f\0linguist-generated\0false\0g\0linguist-generated\0maybe\0h\0linguist-generated\0";
        let want = [("a", true), ("b\nc", false), ("e", true), ("f", false)];
        let want = want.map(|(path, set)| (path.as_bytes().to_vec(), set));
        assert_eq!(parse_attributes(out), HashMap::from(want));
        assert_eq!(parse_attributes(b""), HashMap::new());
    }

    #[test]
    fn attributes_come_from_the_repository_for_any_name() {
        let dir = tempfile::tempdir().unwrap();
        crate::health::tests::run(dir.path(), &["init", "-q"]);
        let rules = "gen/** linguist-generated\ngen/mine.rs -linguist-generated\n\
                     *.x linguist-generated=true\n*.y linguist-generated=false\n";
        std::fs::write(dir.path().join(".gitattributes"), rules).unwrap();
        let odd = "gen/a\nb \"c\".rs";
        let paths = [odd, "gen/mine.rs", "a.x", "a.y", "src/a.rs", "-z"];
        let found = attributes(dir.path(), paths.iter().map(|p| p.as_bytes())).unwrap();
        let want = [
            (odd, true),
            ("gen/mine.rs", false),
            ("a.x", true),
            ("a.y", false),
        ];
        let want = want.map(|(path, set)| (path.as_bytes().to_vec(), set));
        assert_eq!(found, HashMap::from(want));
        // Nothing to ask: git is not run, so a folder outside git is no error.
        let outside = tempfile::tempdir().unwrap();
        let none = attributes(outside.path(), std::iter::empty()).unwrap();
        assert_eq!(none, HashMap::new());
        assert!(attributes(outside.path(), [&b"a"[..]].into_iter()).is_err());
    }

    #[test]
    fn only_the_first_bytes_of_a_regular_file_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        std::fs::write(&file, vec![b'x'; HEAD as usize + 1]).unwrap();
        assert_eq!(head(&file), vec![b'x'; HEAD as usize]);
        std::fs::write(&file, "short").unwrap();
        assert_eq!(head(&file), b"short");
        assert_eq!(head(&dir.path().join("missing")), b"");
        assert_eq!(head(dir.path()), b"");
        // A link is its target's name, not the target; a FIFO would never answer.
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert_eq!(head(&link), b"");
            let fifo = dir.path().join("fifo");
            nix::unistd::mkfifo(&fifo, nix::sys::stat::Mode::S_IRWXU).unwrap();
            assert_eq!(head(&fifo), b"");
        }
    }

    /// A small deterministic generator (no `proptest` in the workspace), as `mentions`'.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n as u64) as usize
        }

        fn text(&mut self, pieces: &[&str]) -> String {
            let n = self.below(8);
            (0..n).map(|_| pieces[self.below(pieces.len())]).collect()
        }
    }

    #[test]
    fn any_name_and_any_bytes_have_a_class_the_rules_hold_for() {
        let names = [
            "/",
            ".",
            "..",
            "test",
            "tests",
            "_test",
            ".rs",
            ".md",
            ".lock",
            "Cargo",
            "é",
            "\n",
            "@generated",
            " ",
            ".min.js",
            "\u{202e}",
        ];
        let texts = [
            "// ",
            "@generated",
            "\n",
            "\0",
            "do not edit",
            "generated by ",
            "é",
            "*",
            "<!--",
            "`",
        ];
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for _ in 0..3000 {
            let (path, text) = (rng.text(&names), rng.text(&texts));
            let of = |moved, attribute| of(&path, moved, attribute, || text.clone().into());
            assert_eq!(of(true, None), Renamed, "{path:?}");
            assert_eq!(of(false, Some(true)), Generated, "{path:?}");
            assert!(!of(false, Some(false)).is_noise(), "{path:?}");
            // The header only ever makes it generated: it changes no class to another.
            let class = of(false, None);
            assert!(class == Generated || class == named(&path), "{path:?}");
            // A deeper folder of no meaning changes nothing.
            assert_eq!(named(&format!("src/{path}")), named(&path), "{path:?}");
        }
    }
}

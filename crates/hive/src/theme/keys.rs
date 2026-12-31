//! The fixed table of theme keys (`docs/spike/themes.md` §9): each key's type, range and the one
//! CSS variable or xterm field it sets. Nothing else of a theme file reaches the app.

/// What a key's value must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
    Color,
    /// A colour without transparency (xterm's search decorations).
    Opaque,
    /// Pixels from `min` to `max`, whole or with one decimal.
    Px { min: i64, max: i64 },
    /// The terminal's line height, 1 to 2 with at most two decimals.
    LineHeight,
    /// A CSS font family list.
    Family,
    /// `true` or `false`; written as the word given, or `normal` (a syntax style's italic or
    /// bold). Unset is false.
    Flag(&'static str),
}

/// Where a key's value goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    /// A CSS custom property.
    Var(&'static str),
    /// The same property while the diff's colours are colour-blind (28.6); unset, the
    /// standard key's value stays.
    Colorblind(&'static str),
    /// xterm `ITheme` (or search decoration) fields.
    Term(&'static [&'static str]),
    TermLineHeight,
    TermFamily,
    TermSize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// `section.key` (`colors.bg`, `fonts.code.size`, `syntax.comment.italic`).
    pub path: &'static str,
    pub kind: Kind,
    pub out: Out,
    /// Unset in the whole chain, the key takes this key's value (§4.1's linked keys).
    pub link: Option<&'static str>,
}

const fn key(path: &'static str, kind: Kind, out: Out) -> Key {
    Key {
        path,
        kind,
        out,
        link: None,
    }
}

const fn color(path: &'static str, var: &'static str) -> Key {
    key(path, Kind::Color, Out::Var(var))
}

const fn blind(path: &'static str, var: &'static str) -> Key {
    key(path, Kind::Color, Out::Colorblind(var))
}

const fn px(path: &'static str, var: &'static str, min: i64, max: i64) -> Key {
    key(path, Kind::Px { min, max }, Out::Var(var))
}

const fn term(path: &'static str, kind: Kind, fields: &'static [&'static str]) -> Key {
    key(path, kind, Out::Term(fields))
}

const fn linked(path: &'static str, fields: &'static [&'static str], to: &'static str) -> Key {
    Key {
        path,
        kind: Kind::Color,
        out: Out::Term(fields),
        link: Some(to),
    }
}

/// A colour that follows another one while no theme in the chain sets it (33.19: the focus ring
/// is the accent's; 33.20: the identity's colours are the theme's own).
const fn follows(path: &'static str, var: &'static str, to: &'static str) -> Key {
    Key {
        link: Some(to),
        ..color(path, var)
    }
}

/// A syntax group: its colour, italic and bold.
macro_rules! syntax {
    ($($name:literal),* $(,)?) => {
        [$(
            color(concat!("syntax.", $name), concat!("--syn-", $name)),
            key(concat!("syntax.", $name, ".italic"), Kind::Flag("italic"), Out::Var(concat!("--syn-", $name, "-style"))),
            key(concat!("syntax.", $name, ".bold"), Kind::Flag("bold"), Out::Var(concat!("--syn-", $name, "-weight"))),
        )*]
    };
}

const SYNTAX: [Key; 30] = syntax!(
    "keyword", "name", "function", "constant", "type", "operator", "comment", "string", "plain",
    "invalid",
);

const COLORS: [Key; 40] = [
    color("colors.bg", "--bg"),
    color("colors.panel", "--panel"),
    color("colors.bar", "--bar"),
    // The identity's names for the three surfaces (33.20, `docs/review/design/identity.md` §5:
    // the frame, the pane where the work is, what floats); each is its surface's unless set. The
    // frame holds the sidebar's tree (34.1), so unset it is the sidebar's surface, the panel.
    follows("colors.window", "--window", "colors.panel"),
    follows("colors.pane", "--pane", "colors.bg"),
    follows("colors.raised", "--raised", "colors.panel"),
    color("colors.hover", "--hover"),
    color("colors.selected", "--selected"),
    color("colors.selected-hover", "--selected-hover"),
    color("colors.border", "--border"),
    color("colors.border-subtle", "--border-subtle"),
    color("colors.tree-line", "--tree-line"),
    follows("colors.focus", "--focus", "colors.accent"),
    color("colors.accent", "--accent"),
    color("colors.accent-hover", "--accent-hover"),
    color("colors.accent-disabled", "--accent-disabled"),
    color("colors.on-accent", "--on-accent"),
    color("colors.on-accent-border", "--on-accent-border"),
    color("colors.text", "--text"),
    color("colors.text-2", "--text-2"),
    color("colors.text-3", "--text-3"),
    color("colors.text-4", "--text-4"),
    color("colors.close-hover", "--close-hover"),
    color("colors.on-close-hover", "--on-close-hover"),
    color("colors.danger-hover", "--danger-hover"),
    color("colors.warning-surface", "--warning-surface"),
    color("colors.warning-border", "--warning-border"),
    // What is not about an agent (33.20, the identity's §2 rule 3: amber is only an agent that
    // needs you): a warning's ink, a wait (connecting, checks running, a paused progress), a
    // program's progress, the connected dot, a refused value's ink, a merged pull request.
    // Unset, the colour the state key gave before (the git colours are the same in One Dark and
    // One Light; a merged pull request has no git colour); Hive's pair sets the neutral inks.
    follows("colors.warning", "--warning", "git.modified"),
    follows("colors.pending", "--pending", "git.modified"),
    follows("colors.progress", "--progress", "git.renamed"),
    follows("colors.connected", "--connected", "git.added"),
    follows("colors.error", "--error", "git.deleted"),
    follows("colors.merged", "--merged", "states.subagents"),
    color("colors.match", "--match"),
    color("colors.active-line", "--active-line"),
    color("colors.editor-selection", "--editor-selection"),
    // What is behind a dialog is the frame (36.1): the app draws this colour at 78%. Unset, as the
    // frame is, it is the panel (a link is one step).
    follows("colors.backdrop", "--backdrop", "colors.panel"),
    color("colors.shadow", "--shadow"),
    color("colors.shadow-picker", "--shadow-picker"),
    color("colors.shadow-toast", "--shadow-toast"),
];

const STATES: [Key; 11] = [
    color("states.permission", "--state-permission"),
    color("states.error", "--state-error"),
    color("states.you", "--state-you"),
    color("states.working", "--state-working"),
    color("states.subagents", "--state-subagents"),
    color("states.idle", "--state-idle"),
    color("states.ended", "--state-ended"),
    color("git.modified", "--git-modified"),
    color("git.added", "--git-added"),
    color("git.deleted", "--git-deleted"),
    color("git.renamed", "--git-renamed"),
];

/// The state cell's colours (33.20, `docs/review/design/identity.md` §5.1): amber, "an agent
/// needs you", as a fill, its edge and its fill under the pointer, the ink drawn on it, and the
/// ink on the error cell. Unset, the theme's own permission colour and its avatars' ink: the
/// identity's cells in another theme's colours (§5.5).
const CELL: [Key; 5] = [
    follows("states.amber", "--amber", "states.permission"),
    follows("states.amber-edge", "--amber-edge", "states.permission"),
    follows("states.amber-hover", "--amber-hover", "states.permission"),
    follows("states.amber-ink", "--amber-ink", "presence.ink"),
    follows("states.error-ink", "--error-ink", "presence.ink"),
];

const DIFF: [Key; 29] = [
    color("diff.added", "--diff-added"),
    color("diff.modified", "--diff-modified"),
    color("diff.removed", "--diff-removed"),
    color("diff.renamed", "--diff-renamed"),
    color("diff.added-line", "--diff-added-line"),
    color("diff.added-text", "--diff-added-text"),
    color("diff.removed-line", "--diff-removed-line"),
    color("diff.removed-text", "--diff-removed-text"),
    color("diff.moved", "--diff-moved"),
    color("diff.moved-line", "--diff-moved-line"),
    color("diff.hunk", "--diff-hunk"),
    color("diff.hunk-text", "--diff-hunk-text"),
    // On the changed lines' backgrounds a comment's own ink can be too quiet to read (39.14).
    follows("diff.comment", "--diff-comment", "syntax.comment"),
    blind("colorblind.diff.added", "--diff-added"),
    blind("colorblind.diff.modified", "--diff-modified"),
    blind("colorblind.diff.removed", "--diff-removed"),
    blind("colorblind.diff.renamed", "--diff-renamed"),
    blind("colorblind.diff.added-line", "--diff-added-line"),
    blind("colorblind.diff.added-text", "--diff-added-text"),
    blind("colorblind.diff.removed-line", "--diff-removed-line"),
    blind("colorblind.diff.removed-text", "--diff-removed-text"),
    blind("colorblind.diff.moved", "--diff-moved"),
    blind("colorblind.diff.moved-line", "--diff-moved-line"),
    blind("colorblind.diff.hunk", "--diff-hunk"),
    blind("colorblind.diff.hunk-text", "--diff-hunk-text"),
    blind("colorblind.git.modified", "--git-modified"),
    blind("colorblind.git.added", "--git-added"),
    blind("colorblind.git.deleted", "--git-deleted"),
    blind("colorblind.git.renamed", "--git-renamed"),
];

const PRESENCE: [Key; 9] = [
    color("presence.0", "--presence-0"),
    color("presence.1", "--presence-1"),
    color("presence.2", "--presence-2"),
    color("presence.3", "--presence-3"),
    color("presence.4", "--presence-4"),
    color("presence.5", "--presence-5"),
    color("presence.6", "--presence-6"),
    color("presence.7", "--presence-7"),
    color("presence.ink", "--presence-ink"),
];

const TERMINAL: [Key; 29] = [
    linked("terminal.background", &["background"], "colors.bg"),
    linked("terminal.foreground", &["foreground"], "colors.text"),
    term("terminal.cursor", Kind::Color, &["cursor"]),
    linked("terminal.cursor-accent", &["cursorAccent"], "colors.bg"),
    term("terminal.selection", Kind::Color, &["selectionBackground"]),
    term(
        "terminal.scrollbar",
        Kind::Color,
        &["scrollbarSliderBackground"],
    ),
    term(
        "terminal.scrollbar-hover",
        Kind::Color,
        &[
            "scrollbarSliderHoverBackground",
            "scrollbarSliderActiveBackground",
        ],
    ),
    term("terminal.black", Kind::Color, &["black"]),
    term("terminal.red", Kind::Color, &["red"]),
    term("terminal.green", Kind::Color, &["green"]),
    term("terminal.yellow", Kind::Color, &["yellow"]),
    term("terminal.blue", Kind::Color, &["blue"]),
    term("terminal.magenta", Kind::Color, &["magenta"]),
    term("terminal.cyan", Kind::Color, &["cyan"]),
    term("terminal.white", Kind::Color, &["white"]),
    term("terminal.bright-black", Kind::Color, &["brightBlack"]),
    term("terminal.bright-red", Kind::Color, &["brightRed"]),
    term("terminal.bright-green", Kind::Color, &["brightGreen"]),
    term("terminal.bright-yellow", Kind::Color, &["brightYellow"]),
    term("terminal.bright-blue", Kind::Color, &["brightBlue"]),
    term("terminal.bright-magenta", Kind::Color, &["brightMagenta"]),
    term("terminal.bright-cyan", Kind::Color, &["brightCyan"]),
    term("terminal.bright-white", Kind::Color, &["brightWhite"]),
    term("terminal.search-match", Kind::Opaque, &["matchBackground"]),
    term(
        "terminal.search-match-active",
        Kind::Opaque,
        &["activeMatchBackground"],
    ),
    term(
        "terminal.search-match-border",
        Kind::Opaque,
        &["activeMatchBorder"],
    ),
    term(
        "terminal.search-ruler",
        Kind::Opaque,
        &["matchOverviewRuler"],
    ),
    term(
        "terminal.search-ruler-active",
        Kind::Opaque,
        &["activeMatchColorOverviewRuler"],
    ),
    key(
        "terminal.line-height",
        Kind::LineHeight,
        Out::TermLineHeight,
    ),
];

const FONTS: [Key; 7] = [
    key("fonts.ui.family", Kind::Family, Out::Var("--font-sans")),
    key(
        "fonts.ui-mono.family",
        Kind::Family,
        Out::Var("--font-mono"),
    ),
    key("fonts.code.family", Kind::Family, Out::Var("--font-code")),
    px("fonts.code.size", "--fs-code", 8, 32),
    px("fonts.code.line-height", "--lh-code", 10, 48),
    key("fonts.terminal.family", Kind::Family, Out::TermFamily),
    key(
        "fonts.terminal.size",
        Kind::Px { min: 8, max: 32 },
        Out::TermSize,
    ),
];

const METRICS: [Key; 33] = [
    px("text.title", "--fs-title", 8, 32),
    px("text.body", "--fs-body", 8, 32),
    px("text.small", "--fs-small", 8, 32),
    px("text.mono", "--fs-mono", 8, 32),
    px("text.meta", "--fs-meta", 8, 32),
    px("text.kbd", "--fs-kbd", 8, 32),
    px("text.button-small", "--fs-button-small", 8, 32),
    px("text.body-line-height", "--lh-body", 10, 48),
    px("space.1", "--space-1", 0, 48),
    px("space.2", "--space-2", 0, 48),
    px("space.3", "--space-3", 0, 48),
    px("space.4", "--space-4", 0, 48),
    px("space.5", "--space-5", 0, 48),
    px("space.6", "--space-6", 0, 48),
    px("space.7", "--space-7", 0, 48),
    px("space.8", "--space-8", 0, 48),
    px("sizes.bar", "--bar-h", 24, 64),
    px("sizes.status", "--status-h", 16, 48),
    px("sizes.row-project", "--row-project-h", 14, 64),
    px("sizes.row-worktree", "--row-worktree-h", 14, 64),
    px("sizes.row-file", "--row-file-h", 14, 64),
    px("sizes.row-picker", "--row-picker-h", 14, 64),
    px("sizes.row-branch", "--row-branch-h", 14, 64),
    px("sizes.row-subagent", "--row-subagent-h", 14, 64),
    px("sizes.button", "--button-h", 14, 64),
    px("sizes.button-ghost", "--button-ghost-h", 14, 64),
    px("sizes.field", "--field-h", 14, 64),
    px("radius.sm", "--radius-sm", 0, 16),
    px("radius.base", "--radius", 0, 16),
    px("radius.md", "--radius-md", 0, 16),
    px("radius.lg", "--radius-lg", 0, 16),
    px("borders.width", "--border-w", 0, 3),
    px("borders.focus-width", "--focus-w", 1, 3),
];

/// Every theme key, in the order its output is written.
pub const KEYS: [&[Key]; 9] = [
    &COLORS, &STATES, &CELL, &DIFF, &SYNTAX, &PRESENCE, &TERMINAL, &FONTS, &METRICS,
];

/// Every key, one by one.
pub fn all() -> impl Iterator<Item = &'static Key> {
    KEYS.iter().flat_map(|group| group.iter())
}

/// The key at `path`.
pub fn find(path: &str) -> Option<&'static Key> {
    all().find(|key| key.path == path)
}

/// Whether `path` holds keys: a section (`colors`), a font (`fonts.code`), a syntax style
/// (`syntax.comment`) or a `colorblind` part.
pub fn is_section(path: &str) -> bool {
    all().any(|key| {
        key.path
            .strip_prefix(path)
            .is_some_and(|rest| rest.starts_with('.'))
    })
}

/// A pair of colours checked for WCAG AA (§5.3): the text or mark, what it is on (layers
/// composited in order over the first), and whether 3 (large text, marks) is enough.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pair {
    pub text: String,
    pub on: Vec<String>,
    pub large: bool,
}

fn pair(text: &str, on: &[&str], large: bool) -> Pair {
    Pair {
        text: text.into(),
        on: on.iter().map(|s| (*s).into()).collect(),
        large,
    }
}

/// The pairs checked: §5.3's table, 28.24's diff colours on the surfaces and the text on the
/// diff's line tints (both palettes), and 29.15's initials on the avatar colours.
pub fn pairs() -> Vec<Pair> {
    const SURFACES: [&str; 6] = [
        "colors.bg",
        "colors.panel",
        "colors.bar",
        "colors.window",
        "colors.hover",
        "colors.selected",
    ];
    const DIFF_SURFACES: [&str; 4] = [
        "colors.bg",
        "colors.panel",
        "colors.hover",
        "colors.selected",
    ];
    let mut pairs = Vec::new();
    for text in ["colors.text", "colors.text-2"] {
        for on in SURFACES {
            pairs.push(pair(text, &[on], false));
        }
    }
    pairs.push(pair("colors.on-accent", &["colors.accent"], false));
    pairs.push(pair("colors.on-accent", &["colors.merged"], false));
    pairs.push(pair("terminal.foreground", &["terminal.background"], false));
    for palette in ["", "colorblind."] {
        let diff = |key: &str| format!("{palette}diff.{key}");
        for (line, text) in [
            ("added-line", "added-text"),
            ("removed-line", "removed-text"),
        ] {
            let (line, text) = (diff(line), diff(text));
            pairs.push(pair("colors.text", &["colors.bg", &line], false));
            pairs.push(pair("colors.text", &["colors.bg", &line, &text], false));
        }
        // A moved line, and the label over the first of its block (37.16).
        let (moved, line) = (diff("moved"), diff("moved-line"));
        for text in ["colors.text", &moved] {
            pairs.push(pair(text, &["colors.bg", &line], false));
        }
        for color in ["added", "modified", "removed", "renamed"] {
            for on in DIFF_SURFACES {
                pairs.push(pair(&diff(color), &[on], false));
            }
        }
        // A pull request's open and closed labels (33.20).
        for fill in ["added", "removed"] {
            pairs.push(pair("colors.on-accent", &[&diff(fill)], false));
        }
    }
    for key in SYNTAX.iter().filter(|key| key.kind == Kind::Color) {
        pairs.push(pair(key.path, &["colors.bg"], false));
    }
    for chip in 0..8 {
        pairs.push(pair("presence.ink", &[&format!("presence.{chip}")], false));
    }
    // The frame (34.1) holds the tree: its quiet text, the states and the cell's edge on it too.
    for on in ["colors.bg", "colors.panel", "colors.window"] {
        pairs.push(pair("colors.text-3", &[on], true));
    }
    for on in ["colors.panel", "colors.window"] {
        for key in STATES {
            pairs.push(pair(key.path, &[on], true));
        }
        // The state cell's marks (33.20): its edge on the surface, each ink on its cell.
        pairs.push(pair("states.amber-edge", &[on], true));
    }
    pairs.push(pair("states.amber-ink", &["states.amber"], true));
    pairs.push(pair("states.amber-ink", &["states.amber-hover"], true));
    pairs.push(pair("states.error-ink", &["states.error"], true));
    for key in [
        "colors.warning",
        "colors.pending",
        "colors.progress",
        "colors.connected",
        "colors.error",
        "colors.merged",
    ] {
        pairs.push(pair(key, &["colors.panel"], true));
    }
    pairs.push(pair("diff.hunk-text", &["colors.bg", "diff.hunk"], true));
    pairs.push(pair("colors.focus", &["colors.bg"], true));
    pairs
}

/// The pairs a built-in keeps under AA (Q10: One Dark's look is #23's reference), as long as
/// both colours are still the built-in's.
pub const ACCEPTED: [(&str, &str, &str); 3] = [
    ("one-dark", "colors.text-2", "colors.selected"),
    ("one-dark", "syntax.name", "colors.bg"),
    ("one-dark", "syntax.comment", "colors.bg"),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_path_and_every_variable_is_named_once_and_safely() {
        let paths: BTreeSet<&str> = all().map(|key| key.path).collect();
        assert_eq!(paths.len(), all().count());
        let mut vars = BTreeSet::new();
        let mut blind = BTreeSet::new();
        let mut fields = BTreeSet::new();
        for key in all() {
            let (section, rest) = key.path.split_once('.').unwrap();
            assert!(!rest.is_empty() && !section.is_empty());
            let unique = match key.out {
                Out::Var(var) => vars.insert(var),
                Out::Colorblind(var) => blind.insert(var),
                Out::Term(names) => names.iter().all(|name| fields.insert(*name)),
                Out::TermLineHeight | Out::TermFamily | Out::TermSize => true,
            };
            assert!(unique, "{}", key.path);
            if let Out::Var(var) | Out::Colorblind(var) = key.out {
                // The pattern the app checks its launch cache with (spike §8).
                let name = var.strip_prefix("--").unwrap();
                assert!(
                    !name.is_empty()
                        && name
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                    "{var}"
                );
            }
            if let Some(link) = key.link {
                assert_eq!(find(link).map(|to| to.kind), Some(Kind::Color));
            }
        }
        // Every colour-blind key is a standard key's twin.
        for var in &blind {
            assert!(vars.contains(var), "{var}");
        }
        assert_eq!((vars.len(), blind.len(), fields.len()), (146, 16, 29));
    }

    #[test]
    fn the_table_is_built_by_its_helpers() {
        let at = |path: &str| *find(path).unwrap();
        assert_eq!(color("colors.bg", "--bg"), at("colors.bg"));
        assert_eq!(
            blind("colorblind.git.added", "--git-added"),
            at("colorblind.git.added")
        );
        assert_eq!(px("radius.base", "--radius", 0, 16), at("radius.base"));
        assert_eq!(
            term("terminal.red", Kind::Color, &["red"]),
            at("terminal.red")
        );
        assert_eq!(
            linked("terminal.foreground", &["foreground"], "colors.text"),
            at("terminal.foreground")
        );
        assert_eq!(
            follows("colors.focus", "--focus", "colors.accent"),
            at("colors.focus")
        );
        assert_eq!(
            key(
                "terminal.line-height",
                Kind::LineHeight,
                Out::TermLineHeight
            ),
            at("terminal.line-height")
        );
        assert_eq!(find("colors"), None);
        assert!(is_section("colors") && is_section("fonts.code") && is_section("syntax.comment"));
        assert!(is_section("colorblind") && is_section("colorblind.diff"));
        assert!(!is_section("colors.bg") && !is_section("color") && !is_section("fonts.co"));
    }

    #[test]
    fn the_pairs_are_the_spikes_with_the_diff_and_the_avatars() {
        let pairs = pairs();
        let count = |large: bool| pairs.iter().filter(|p| p.large == large).count();
        // Text: 12 surfaces (the frame's 2 since 34.1), on-accent on the accent and on merged,
        // the terminal, 2 × (5 tints + the moved label + 16 diff colours + on-accent on 2 diff
        // fills), 10 syntax groups, 8 avatars (81). Large: text-3 three times, 7 states and 4 git and the cell's
        // edge on the panel and on the frame, the cell's three inks, the hunk, focus, the 6 keys
        // of what is not an agent's (38).
        assert_eq!((count(false), count(true)), (81, 38));
        for pair in &pairs {
            assert!(find(&pair.text).is_some(), "{}", pair.text);
            assert!(pair.on.iter().all(|on| find(on).is_some()), "{:?}", pair.on);
        }
        for (_, text, on) in ACCEPTED {
            assert!(pairs.iter().any(|p| p.text == text && p.on == [on]));
        }
    }
}

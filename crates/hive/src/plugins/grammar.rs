//! A plugin's language highlighting (31.2b, `docs/spike/plugins.md` §5.1): a declarative stream
//! grammar, `grammars/<name>.json`, the shape of CodeMirror's `simple-mode` and of 30.1's own
//! stream modes. Named states, each an ordered list of rules `{match, token, next?, push?,
//! pop?}`, a `start` state, the comment toggle's markers, and the tokens limited to the theme's
//! syntax groups, so a plugin's language follows every theme.
//!
//! The service checks every grammar here, as `hive plugin check` does: its shape and limits, and
//! each pattern parsed by `regex-syntax` and refused when JavaScript (which runs it, as a sticky
//! `uy` regex, in the app's worker) would read it differently, or when it has a shape known to
//! backtrack badly: backreferences, look-around, nested quantifiers (`(a+)+`), a repeated part
//! that can match nothing (`(a*)*`), a repeated alternation whose branches can start alike
//! (`(a|ab)+`, [`ambiguity`]), repetitions of the same characters one after the other (`a*a*`),
//! a pattern that can match nothing at all. Those are the shapes refused, not a promise that the
//! rest is fast: the checks cannot rule out every slow pattern, and the worker's 250 ms watchdog
//! is the guarantee (spike §9.3). A plugin's grammar never replaces a built-in language: a name
//! or a file ending of one is a problem.

mod ambiguity;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use hive_protocol::plugin::{
    BlockComment, GrammarComment, GrammarRule, GrammarToken, PluginGrammar,
};
use regex_syntax::ast::{
    self, Assertion, AssertionKind, Ast, ClassSetBinaryOp, ClassSetItem, GroupKind, HexLiteralKind,
    Literal, LiteralKind, SpecialLiteralKind,
};
use regex_syntax::hir::{self, Hir, HirKind};
use serde::Deserialize;
use serde_json::{Map, Value as Json};

use super::{NAME_LIMIT, clip, quote};

/// The most states of a grammar, rules of a state and bytes of a pattern (spike §5.1).
pub const STATE_LIMIT: usize = 32;
pub const RULE_LIMIT: usize = 64;
pub const PATTERN_LIMIT: usize = 256;
/// The most file names a grammar highlights, and characters of one.
pub const FILES_LIMIT: usize = 32;
pub const FILE_TEXT_LIMIT: usize = 64;
/// The most characters of a state's name and of a comment marker.
pub const STATE_NAME_LIMIT: usize = 32;
pub const MARKER_LIMIT: usize = 8;

/// The keys of a grammar, of a comment and of a rule.
const KEYS: &[&str] = &["$schema", "name", "files", "comment", "states"];
const COMMENT_KEYS: &[&str] = &["line", "block"];
const BLOCK_KEYS: &[&str] = &["open", "close"];
const RULE_KEYS: &[&str] = &["match", "token", "next", "push", "pop"];

/// One of the editor's built-in languages (30.1): `languages.json`, written by the app's tests
/// from its own list (`src/viewer/languages.test.ts`), never by hand.
#[derive(Debug, Default, Deserialize)]
struct Builtin {
    name: String,
    #[serde(default)]
    alias: Vec<String>,
    #[serde(default)]
    extensions: Vec<String>,
}

static BUILTIN: LazyLock<Vec<Builtin>> =
    LazyLock::new(|| serde_json::from_str(include_str!("languages.json")).unwrap_or_default());

/// The built-in language named `name` (or by an alias), ignoring case.
fn builtin_named(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    let named = |b: &&Builtin| {
        b.name.to_lowercase() == name || b.alias.iter().any(|a| a.to_lowercase() == name)
    };
    BUILTIN.iter().find(named).map(|b| b.name.as_str())
}

/// The built-in language of the file ending `ending` (the part after a name's last `.`), as
/// the editor matches it: exactly, case and all.
fn builtin_ending(ending: &str) -> Option<&'static str> {
    let has = |b: &&Builtin| b.extensions.iter().any(|e| e == ending);
    BUILTIN.iter().find(has).map(|b| b.name.as_str())
}

/// The grammar `file` (`grammars/<name>.json`) of the plugin `plugin`, from `bytes`, or every
/// problem with it, each `<file>: <what>`.
pub fn parse(plugin: &str, file: &str, bytes: &[u8]) -> Result<PluginGrammar, Vec<String>> {
    let json: Json = serde_json::from_slice(bytes).map_err(|e| {
        let text = e.to_string();
        let what = text
            .rsplit_once(" at line ")
            .map_or(text.as_str(), |(w, _)| w);
        vec![format!(
            "{file} line {}, column {}: {what}",
            e.line(),
            e.column()
        )]
    })?;
    let Json::Object(top) = json else {
        return Err(vec![format!("{file}: a grammar is a JSON object")]);
    };
    let mut read = Reader {
        file,
        problems: Vec::new(),
    };
    read.unknown("", &top, KEYS);
    let name = read.name(top.get("name"));
    let files = read.files(top.get("files"));
    let comment = top
        .get("comment")
        .map(|value| read.comment(value))
        .unwrap_or_default();
    let states = read.states(top.get("states"));
    if !read.problems.is_empty() {
        return Err(read.problems);
    }
    Ok(PluginGrammar {
        plugin: plugin.to_owned(),
        file: file.to_owned(),
        name,
        files,
        comment,
        states,
    })
}

/// Reads a grammar's values, keeping a problem for each one that is not right.
struct Reader<'a> {
    file: &'a str,
    problems: Vec<String>,
}

impl Reader<'_> {
    fn problem(&mut self, line: String) {
        self.problems.push(format!("{}: {line}", self.file));
    }

    /// A problem for each key of `map` (at `at`) that is not one of `known`.
    fn unknown(&mut self, at: &str, map: &Map<String, Json>, known: &[&str]) {
        for key in map.keys().filter(|key| !known.contains(&key.as_str())) {
            let key = clip(&format!("{at}{key}"));
            self.problem(format!("{key} is not a grammar key"));
        }
    }

    /// `value` as an object, or a problem.
    fn object<'v>(&mut self, at: &str, value: &'v Json) -> Option<&'v Map<String, Json>> {
        let map = value.as_object();
        if map.is_none() {
            self.problem(format!("{at} must be an object (got {})", quote(value)));
        }
        map
    }

    /// `name`: 1 to [`NAME_LIMIT`] characters, never a built-in language's.
    fn name(&mut self, value: Option<&Json>) -> String {
        let Some(value) = value else {
            self.problem("name is missing".into());
            return String::new();
        };
        let Some(name) = value.as_str().and_then(|text| line(text, NAME_LIMIT)) else {
            self.problem(format!(
                "name must be 1 to {NAME_LIMIT} characters, without control characters (got {})",
                quote(value)
            ));
            return String::new();
        };
        if let Some(builtin) = builtin_named(&name) {
            self.problem(format!(
                "{builtin} is built in: a plugin's grammar never replaces a built-in language"
            ));
        }
        name
    }

    /// `files`: 1 to [`FILES_LIMIT`] names, each `*.<ending>` or a whole file name, each once,
    /// none ending as a built-in language's files do.
    fn files(&mut self, value: Option<&Json>) -> Vec<String> {
        let Some(value) = value else {
            self.problem(
                "files is missing: write the file names it highlights, like [\"*.prisma\"]".into(),
            );
            return Vec::new();
        };
        let Some(items) = value
            .as_array()
            .filter(|a| (1..=FILES_LIMIT).contains(&a.len()))
        else {
            self.problem(format!(
                "files must be an array of 1 to {FILES_LIMIT} file names (got {})",
                quote(value)
            ));
            return Vec::new();
        };
        let mut files = Vec::new();
        for (i, value) in items.iter().enumerate() {
            let Some(pattern) = value.as_str().filter(|text| is_file_pattern(text)) else {
                self.problem(format!(
                    "files[{i}] must be *.<ending> or a file name, without / or other *, at most {FILE_TEXT_LIMIT} characters (got {})",
                    quote(value)
                ));
                continue;
            };
            if files.iter().any(|f| f == pattern) {
                self.problem(format!("files: {} is named twice", clip(pattern)));
                continue;
            }
            let ending = pattern.rsplit_once('.').map(|(_, ending)| ending);
            if let Some(builtin) = ending.and_then(builtin_ending) {
                self.problem(format!(
                    "files: {} is {builtin}'s, built in: a plugin's grammar never replaces a built-in language",
                    clip(pattern)
                ));
            }
            files.push(pattern.to_owned());
        }
        files
    }

    /// `comment`: `{line?, block?: {open, close}}`.
    fn comment(&mut self, value: &Json) -> GrammarComment {
        let Some(map) = self.object("comment", value) else {
            return GrammarComment::default();
        };
        self.unknown("comment.", map, COMMENT_KEYS);
        let line = map.get("line").and_then(|v| self.marker("comment.line", v));
        let block = map.get("block").and_then(|value| {
            let map = self.object("comment.block", value)?;
            self.unknown("comment.block.", map, BLOCK_KEYS);
            let mut part = |key: &str| match map.get(key) {
                Some(value) => self.marker(&format!("comment.block.{key}"), value),
                None => {
                    self.problem(format!("comment.block.{key} is missing"));
                    None
                }
            };
            let (open, close) = (part("open"), part("close"));
            Some(BlockComment {
                open: open?,
                close: close?,
            })
        });
        GrammarComment { line, block }
    }

    /// A comment marker: 1 to [`MARKER_LIMIT`] characters, no spaces or control characters.
    fn marker(&mut self, at: &str, value: &Json) -> Option<String> {
        let marker = value.as_str().filter(|text| {
            (1..=MARKER_LIMIT).contains(&text.chars().count())
                && !text.chars().any(|c| c.is_whitespace() || c.is_control())
        });
        if marker.is_none() {
            self.problem(format!(
                "{at} must be 1 to {MARKER_LIMIT} characters, without spaces (got {})",
                quote(value)
            ));
        }
        marker.map(str::to_owned)
    }

    /// `states`: 1 to [`STATE_LIMIT`] named lists of rules, `start` among them.
    fn states(&mut self, value: Option<&Json>) -> BTreeMap<String, Vec<GrammarRule>> {
        let mut states = BTreeMap::new();
        let Some(value) = value else {
            self.problem("states is missing: write at least \"start\"".into());
            return states;
        };
        let Some(map) = self.object("states", value) else {
            return states;
        };
        if map.len() > STATE_LIMIT {
            self.problem(format!(
                "states must hold at most {STATE_LIMIT} states (got {})",
                map.len()
            ));
            return states;
        }
        if !map.contains_key("start") {
            self.problem("states.start is missing: the state every file starts in".into());
        }
        for name in map.keys().filter(|name| !is_state_name(name)) {
            self.problem(format!(
                "states: {} must be 1 to {STATE_NAME_LIMIT} letters, digits, - and _",
                quote(&Json::from(name.as_str()))
            ));
        }
        for (name, value) in map {
            let at = format!("states.{}", clip(name));
            let rules = self.rules(&at, value, map);
            states.insert(name.clone(), rules);
        }
        states
    }

    /// The rules of the state at `at`: at most [`RULE_LIMIT`], each naming only states of `all`.
    fn rules(&mut self, at: &str, value: &Json, all: &Map<String, Json>) -> Vec<GrammarRule> {
        let Some(items) = value.as_array() else {
            self.problem(format!(
                "{at} must be an array of rules (got {})",
                quote(value)
            ));
            return Vec::new();
        };
        if items.len() > RULE_LIMIT {
            self.problem(format!(
                "{at} must hold at most {RULE_LIMIT} rules (got {})",
                items.len()
            ));
            return Vec::new();
        }
        let read = items.iter().enumerate();
        read.filter_map(|(i, value)| self.rule(&format!("{at}[{i}]"), value, all))
            .collect()
    }

    /// One rule: `{match, token, next?, push?, pop?}`, at most one of the last three.
    fn rule(&mut self, at: &str, value: &Json, all: &Map<String, Json>) -> Option<GrammarRule> {
        let map = self.object(at, value)?;
        self.unknown(&format!("{at}."), map, RULE_KEYS);
        let pattern = match map.get("match") {
            Some(Json::String(text)) => match check_pattern(text) {
                Ok(()) => Some(text.clone()),
                Err(why) => {
                    self.problem(format!("{at}.match {why}"));
                    None
                }
            },
            Some(value) => {
                self.problem(format!(
                    "{at}.match must be a regular expression in a string (got {})",
                    quote(value)
                ));
                None
            }
            None => {
                self.problem(format!("{at}.match is missing"));
                None
            }
        };
        let token = self.token(at, map.get("token"));
        let mut state = |key: &str| {
            let value = map.get(key)?;
            let name = value.as_str().filter(|name| all.contains_key(*name));
            if name.is_none() {
                self.problem(format!(
                    "{at}.{key} must name a state of states (got {})",
                    quote(value)
                ));
            }
            name.map(str::to_owned)
        };
        let (next, push) = (state("next"), state("push"));
        let pop = match map.get("pop") {
            None => false,
            Some(Json::Bool(pop)) => *pop,
            Some(value) => {
                self.problem(format!(
                    "{at}.pop must be true or false (got {})",
                    quote(value)
                ));
                false
            }
        };
        let changes = [map.contains_key("next"), map.contains_key("push"), pop];
        if changes.iter().filter(|change| **change).count() > 1 {
            self.problem(format!("{at} may have only one of next, push and pop"));
            return None;
        }
        Some(GrammarRule {
            pattern: pattern?,
            token: token?,
            next,
            push,
            pop,
        })
    }

    /// `token`: one of the theme's syntax groups.
    fn token(&mut self, at: &str, value: Option<&Json>) -> Option<GrammarToken> {
        let found = value.and_then(Json::as_str).and_then(|text| {
            let token = GrammarToken::ALL.iter().find(|(name, _)| *name == text);
            token.map(|(_, token)| *token)
        });
        if found.is_none() {
            let got = value.map_or_else(|| "nothing".to_owned(), quote);
            let names = GrammarToken::ALL.map(|(name, _)| name);
            self.problem(format!(
                "{at}.token must be one of {} (got {got})",
                names.join(", ")
            ));
        }
        found
    }
}

/// `text` trimmed, when it is 1 to `limit` characters without control characters.
fn line(text: &str, limit: usize) -> Option<String> {
    let text = text.trim();
    let fits = (1..=limit).contains(&text.chars().count());
    (fits && !text.chars().any(char::is_control)).then(|| text.to_owned())
}

/// A state's name: 1 to [`STATE_NAME_LIMIT`] ASCII letters, digits, `-` and `_`.
fn is_state_name(name: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'_';
    (1..=STATE_NAME_LIMIT).contains(&name.len()) && name.bytes().all(plain)
}

/// A file name a grammar highlights: `*.<ending>` (the ending not empty) or a whole name, at
/// most [`FILE_TEXT_LIMIT`] characters, without `/`, `\`, spaces at its ends, control
/// characters, or a `*` anywhere else.
pub fn is_file_pattern(text: &str) -> bool {
    let name = text.strip_prefix("*.").unwrap_or(text);
    let fits = (1..=FILE_TEXT_LIMIT).contains(&text.chars().count());
    let bad = |c: char| matches!(c, '/' | '\\' | '*') || c.is_control();
    fits && !name.is_empty() && name.trim() == name && !name.chars().any(bad)
}

/// Whether `pattern` may run as a grammar's rule (spike §5.1); else why not, after "match".
pub fn check_pattern(pattern: &str) -> Result<(), String> {
    if pattern.len() > PATTERN_LIMIT {
        return Err(format!("is longer than {PATTERN_LIMIT} bytes"));
    }
    let parsed = ast::parse::Parser::new()
        .parse(pattern)
        .map_err(|e| match e.kind() {
            ast::ErrorKind::UnsupportedBackreference => {
                "uses a backreference (\\1), which is not allowed".to_owned()
            }
            ast::ErrorKind::UnsupportedLookAround => {
                "uses look-around ((?=…), (?!…), (?<=…), (?<!…)), which is not allowed".to_owned()
            }
            kind => format!("is not a regular expression: {kind}"),
        })?;
    ast::visit(&parsed, Portable { pattern })?;
    // On the pattern as written: the HIR below folds `a|a` into `a`.
    ambiguity::check(pattern, &parsed)?;
    // What the visitor lets through always translates (no flags, no `\p{…}`); were one not to,
    // it would be refused as a pattern that takes nothing.
    let translated = hir::translate::Translator::new().translate(pattern, &parsed);
    let hir = translated.ok();
    let least = hir
        .as_ref()
        .map_or(Some(0), |hir| hir.properties().minimum_len());
    if least == Some(0) {
        return Err("can match an empty text: a rule must take at least one character".to_owned());
    }
    hir.as_ref().map_or(Ok(()), |hir| repetitions(hir, false))
}

/// A repetition inside one that repeats (`(a+)+`), or one of a part that can match nothing
/// (`(a*)*`, `(a?)+`): what backtracks badly. `repeated`: inside a repetition of more than one.
fn repetitions(hir: &Hir, repeated: bool) -> Result<(), String> {
    match hir.kind() {
        HirKind::Repetition(repetition) => {
            if repetition.sub.properties().minimum_len() == Some(0) {
                return Err("repeats a part that can match an empty text, as (a*)* does, which can take very long".to_owned());
            }
            let many = repetition.max.is_none_or(|max| max > 1);
            if repeated && many {
                return Err("nests quantifiers, as (a+)+ does, which can take very long".to_owned());
            }
            repetitions(&repetition.sub, repeated || many)
        }
        HirKind::Capture(capture) => repetitions(&capture.sub, repeated),
        HirKind::Concat(parts) | HirKind::Alternation(parts) => parts
            .iter()
            .try_for_each(|part| repetitions(part, repeated)),
        _ => Ok(()),
    }
}

/// Refuses what JavaScript, with the `u` flag, reads differently from `regex-syntax`, or not at
/// all: flags, named groups, `\A`/`\z`/`\<`-style assertions, `\p{…}` and `[[:alpha:]]`
/// classes, a class inside a class or class operations, and escapes either side lacks.
struct Portable<'p> {
    pattern: &'p str,
}

/// The characters JavaScript's `u` flag lets a `\` escape (its syntax characters and `/`); in a
/// class `-` too.
const ESCAPABLE: &str = "^$\\.*+?()[]{}|/";

impl Portable<'_> {
    /// Why the part of the pattern at `span` is refused.
    fn not(&self, span: &ast::Span, why: &str) -> String {
        let text = self.pattern.get(span.start.offset..span.end.offset);
        format!("uses {}, which {why}", clip(text.unwrap_or_default()))
    }

    fn literal(&self, literal: &Literal, in_class: bool) -> Result<(), String> {
        let escaped = |c: char| ESCAPABLE.contains(c) || (in_class && c == '-');
        let fine = match &literal.kind {
            // A lone `]`, `{` or `}` is an error in JavaScript; so is a `]` first in a class
            // (`[]a]`: JavaScript reads `[]`, then a lone `]`).
            LiteralKind::Verbatim => {
                literal.c != ']' && (in_class || !matches!(literal.c, '{' | '}'))
            }
            LiteralKind::Meta | LiteralKind::Superfluous => escaped(literal.c),
            LiteralKind::HexFixed(kind) => *kind != HexLiteralKind::UnicodeLong,
            LiteralKind::HexBrace(kind) => *kind == HexLiteralKind::UnicodeShort,
            // `\a`, and `\ ` and octal (which need flags, refused before): not JavaScript's.
            LiteralKind::Special(SpecialLiteralKind::Bell | SpecialLiteralKind::Space)
            | LiteralKind::Octal => false,
            LiteralKind::Special(_) => true,
        };
        if fine {
            Ok(())
        } else {
            Err(self.not(
                &literal.span,
                "JavaScript reads differently: escape it with \\, or write it as \\x.. or \\u{..}",
            ))
        }
    }

    fn assertion(&self, assertion: &Assertion) -> Result<(), String> {
        match assertion.kind {
            AssertionKind::StartLine
            | AssertionKind::EndLine
            | AssertionKind::WordBoundary
            | AssertionKind::NotWordBoundary => Ok(()),
            _ => Err(self.not(
                &assertion.span,
                "JavaScript does not have: use ^, $, \\b or \\B",
            )),
        }
    }
}

impl ast::Visitor for Portable<'_> {
    type Output = ();
    type Err = String;

    fn finish(self) -> Result<(), String> {
        Ok(())
    }

    fn visit_pre(&mut self, ast: &Ast) -> Result<(), String> {
        match ast {
            Ast::Flags(flags) => Err(self.not(&flags.span, "JavaScript does not read: no flags")),
            Ast::Group(group) => match &group.kind {
                GroupKind::CaptureIndex(_) => Ok(()),
                GroupKind::NonCapturing(flags) if flags.items.is_empty() => Ok(()),
                GroupKind::NonCapturing(flags) => {
                    Err(self.not(&flags.span, "JavaScript does not read: no flags"))
                }
                GroupKind::CaptureName { name, .. } => Err(self.not(
                    &name.span,
                    "is a group's name: use (…) or (?:…), JavaScript names groups differently",
                )),
            },
            Ast::Literal(literal) => self.literal(literal, false),
            Ast::Assertion(assertion) => self.assertion(assertion),
            Ast::ClassUnicode(class) => Err(self.not(
                &class.span,
                "JavaScript reads differently: use a class like [A-Za-z]",
            )),
            _ => Ok(()),
        }
    }

    fn visit_class_set_item_pre(&mut self, item: &ClassSetItem) -> Result<(), String> {
        match item {
            ClassSetItem::Literal(literal) => self.literal(literal, true),
            ClassSetItem::Range(range) => {
                self.literal(&range.start, true)?;
                self.literal(&range.end, true)
            }
            ClassSetItem::Ascii(class) => Err(self.not(
                &class.span,
                "JavaScript does not have: use a class like [A-Za-z]",
            )),
            ClassSetItem::Unicode(class) => Err(self.not(
                &class.span,
                "JavaScript reads differently: use a class like [A-Za-z]",
            )),
            ClassSetItem::Bracketed(class) => Err(self.not(
                &class.span,
                "is a class inside a class, which JavaScript reads differently: escape the [",
            )),
            _ => Ok(()),
        }
    }

    fn visit_class_set_binary_op_pre(&mut self, op: &ClassSetBinaryOp) -> Result<(), String> {
        Err(self.not(
            &op.span,
            "is a class operation (&&, --, ~~), which JavaScript does not have",
        ))
    }
}

/// The problems of a plugin's grammars together: two of one name, or two for one file name.
pub fn clashes(grammars: &[PluginGrammar]) -> Vec<String> {
    let mut problems = Vec::new();
    let (mut names, mut files) = (BTreeSet::new(), Vec::new());
    for grammar in grammars {
        if !names.insert(grammar.name.to_lowercase()) {
            problems.push(format!(
                "{}: another grammar of this plugin is named {}",
                grammar.file,
                clip(&grammar.name)
            ));
        }
        for pattern in &grammar.files {
            match hidden(pattern, files.iter().copied()) {
                Some(why) => problems.push(format!("{}: {why}", grammar.file)),
                None => files.push((pattern.as_str(), grammar.file.as_str())),
            }
        }
    }
    problems
}

/// Whether every file name `later` matches is matched by `earlier` too, which the editor tries
/// first: the same pattern, a name ending as `*.<ending>` says, or a longer ending.
pub fn hides(earlier: &str, later: &str) -> bool {
    match (earlier.strip_prefix('*'), later.strip_prefix('*')) {
        (Some(ending), Some(longer)) => longer.ends_with(ending),
        (Some(ending), None) => later.len() > ending.len() && later.ends_with(ending),
        (None, None) => earlier == later,
        (None, Some(_)) => false,
    }
}

/// Why the file name pattern `pattern` would never be used: one of `earlier` (each a pattern and
/// whose it is) takes those files first.
pub fn hidden<'a>(
    pattern: &str,
    mut earlier: impl Iterator<Item = (&'a str, &'a str)>,
) -> Option<String> {
    let (first, owner) = earlier.find(|(first, _)| hides(first, pattern))?;
    Some(if first == pattern {
        format!("{} is {owner}'s already", clip(pattern))
    } else {
        format!(
            "{} is never used: {owner}'s {} takes those files first",
            clip(pattern),
            clip(first)
        )
    })
}

#[cfg(test)]
mod tests;

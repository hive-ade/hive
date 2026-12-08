//! A completion's snippet as plain text (31.5: the human, 2026-12-08: no tab stops, each
//! placeholder its default text). LSP's snippet syntax: `$1` and `${1}` tab stops, `${1:text}`
//! placeholders (nested ones too), `${1|one,two|}` choices, `$name`, `${name}`,
//! `${name:default}` and `${name/regex/format/options}` variables, and `\` taking the next `$`,
//! `}` or `\` (in a choice, `,` and `|` too) as it is. A snippet comes from a language server:
//! what is not its syntax is kept as text. A `${` that is not one is read again as text, so an
//! unclosed one may cost a scan to the end: the whole read takes at most [`STEPS`] steps a
//! character (and [`SPARE`] more), and once they are spent, the rest is kept as it is written.

use std::collections::HashSet;

/// The most placeholders inside one another; one placeholder deeper makes the outermost one
/// text.
const NESTING: usize = 16;
/// The most steps a snippet's reading takes, a character: a snippet a server means reads in
/// about one.
pub const STEPS: usize = 8;
/// The steps any snippet may take besides.
pub const SPARE: usize = 64;

/// `snippet` as plain text: each tab stop gone, each placeholder its default text, a choice
/// its first option, a variable its default (none: nothing).
pub fn plain(snippet: &str) -> String {
    flatten(snippet).0
}

/// `snippet` as plain text, and how it was read.
fn flatten(snippet: &str) -> (String, Snippet) {
    let chars: Vec<char> = snippet.chars().collect();
    let mut reader = Snippet {
        budget: chars.len().saturating_mul(STEPS).saturating_add(SPARE),
        chars,
        at: 0,
        steps: 0,
        failed: HashSet::new(),
        too_deep: false,
    };
    let mut out = String::with_capacity(snippet.len());
    // Every loop here takes at least a character a turn, so none turns more than the snippet
    // has characters.
    for _ in 0..=reader.chars.len() {
        reader.read(&mut out, 0);
        if reader.spent() {
            // What is left is kept as written.
            out.extend(reader.chars.get(reader.at..).unwrap_or_default());
            break;
        }
        // A `}` outside any placeholder is text.
        let Some(c) = reader.get(reader.at) else {
            break;
        };
        out.push(c);
        reader.at += 1;
    }
    (out, reader)
}

/// A snippet being read.
struct Snippet {
    chars: Vec<char>,
    at: usize,
    /// The steps taken (a turn of any loop), and the most it may take.
    steps: usize,
    budget: usize,
    /// Where a `${` was found not to be one: text when met again, so no part of the snippet is
    /// tried as a `${…}` twice.
    failed: HashSet<usize>,
    /// A placeholder past [`NESTING`] was met: every placeholder around it stops at once, and
    /// the outermost one is text.
    too_deep: bool,
}

/// Whether `c` may be in a tab stop's number or a variable's name.
fn name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

impl Snippet {
    fn get(&self, at: usize) -> Option<char> {
        self.chars.get(at).copied()
    }

    /// Takes a step; false once the budget is spent, when every loop stops.
    fn step(&mut self) -> bool {
        self.steps += 1;
        !self.spent()
    }

    /// Whether the steps are spent.
    fn spent(&self) -> bool {
        self.steps > self.budget
    }

    /// Passes over the name (or number) at the reader's place.
    fn skip_name(&mut self) {
        let rest = self.chars.get(self.at..).unwrap_or_default();
        self.at += rest.iter().take_while(|&&c| name(c)).count();
    }

    /// Reads into `out` until the end or an unescaped `}` (left there), `depth` placeholders
    /// deep, or the steps are spent.
    fn read(&mut self, out: &mut String, depth: usize) {
        for _ in 0..self.chars.len() {
            let Some(c) = self.get(self.at) else {
                return;
            };
            if self.too_deep || !self.step() {
                return;
            }
            match c {
                '}' => return,
                '\\' if matches!(self.get(self.at + 1), Some('$' | '}' | '\\')) => {
                    out.extend(self.get(self.at + 1));
                    self.at += 2;
                }
                '$' => self.dollar(out, depth),
                _ => {
                    out.push(c);
                    self.at += 1;
                }
            }
        }
    }

    /// Reads the `$` at the reader's place: a tab stop (`$1`), a variable (`$name`), a `${…}`,
    /// or text.
    fn dollar(&mut self, out: &mut String, depth: usize) {
        let start = self.at;
        self.at = start + 1;
        match self.get(start + 1) {
            Some(c) if name(c) => self.skip_name(),
            Some('{') if self.failed.contains(&start) => out.push('$'),
            Some('{') if depth == NESTING => self.too_deep = true,
            Some('{') => {
                self.at = start + 2;
                let mut inner = String::new();
                if self.braced(&mut inner, depth) {
                    out.push_str(&inner);
                } else {
                    // Not a snippet's `${…}` (or too deep, or the steps spent): its `$` is
                    // text, and what follows is read again, every `${` that failed in it as
                    // text.
                    self.failed.insert(start);
                    out.push('$');
                    self.at = start + 1;
                    self.too_deep &= depth > 0;
                }
            }
            _ => out.push('$'),
        }
    }

    /// Reads a `${…}` from just after its `{` into `out`: `${1}`, `${1:default}`,
    /// `${1|one,two|}`, `${name}`, `${name:default}` or `${name/regex/format/}`. False when it
    /// is none of them, or the steps were spent reading it.
    fn braced(&mut self, out: &mut String, depth: usize) -> bool {
        let first = self.at;
        self.skip_name();
        if self.at == first {
            return false;
        }
        let number = self.chars[first..self.at].iter().all(char::is_ascii_digit);
        match self.get(self.at) {
            Some('}') => {
                self.at += 1;
                true
            }
            Some(':') => {
                self.at += 1;
                self.read(out, depth + 1);
                let closed = self.get(self.at) == Some('}') && !self.spent();
                self.at += 1;
                closed
            }
            Some('|') if number => self.choice(out),
            Some('/') if !number => self.transform(),
            _ => false,
        }
    }

    /// Reads a choice from its first `|` into `out`: its first option.
    fn choice(&mut self, out: &mut String) -> bool {
        self.at += 1;
        let mut first = true;
        for _ in 0..self.chars.len() {
            let Some(c) = self.get(self.at) else {
                break;
            };
            if !self.step() {
                break;
            }
            self.at += 1;
            let escaped = c == '\\' && matches!(self.get(self.at), Some(',' | '|' | '\\'));
            if escaped {
                if first {
                    out.extend(self.get(self.at));
                }
                self.at += 1;
            } else if c == ',' {
                first = false;
            } else if c == '|' && self.get(self.at) == Some('}') {
                self.at += 1;
                return true;
            } else if first {
                out.push(c);
            }
        }
        false
    }

    /// Reads a transform (`/regex/format/options}`) from its first `/`: nothing, through its
    /// closing `}`.
    fn transform(&mut self) -> bool {
        let mut slashes = 0;
        for _ in 0..self.chars.len() {
            let Some(c) = self.get(self.at) else {
                break;
            };
            if !self.step() {
                break;
            }
            self.at += 1;
            match c {
                '\\' => self.at += 1,
                '/' => slashes += 1,
                '}' if slashes >= 3 => return true,
                _ => {}
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_stops_go_and_placeholders_leave_their_text() {
        assert_eq!(plain("console.log($1);$0"), "console.log();");
        assert_eq!(
            plain("fn ${1:name}(${2:arg}) {\n\t$0\n}"),
            "fn name(arg) {\n\t\n}"
        );
        assert_eq!(plain("${1:outer ${2:inner} end}"), "outer inner end");
        assert_eq!(plain("${1}x${22}"), "x");
        assert_eq!(plain("${1|one,two,three|}"), "one");
        assert_eq!(plain("${1|a\\,b,c|}"), "a,b");
        assert_eq!(plain("${1|x\\|y\\\\|}"), "x|y\\");
        // A transform ends at a `}` after its three `/`, never an escaped one.
        assert_eq!(plain("${a/b/c/\\}x}y"), "y");
        assert_eq!(plain("${a/b}x"), "${a/b}x");
        // An escape in another option is skipped with it.
        assert_eq!(plain("${1|a,b\\,c\\|d|}"), "a");
        assert_eq!(
            plain("$TM_FILENAME ${TM_SELECTED_TEXT} ${UNKNOWN:fallback}"),
            "  fallback"
        );
        assert_eq!(plain("${TM_FILENAME/(.*)\\..+$/$1/}.rs"), ".rs");
        assert_eq!(plain("${TM_FILENAME/a\\/b/c/g}!"), "!");
    }

    #[test]
    fn escapes_and_what_is_not_snippet_syntax_stay_text() {
        assert_eq!(plain("\\$1 \\} \\\\ \\n"), "$1 } \\ \\n");
        assert_eq!(plain("${1:a\\}b}"), "a}b");
        assert_eq!(
            plain("cost: $ 5, ${ x }, ${}, $"),
            "cost: $ 5, ${ x }, ${}, $"
        );
        assert_eq!(plain("{ a: 1 }"), "{ a: 1 }");
        assert_eq!(plain("${1"), "${1");
        assert_eq!(plain("${1:unclosed"), "${1:unclosed");
        assert_eq!(plain("${1|a,b"), "${1|a,b");
        assert_eq!(plain("${1|a,b|x}"), "${1|a,b|x}");
        assert_eq!(plain("${x|a|}"), "${x|a|}");
        assert_eq!(plain("${1/a/b/}"), "${1/a/b/}");
        assert_eq!(plain("${name/a/b"), "${name/a/b");
        assert_eq!(plain("${1:${2:${3:deep"), "${1:${2:${3:deep");
        assert_eq!(plain("}}"), "}}");
        assert_eq!(plain("${1:é} €$9"), "é €");
    }

    #[test]
    fn placeholders_past_the_deepest_are_text() {
        let deep = |n: usize| format!("{}x{}", "${1:".repeat(n), "}".repeat(n));
        assert_eq!(plain(&deep(NESTING)), "x");
        // One deeper: the outer ones are text, the innermost a placeholder.
        let past = plain(&deep(NESTING + 1));
        let outer = format!("{}x{}", "${1:".repeat(NESTING), "}".repeat(NESTING));
        assert_eq!(past, outer);
        // A deep one after a closed one leaves it read.
        let after = plain(&format!("${{1:a}}{}", deep(NESTING + 1)));
        assert_eq!(after, format!("a{outer}"));
    }

    #[test]
    fn every_short_snippet_reads_shorter_and_escaped_text_reads_back() {
        const ALPHABET: [char; 9] = ['$', '{', '}', '\\', '1', ':', '|', ',', 'a'];
        let mut seen = 0;
        // Every text of up to 5 of these characters: 66,430 of them.
        for len in 0..=5u32 {
            for mut n in 0..9usize.pow(len) {
                let mut s = String::new();
                for _ in 0..len {
                    s.push(ALPHABET[n % 9]);
                    n /= 9;
                }
                assert!(plain(&s).chars().count() <= s.chars().count(), "{s:?}");
                let escaped: String = (s.chars())
                    .flat_map(|c| match c {
                        '$' | '}' | '\\' => vec!['\\', c],
                        _ => vec![c],
                    })
                    .collect();
                assert_eq!(plain(&escaped), s, "{escaped:?}");
                seen += 1;
            }
        }
        assert_eq!(seen, 66_430);
    }

    #[test]
    fn a_long_snippet_that_never_closes_is_read_at_once() {
        let nasty = "${1:".repeat(20_000);
        let start = std::time::Instant::now();
        assert_eq!(plain(&nasty), nasty);
        assert!(start.elapsed() < std::time::Duration::from_secs(2));
    }

    /// The most steps a reading may show: its budget, and one more a loop it stops.
    fn most(reader: &Snippet) -> usize {
        reader.budget + NESTING + 2
    }

    #[test]
    fn unclosed_choices_and_transforms_stop_at_their_budget_the_rest_as_written() {
        // The code review's: each unclosed `${` scanned to the end, 21 s for 201 items.
        let mixed: String = (0..512)
            .map(|i| if i % 2 == 0 { "${1|" } else { "${a/" })
            .collect();
        for nasty in ["${1|".repeat(1024), "${a/".repeat(1024), mixed] {
            let start = std::time::Instant::now();
            let (out, reader) = flatten(&nasty);
            assert_eq!(out, nasty);
            assert!(reader.spent(), "{}", &nasty[..8]);
            assert!(reader.steps <= most(&reader), "{}", reader.steps);
            assert_eq!(reader.budget, nasty.chars().count() * STEPS + SPARE);
            assert!(start.elapsed() < std::time::Duration::from_millis(500));
        }
        // What was read before the budget ran out stays read; the rest is as written.
        let later = format!("${{1:a}} {}", "${1|".repeat(1024));
        let (out, reader) = flatten(&later);
        assert!(reader.spent());
        assert_eq!(out, format!("a {}", "${1|".repeat(1024)));
        // A placeholder whose reading spent the budget is not one.
        let inside = format!("${{1:{}x}}", "${1|".repeat(1024));
        let (out, reader) = flatten(&inside);
        assert!(reader.spent());
        assert_eq!(out, inside);
    }

    #[test]
    fn the_budget_is_spent_past_its_last_step() {
        let (_, mut reader) = flatten("abc");
        reader.steps = reader.budget;
        assert!(!reader.spent());
        assert!(!reader.step());
        assert!(reader.spent());
    }

    #[test]
    fn a_snippet_a_server_means_reads_in_about_a_step_a_character() {
        for snippet in [
            "fn ${1:name}(${2:arg}) {\n\t$0\n}",
            "${1|one,two|} ${TM_FILENAME/(.*)/$1/} \\$x",
            "plain text, no snippet at all",
        ] {
            let (_, reader) = flatten(snippet);
            assert!(!reader.spent());
            assert!(
                reader.steps <= snippet.chars().count(),
                "{snippet}: {}",
                reader.steps
            );
            assert!(reader.steps > 0);
        }
        assert_eq!(flatten("").1.steps, 0);
    }
}

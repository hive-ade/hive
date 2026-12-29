//! The file patterns a language server registers (LSP's `Pattern`): `*` any text in a name, `?`
//! one character of it, `**` as a whole folder any folders or none, `{a,b}` either one, `[a-z]`
//! and `[!a-z]` one character of a range or outside it. Everything else is itself. They come from
//! the server, so what they make is bounded ([`ALTERNATIVES`]) and matching never tries a place
//! twice for the same `*`: its steps are at most the pattern's length times the path's.

/// The most patterns one with braces may stand for.
const ALTERNATIVES: usize = 1024;

/// A pattern read once: the paths it takes, one list of names for each choice of its braces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glob(Vec<Vec<Name>>);

/// One name of a path.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Name {
    /// `**`: any folders, or none.
    Folders,
    Like(Vec<Token>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Char(char),
    /// `?`
    One,
    /// `*`
    Many,
    /// `[…]`: one character of these ranges, or (`[!…]`) of none.
    Set {
        not: bool,
        ranges: Vec<(char, char)>,
    },
}

impl Glob {
    /// Reads `pattern`; `None` when its braces stand for more than [`ALTERNATIVES`] patterns.
    pub fn read(pattern: &str) -> Option<Self> {
        let patterns = expand(pattern)?;
        let names = |pattern: String| {
            let names = pattern.split('/').filter(|n| !n.is_empty());
            names.map(name).collect()
        };
        Some(Self(patterns.into_iter().map(names).collect()))
    }

    /// What it keeps in memory, in tokens.
    pub fn size(&self) -> usize {
        let size = |name: &Name| match name {
            Name::Folders => 1,
            Name::Like(tokens) => 1 + tokens.len(),
        };
        self.0
            .iter()
            .map(|p| p.iter().map(size).sum::<usize>())
            .sum()
    }

    /// Whether it takes the path of these names.
    pub fn takes(&self, path: &[Vec<char>]) -> bool {
        let like =
            |tokens: &[Token], text: &[char]| wild(tokens, text, &|t| *t == Token::Many, &is);
        let one = |name: &Name, text: &Vec<char>| matches!(name, Name::Like(t) if like(t, text));
        (self.0.iter()).any(|names| wild(names, path, &|n| *n == Name::Folders, &one))
    }
}

/// Every choice of `pattern`'s braces; an open one never closed is itself.
fn expand(pattern: &str) -> Option<Vec<String>> {
    let (mut waiting, mut done) = (vec![pattern.to_owned()], Vec::new());
    // Each turn takes one, and at most `ALTERNATIVES` are ever made.
    let mut made = 1;
    while let Some(pattern) = waiting.pop() {
        let Some((before, choices, after)) = braces(&pattern) else {
            done.push(pattern);
            continue;
        };
        made += choices.len();
        if made > ALTERNATIVES {
            return None;
        }
        waiting.extend((choices.iter()).map(|choice| format!("{before}{choice}{after}")));
    }
    Some(done)
}

/// The first closed `{a,b}` of `pattern`: what is before it, its choices, and what is after it.
fn braces(pattern: &str) -> Option<(&str, Vec<&str>, &str)> {
    pattern.match_indices('{').find_map(|(open, _)| {
        let inside = &pattern[open + 1..];
        let (mut depth, mut from, mut choices) = (0_usize, 0, Vec::new());
        for (at, c) in inside.char_indices() {
            match c {
                '{' => depth += 1,
                '}' if depth > 0 => depth -= 1,
                ',' if depth == 0 => {
                    choices.push(&inside[from..at]);
                    from = at + 1;
                }
                '}' => {
                    choices.push(&inside[from..at]);
                    return Some((&pattern[..open], choices, &inside[at + 1..]));
                }
                _ => {}
            }
        }
        None
    })
}

/// One name of a pattern without braces.
fn name(name: &str) -> Name {
    if name == "**" {
        return Name::Folders;
    }
    let mut tokens = Vec::new();
    let mut rest = name.chars();
    while let Some(c) = rest.next() {
        tokens.push(match c {
            '?' => Token::One,
            '*' => Token::Many,
            '[' => match set(rest.as_str()) {
                Some((set, after)) => {
                    rest = after.chars();
                    set
                }
                None => Token::Char('['),
            },
            c => Token::Char(c),
        });
    }
    Name::Like(tokens)
}

/// The set `text` begins with, after its `[`, and what follows its `]`; `None` when it is not
/// closed.
fn set(text: &str) -> Option<(Token, &str)> {
    let (inside, after) = text.split_once(']')?;
    let not = inside.starts_with(['!', '^']);
    let inside: Vec<char> = inside.chars().skip(usize::from(not)).collect();
    let mut ranges = Vec::new();
    let mut at = 0;
    while let Some(&from) = inside.get(at) {
        match inside.get(at + 1..at + 3) {
            Some(&['-', to]) => {
                ranges.push((from, to));
                at += 3;
            }
            _ => {
                ranges.push((from, from));
                at += 1;
            }
        }
    }
    Some((Token::Set { not, ranges }, after))
}

/// Whether `token` takes the character `c`.
fn is(token: &Token, c: &char) -> bool {
    match token {
        Token::Char(own) => own == c,
        Token::One | Token::Many => true,
        Token::Set { not, ranges } => {
            ranges.iter().any(|(from, to)| (from..=to).contains(&c)) != *not
        }
    }
}

/// Whether `pattern` takes the whole of `text`: `many` says which of its parts take any number
/// of `text`'s, `one` whether another takes one. Only the last `many` met is ever tried again, one
/// further each time, which is enough: an earlier one that took more would only leave less.
fn wild<P, T>(
    pattern: &[P],
    text: &[T],
    many: &dyn Fn(&P) -> bool,
    one: &dyn Fn(&P, &T) -> bool,
) -> bool {
    let (mut at, mut from) = (0, 0);
    let mut last = None;
    // `None`: not known yet.
    let mut step = || {
        let part = pattern.get(at);
        let Some(next) = text.get(from) else {
            return Some(pattern[at..].iter().all(many));
        };
        if part.is_some_and(many) {
            at += 1;
            last = Some((at, from));
        } else if part.is_some_and(|part| one(part, next)) {
            (at, from) = (at + 1, from + 1);
        } else if let Some((after, took)) = last {
            (at, from) = (after, took + 1);
            last = Some((after, took + 1));
        } else {
            return Some(false);
        }
        None
    };
    let most = (pattern.len() + 1) * (text.len() + 1);
    (0..=most).find_map(|_| step()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn takes(pattern: &str, path: &str) -> bool {
        let names: Vec<Vec<char>> = path.split('/').map(|n| n.chars().collect()).collect();
        Glob::read(pattern).unwrap().takes(&names)
    }

    #[test]
    fn a_pattern_takes_what_lsp_says_it_does() {
        for (pattern, path, wanted) in [
            ("**/*.ts", "a.ts", true),
            ("**/*.ts", "src/deep/a.ts", true),
            ("**/*.ts", "src/a.tsx", false),
            ("*.ts", "a.ts", true),
            ("*.ts", "src/a.ts", false),
            ("src/**", "src/a/b", true),
            ("src/**/a.ts", "src/a.ts", true),
            ("src/**/a.ts", "src/x/y/a.ts", true),
            ("src/**/a.ts", "lib/a.ts", false),
            ("**/a/**/b", "a/x/a/y/b", true),
            ("**/a/**/b", "x/b", false),
            ("**/*.{ts,js}", "x/a.js", true),
            ("**/*.{ts,js}", "x/a.rs", false),
            ("{**/*.ts,lib/{a,b}.js}", "lib/b.js", true),
            ("{**/*.ts,lib/{a,b}.js}", "lib/c.js", false),
            ("**/{tsconfig.json,package.json}", "package.json", true),
            ("example.[0-9]", "example.7", true),
            ("example.[0-9]", "example.x", false),
            ("example.[!0-9]", "example.x", true),
            ("example.[!0-9]", "example.7", false),
            ("[a-c-]", "-", true),
            ("[a-c-]", "b", true),
            ("[a-c-]", "d", false),
            ("a?c", "abc", true),
            ("a?c", "ac", false),
            // `**` beside other text is a `*`.
            ("**.ts", "a.ts", true),
            ("**.ts", "x/a.ts", false),
            ("a*b*c", "aXbXbc", true),
            ("a*b*c", "aXbXb", false),
            // Not closed: themselves.
            ("a{b", "a{b", true),
            ("a{b,{c,d}", "a{b,c", true),
            ("a[b", "a[b", true),
            ("/x//y", "x/y", true),
            ("é*", "éa", true),
            ("", "a", false),
        ] {
            assert_eq!(takes(pattern, path), wanted, "{pattern} {path}");
        }
        // Nothing of a pattern left is enough only for `**`.
        assert!(!takes("a/b", "a"));
        assert!(takes("a/**", "a"));
    }

    #[test]
    fn a_pattern_that_stands_for_too_many_is_refused() {
        let choices = |n: usize| format!("{{{}}}", vec!["a"; n].join(","));
        let most = Glob::read(&choices(ALTERNATIVES - 1)).unwrap();
        assert_eq!(most.size(), 2 * (ALTERNATIVES - 1));
        assert_eq!(Glob::read(&choices(ALTERNATIVES)), None);
        assert_eq!(Glob::read(&"{a,b}".repeat(20)), None);
        assert_eq!(Glob::read("**/ab").unwrap().size(), 4);
    }

    #[test]
    fn matching_takes_no_time_to_speak_of_whatever_the_pattern() {
        let pattern = format!("{}b", "*a".repeat(500));
        let start = std::time::Instant::now();
        assert!(!takes(&pattern, &"a".repeat(4000)));
        assert!(!takes(
            &format!("{}x", "**/a/".repeat(500)),
            &"a/".repeat(1500)
        ));
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }
}

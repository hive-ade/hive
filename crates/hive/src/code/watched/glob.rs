//! The file patterns a language server registers (LSP's `Pattern`): `*` any text in a name, `?`
//! one character of it, `**` as a whole folder any folders or none, `{a,b}` either one, `[a-z]`
//! and `[!a-z]` one character of a range or outside it. Everything else is itself. They come from
//! the server, so reading one stops as soon as it has made more than it may ([`Room`]), and
//! matching never tries a place twice for the same `*` and counts its steps ([`Steps`]).

use std::cell::Cell;

/// The most patterns one with braces may stand for.
const ALTERNATIVES: usize = 1024;

/// What reading patterns may still make: spent as it is made, so one that would make too much is
/// refused before it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Room {
    /// Of what is kept, in [`Glob::size`]'s units.
    pub kept: usize,
    /// Of text written while braces are replaced by their choices, in bytes.
    pub text: usize,
}

/// Takes `some` from `left`; `None`, and nothing is left, when there is less.
pub fn spend(left: &mut usize, some: usize) -> Option<()> {
    let rest = left.checked_sub(some);
    *left = rest.unwrap_or_default();
    rest.map(drop)
}

/// The steps matching may still take. Once none is left, every pattern takes every path: a server
/// told of a file it did not ask for looks at it once more, one not told goes on being wrong.
#[derive(Debug)]
pub struct Steps(Cell<u64>);

impl Steps {
    pub fn new(most: u64) -> Self {
        Self(Cell::new(most))
    }

    pub fn take(&self, some: usize) {
        self.0.set(self.0.get().saturating_sub(some as u64));
    }

    pub fn none(&self) -> bool {
        self.0.get() == 0
    }
}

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

impl Token {
    /// What it keeps in memory, and what trying it takes: one, and one for each range.
    fn size(&self) -> usize {
        match self {
            Self::Set { ranges, .. } => 1 + ranges.len(),
            _ => 1,
        }
    }
}

impl Glob {
    /// Reads `pattern`; `None` when its braces stand for more than [`ALTERNATIVES`] patterns, or it
    /// takes more than `room` has.
    pub fn read(pattern: &str, room: &mut Room) -> Option<Self> {
        let mut patterns = Vec::new();
        for pattern in expand(pattern, &mut room.text)? {
            let names = pattern.split('/').filter(|n| !n.is_empty());
            let names: Vec<Name> = names.map(name).collect();
            spend(&mut room.kept, size(&names))?;
            patterns.push(names);
        }
        Some(Self(patterns))
    }

    /// What it keeps in memory, in tokens, ranges and names.
    pub fn size(&self) -> usize {
        self.0.iter().map(|names| size(names)).sum()
    }

    /// Whether it takes the path of these names, or no step is left to say so.
    pub fn takes(&self, path: &[&[char]], steps: &Steps) -> bool {
        let one = |token: &Token, c: &char| {
            steps.take(token.size());
            is(token, c)
        };
        let within = |tokens: &[Token], text: &[char]| {
            wild(tokens, text, &|t| *t == Token::Many, &one, steps)
        };
        let like = |name: &Name, text: &&[char]| matches!(name, Name::Like(tokens) if within(tokens, text));
        let takes = |names: &Vec<Name>| wild(names, path, &|n| *n == Name::Folders, &like, steps);
        self.0.iter().any(takes) || steps.none()
    }
}

/// What the names of one choice keep in memory: one for each, and its tokens.
fn size(names: &[Name]) -> usize {
    let size = |name: &Name| match name {
        Name::Folders => 1,
        Name::Like(tokens) => 1 + tokens.iter().map(Token::size).sum::<usize>(),
    };
    1 + names.iter().map(size).sum::<usize>()
}

/// Every choice of `pattern`'s braces; an open one never closed is itself. `None` past
/// [`ALTERNATIVES`], or past the bytes of text `room` has.
fn expand(pattern: &str, room: &mut usize) -> Option<Vec<String>> {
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
        for choice in choices {
            spend(room, before.len() + choice.len() + after.len())?;
            waiting.push(format!("{before}{choice}{after}"));
        }
    }
    Some(done)
}

/// The first closed `{a,b}` of `pattern`: what is before it, its choices, and what is after it.
/// Read once from end to end, whatever is open.
fn braces(pattern: &str) -> Option<(&str, Vec<&str>, &str)> {
    let (mut opened, mut first) = (Vec::new(), None);
    for (at, c) in pattern.char_indices() {
        match c {
            '{' => opened.push(at),
            '}' => {
                let pair = opened.pop().map(|open| (open, at));
                first = [first, pair].into_iter().flatten().min();
            }
            _ => {}
        }
    }
    let (open, close) = first?;
    let mut depth = 0;
    let choices = pattern[open + 1..close].split(|c| {
        // Whatever is open in here is closed in here.
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        c == ',' && depth == 0
    });
    let choices = choices.collect();
    Some((&pattern[..open], choices, &pattern[close + 1..]))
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
    let (mut ranges, mut rest) = (Vec::new(), inside.as_slice());
    while let [from, next @ ..] = rest {
        let to;
        (to, rest) = match next {
            ['-', to, next @ ..] => (to, next),
            _ => (from, next),
        };
        ranges.push((*from, *to));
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
/// further each time, which is enough: an earlier one that took more would only leave less. False
/// once no step is left.
fn wild<P, T>(
    pattern: &[P],
    text: &[T],
    many: &dyn Fn(&P) -> bool,
    one: &dyn Fn(&P, &T) -> bool,
    steps: &Steps,
) -> bool {
    let (mut at, mut from) = (0, 0);
    let mut last = None;
    // `None`: not known yet.
    let mut step = || {
        steps.take(1);
        if steps.none() {
            return Some(false);
        }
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

    const ROOM: Room = Room {
        kept: 65_536,
        text: 65_536,
    };

    fn read(pattern: &str) -> Option<Glob> {
        Glob::read(pattern, &mut ROOM.clone())
    }

    fn takes(pattern: &str, path: &str) -> bool {
        steps(pattern, path, u64::MAX).0
    }

    /// Whether `pattern` takes `path` within `most` steps, and those left.
    fn steps(pattern: &str, path: &str, most: u64) -> (bool, u64) {
        let names: Vec<Vec<char>> = path.split('/').map(|n| n.chars().collect()).collect();
        let names: Vec<&[char]> = names.iter().map(Vec::as_slice).collect();
        let steps = Steps::new(most);
        (read(pattern).unwrap().takes(&names, &steps), steps.0.get())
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
        let most = read(&choices(ALTERNATIVES - 1)).unwrap();
        assert_eq!(most.size(), 3 * (ALTERNATIVES - 1));
        assert_eq!(read(&choices(ALTERNATIVES)), None);
        assert_eq!(read(&"{a,b}".repeat(20)), None);
        // The pattern, `**`, the name and its two characters; a set and its two ranges.
        assert_eq!(read("**/ab").unwrap().size(), 5);
        assert_eq!(read("[a-z0]").unwrap().size(), 5);
    }

    #[test]
    fn reading_stops_when_its_room_is_spent() {
        // Each choice is a text as long as the rest: 512 of 4,000 bytes.
        let many = format!("{}{}", "{,}".repeat(9), "a".repeat(4000));
        let mut room = ROOM;
        assert_eq!(Glob::read(&many, &mut room), None);
        assert_eq!(room, Room { text: 0, ..ROOM });
        // Exactly what it makes: two texts of 3 bytes, and for each the pattern, a name and three
        // characters.
        let of = |kept: usize, text: usize| {
            let mut room = Room { kept, text };
            (Glob::read("{a,b}cd", &mut room).is_some(), room)
        };
        let none = Room { kept: 0, text: 0 };
        assert_eq!(of(10, 6), (true, none));
        assert!(!of(10, 5).0 && !of(9, 6).0);
        assert_eq!(of(11, 8), (true, Room { kept: 1, text: 2 }));
    }

    /// Nine choices of nothing before 4,000 open braces took 2 s, each brace looked for its end.
    #[test]
    fn open_braces_are_read_in_one_go() {
        let open = format!("{}{}", "{,}".repeat(4), "{".repeat(4000));
        let start = std::time::Instant::now();
        for _ in 0..20 {
            let glob = Glob::read(
                &open,
                &mut Room {
                    kept: usize::MAX,
                    text: usize::MAX,
                },
            );
            assert_eq!(glob.unwrap().0.len(), 16);
        }
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
        let nested = format!("{}a,b{}", "{".repeat(100), "}".repeat(100));
        assert!(takes(&nested, "b") && !takes(&nested, "c"));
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

    #[test]
    fn past_its_steps_a_pattern_takes_everything() {
        // One for the name, one a character and one for each character tried, then the ends.
        let (took, left) = steps("abc", "abc", 100);
        let used = 100 - left;
        assert!(took && used == 9, "{used}");
        assert_eq!(steps("abc", "abx", used), (false, 2));
        assert_eq!(steps("abc", "xbc", 3), (true, 0));
        // Each range of a set is one more.
        let sets = |set: &str| 100 - steps(set, "z", 100).1;
        assert_eq!(sets("[a-bd-f]") - sets("a"), 2);
        // Its ranges alone may spend them.
        let most = format!("[{}]*", "a".repeat(200));
        assert_eq!(steps(&most, "b", 100), (true, 0));
    }
}

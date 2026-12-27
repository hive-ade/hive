//! The file patterns of the user's alert rules (37.9): `*` (any text in a name), `?` (one
//! character of a name) and `**` as a whole folder (any folders, or none). Everything else is
//! itself; letters of A to Z match in both cases, as macOS's disks do. A pattern that is a folder
//! of the path is all that is in it, as in a `.gitignore`.
//!
//! A path is compared as text, never looked up on the disk: `.` and `..` are taken out of it
//! first, and a link is not followed. Matching takes time in proportion to the pattern's length
//! times the path's, whatever they hold: every position the pattern may have reached is followed
//! at once, so nothing is ever tried twice.

use std::path::Path;

/// Longest path compared, in bytes: no system opens a longer one.
const MAX_PATH: usize = 4096;

/// A pattern read once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glob {
    of: Of,
    tokens: Vec<Token>,
}

/// What a pattern is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Of {
    /// The name of a file, or of a folder it is in, wherever that is: a pattern with no `/`
    /// but at its end.
    Name,
    /// A path inside one of the agent's folders.
    Inside,
    /// A whole path: a pattern that begins with `/` or `~/`.
    Whole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Char(char),
    /// `?`
    One,
    /// `*`
    Many,
    /// `**/`: any whole folders, or none.
    Folders,
}

impl Glob {
    /// Reads `pattern`; `home` is what its `~/` stands for. A pattern that could match nothing is
    /// refused, saying why.
    pub fn read(pattern: &str, home: Option<&Path>) -> Result<Self, &'static str> {
        let at_home = pattern.strip_prefix("~/");
        // A `/` at the end says it is a folder, not where it is.
        let of = match pattern.trim_end_matches('/') {
            _ if at_home.is_some() || pattern.starts_with('/') => Of::Whole,
            pattern if pattern.contains('/') => Of::Inside,
            _ => Of::Name,
        };
        let mut names: Vec<&str> = (at_home.unwrap_or(pattern).split('/'))
            .filter(|name| !matches!(*name, "" | "."))
            .collect();
        if names.contains(&"..") {
            return Err("must not hold `..`");
        }
        if names.is_empty() {
            return Err("names no file");
        }
        // Something in that folder: never a file of its name.
        if pattern.ends_with('/') {
            names.push("*");
        }
        let mut tokens = Vec::new();
        match of {
            Of::Name => tokens.push(Token::Folders),
            Of::Inside => {}
            Of::Whole => {
                let home = at_home.and(home).and_then(Path::to_str).unwrap_or("");
                tokens.extend(home.trim_end_matches('/').chars().map(Token::Char));
                tokens.push(Token::Char('/'));
            }
        }
        let last = names.len() - 1;
        for (i, name) in names.into_iter().enumerate() {
            match (name, i == last) {
                ("**", false) => tokens.push(Token::Folders),
                (_, true) => tokens.extend(name.chars().map(token)),
                (_, false) => {
                    tokens.extend(name.chars().map(token));
                    tokens.push(Token::Char('/'));
                }
            }
        }
        Ok(Self { of, tokens })
    }

    /// Whether `path` (as [`plain`] gives it), or a folder it is in, matches; `folders` are the
    /// agent's, its subagent's first: a pattern with a `/` inside is read from them, and a name is
    /// not looked for in what they are in.
    pub fn matches(&self, path: &str, folders: &[String]) -> bool {
        let is = |text: &str| matches(&self.tokens, text);
        let mut inside = (folders.iter())
            .filter_map(|folder| path.strip_prefix(folder.trim_end_matches('/')))
            .filter_map(|inside| inside.strip_prefix('/'));
        match self.of {
            Of::Whole => is(path),
            Of::Name => is(inside.next().unwrap_or(path)),
            Of::Inside => inside.any(is),
        }
    }
}

fn token(c: char) -> Token {
    match c {
        '?' => Token::One,
        '*' => Token::Many,
        c => Token::Char(c),
    }
}

/// The path `path`, from `cwd` when it is relative, without `.`, `..` and empty names. `None` when
/// it is longer than any path that opens.
pub fn plain(path: &str, cwd: Option<&str>) -> Option<String> {
    let cwd = cwd.filter(|_| !path.starts_with('/')).unwrap_or("");
    if cwd.len() + path.len() > MAX_PATH {
        return None;
    }
    let mut names = Vec::new();
    for name in cwd.split('/').chain(path.split('/')) {
        match name {
            "" | "." => {}
            ".." => drop(names.pop()),
            name => names.push(name),
        }
    }
    Some(format!("/{}", names.join("/")))
}

/// Whether `tokens` match the whole of `text`, or a folder it is in: for each token, the places in
/// `text` it may end at, from those the one before it may.
fn matches(tokens: &[Token], text: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    let mut from = vec![false; text.len() + 1];
    from[0] = true;
    for token in tokens {
        // Zero characters: where the token before ended.
        let mut to = match token {
            Token::Many | Token::Folders => from.clone(),
            Token::Char(_) | Token::One => vec![false; from.len()],
        };
        let mut inside = false;
        for (i, &c) in text.iter().enumerate() {
            inside |= from[i];
            to[i + 1] |= match token {
                Token::Char(wanted) => from[i] && c.eq_ignore_ascii_case(wanted),
                Token::One => from[i] && c != '/',
                Token::Many => to[i] && c != '/',
                Token::Folders => inside && c == '/',
            };
        }
        from = to;
    }
    let folder = |(i, &c): (usize, &char)| c == '/' && from[i];
    from[text.len()] || text.iter().enumerate().any(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOLDERS: [&str; 2] = ["/repo", "/work/tree/"];

    /// Whether `pattern` matches `path`, for an agent of [`FOLDERS`] and the home `/Users/me`.
    fn hits(pattern: &str, path: &str) -> bool {
        let glob = Glob::read(pattern, Some(Path::new("/Users/me/"))).unwrap();
        glob.matches(
            &plain(path, Some("/repo/src")).unwrap(),
            &FOLDERS.map(String::from),
        )
    }

    #[test]
    fn a_pattern_with_no_slash_is_a_files_name_anywhere() {
        for path in [
            "/repo/.env",
            "/repo/a/b/.env",
            "/etc/.env",
            ".env",
            "/repo/.ENV",
        ] {
            assert!(hits(".env", path), "{path}");
        }
        for path in ["/repo/.env.local", "/repo/x.env"] {
            assert!(!hits(".env", path), "{path}");
        }
        assert!(hits(".env*", "/repo/.env.local"));
        assert!(hits("*.p?m", "/repo/keys/a.pem"));
        assert!(!hits("*.p?m", "/repo/keys/a.pm"));
        assert!(hits("**", "/etc/hosts"));
    }

    #[test]
    fn a_pattern_with_a_slash_inside_is_read_from_the_agents_folders() {
        for path in ["/repo/infra/a.tf", "/work/tree/infra/a.tf", "../infra/a.tf"] {
            assert!(hits("infra/*.tf", path), "{path}");
        }
        for path in [
            "/repo/infra/x/a.tf",
            "/repo/a/infra/a.tf",
            "/infra/a.tf",
            "/repository/infra/a.tf",
            "/etc/infra/a.tf",
        ] {
            assert!(!hits("infra/*.tf", path), "{path}");
        }
        assert!(hits("./.env", "/repo/.env"));
        assert!(!hits("./.env", "/repo/a/.env"));
        // A folder's prefix is whole names only.
        assert!(!hits("sitory/x", "/repository/x"));
    }

    #[test]
    fn two_stars_are_any_folders_or_none() {
        for path in [
            "/repo/secrets/a",
            "/repo/x/secrets/a",
            "/repo/x/y/secrets/a",
        ] {
            assert!(hits("**/secrets/*", path), "{path}");
        }
        assert!(!hits("**/secrets/*", "/repo/my-secrets/a"));
        assert!(hits("a/**/z", "/repo/a/z"));
        assert!(hits("a/**/z", "/repo/a/b/c/z"));
        assert!(!hits("a/**/z", "/repo/a/bz"));
        assert!(!hits("a/**/z", "/repo/az"));
        // A folder is all that is in it, however deep.
        for pattern in ["secrets/", "secrets/**", "./secrets/"] {
            assert!(hits(pattern, "/repo/secrets/a/b"), "{pattern}");
            assert!(!hits(pattern, "/repo/secrets.txt"), "{pattern}");
            assert!(!hits(pattern, "/repo/secrets"), "{pattern}");
        }
        // Its `/` at the end does not say where: in any folder, as with none.
        assert!(hits("secrets/", "/repo/x/secrets/a"));
        assert!(!hits("secrets/", "/repo/x/my-secrets/a"));
        for pattern in ["secrets/**", "./secrets/"] {
            assert!(!hits(pattern, "/repo/x/secrets/a"), "{pattern}");
        }
        // Not a whole folder: two of the same star.
        assert!(hits("a**.rs", "/repo/abc.rs"));
        assert!(!hits("x/a**.rs", "/repo/x/ab/c.rs"));
    }

    #[test]
    fn a_folder_is_all_that_is_in_it() {
        for (pattern, path) in [
            ("~/.ssh", "/Users/me/.ssh/id_rsa"),
            ("~/.ssh", "/Users/me/.ssh"),
            ("/etc/ssl", "/etc/ssl/private/a.key"),
            ("infra", "/repo/x/infra/prod/a.tf"),
            ("infra/pr*", "/repo/infra/prod/x/a.tf"),
            (".ssh", "/Users/me/.ssh/id_rsa"),
            (".ssh/", "/Users/me/.ssh/id_rsa"),
        ] {
            assert!(hits(pattern, path), "{pattern} {path}");
        }
        for (pattern, path) in [
            ("~/.ssh", "/Users/me/.sshd/a"),
            ("/etc/ssl", "/etc/ssl.conf"),
            ("infra/pr*", "/repo/infra/dev/prod"),
            // A `/` at the end is never a file.
            ("~/.ssh/", "/Users/me/.ssh"),
            // What the agent's own folder is in is not looked at.
            ("work", "/work/tree/a"),
            ("tree", "/work/tree/a"),
        ] {
            assert!(!hits(pattern, path), "{pattern} {path}");
        }
        // A subagent's worktree inside the agent's: its folder comes first.
        let glob = Glob::read("worktrees", None).unwrap();
        let folders = ["/repo/worktrees/x", "/repo"].map(String::from);
        assert!(!glob.matches("/repo/worktrees/x/a", &folders));
        assert!(glob.matches("/repo/worktrees/x/a", &folders[1..]));
    }

    #[test]
    fn a_whole_path_begins_with_a_slash_or_the_home_folder() {
        assert!(hits("/etc/hosts", "/etc/hosts"));
        assert!(!hits("/etc/hosts", "/repo/etc/hosts"));
        assert!(hits("~/.ssh/*", "/Users/me/.ssh/id_rsa"));
        assert!(!hits("~/.ssh/*", "/Users/you/.ssh/id_rsa"));
        assert!(!hits("~/.ssh/*", "/repo/.ssh/id_rsa"));
        assert!(hits("/**/id_rsa", "/id_rsa"));
        // The home folder is a name, not a pattern.
        let odd = Glob::read("~/x", Some(Path::new("/h*"))).unwrap();
        assert!(odd.matches("/h*/x", &[]));
        assert!(!odd.matches("/home/x", &[]));
        // With no home folder, nothing is in it.
        let none = Glob::read("~/x", None).unwrap();
        assert!(!none.matches("/Users/me/x", &[]));
    }

    #[test]
    fn a_pattern_that_names_nothing_is_refused() {
        for pattern in ["", "/", "~/", "./", "//"] {
            assert_eq!(Glob::read(pattern, None), Err("names no file"), "{pattern}");
        }
        for pattern in ["../x", "a/../b", "/.."] {
            assert_eq!(
                Glob::read(pattern, None),
                Err("must not hold `..`"),
                "{pattern}"
            );
        }
        assert!(Glob::read("a..b", None).is_ok());
    }

    #[test]
    fn a_path_is_compared_without_its_dots() {
        let plain = |path: &str| plain(path, Some("/repo/src")).unwrap();
        assert_eq!(plain("/repo/a/../.env"), "/repo/.env");
        assert_eq!(plain("//repo/./a//b/"), "/repo/a/b");
        assert_eq!(plain("../../../../etc/x"), "/etc/x");
        assert_eq!(plain("a"), "/repo/src/a");
        assert_eq!(super::plain("a", None).unwrap(), "/a");
        // As long as a path may be, its folder's part counted when it is relative.
        let long = "a".repeat(MAX_PATH);
        assert!(super::plain(&long, None).is_some());
        assert!(super::plain(&long, Some("/")).is_none());
        assert!(super::plain(&format!("/{long}"), None).is_none());
        assert!(super::plain(&long[1..], Some("/")).is_some());
    }

    /// The obvious matcher, trying every way: right, and slow without end on a long pattern.
    fn naive(tokens: &[Token], text: &[char]) -> bool {
        let Some((token, rest)) = tokens.split_first() else {
            return text.is_empty();
        };
        let one = text.split_first();
        match token {
            Token::Char(wanted) => {
                one.is_some_and(|(c, text)| c.eq_ignore_ascii_case(wanted) && naive(rest, text))
            }
            Token::One => one.is_some_and(|(c, text)| *c != '/' && naive(rest, text)),
            Token::Many => (0..=text.len())
                .take_while(|&n| n == 0 || text[n - 1] != '/')
                .any(|n| naive(rest, &text[n..])),
            Token::Folders => (0..=text.len())
                .filter(|&n| n == 0 || text[n - 1] == '/')
                .any(|n| naive(rest, &text[n..])),
        }
    }

    #[test]
    fn it_answers_as_the_naive_matcher_does() {
        // A small deterministic generator (no `proptest` in the workspace).
        let mut seed: u64 = 0x37_09;
        let mut next = |most: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % most
        };
        let (mut yes, mut no) = (0, 0);
        for _ in 0..20_000 {
            let tokens: Vec<Token> = (0..next(7))
                .map(|_| match next(8) {
                    0 => Token::One,
                    1 | 2 => Token::Many,
                    3 | 4 => Token::Folders,
                    5 => Token::Char('/'),
                    6 => Token::Char('A'),
                    _ => Token::Char('b'),
                })
                .collect();
            let text: String = (0..next(9))
                .map(|_| ['a', 'b', '/'][next(3) as usize])
                .collect();
            let chars: Vec<char> = text.chars().collect();
            let mut folders = (0..chars.len()).filter(|&i| chars[i] == '/');
            let folder = folders.any(|i| naive(&tokens, &chars[..i]));
            let right = naive(&tokens, &chars) || folder;
            assert_eq!(matches(&tokens, &text), right, "{tokens:?} {text:?}");
            *(if right { &mut yes } else { &mut no }) += 1;
        }
        assert!(yes > 2000 && no > 2000, "{yes} {no}");
    }

    #[test]
    fn a_pattern_made_to_be_slow_is_not() {
        // A matcher that goes back and tries again would not end here.
        let glob = Glob::read(&"a*".repeat(100), None).unwrap();
        let text = format!("/{}b", "a".repeat(4000));
        assert!(glob.matches(&text, &[]));
        let glob = Glob::read(&format!("{}c", "a*".repeat(99)), None).unwrap();
        assert!(!glob.matches(&text, &[]));
    }
}

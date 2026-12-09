use serde_json::{Value as Json, json};

use super::*;

const FILE: &str = "grammars/dusk.json";

/// A valid grammar with `extra`'s keys on top.
fn grammar(extra: Json) -> Json {
    let mut base = json!({
        "name": "Dusk",
        "files": ["*.dusk"],
        "comment": {"line": "//"},
        "states": {"start": [{"match": "//.*", "token": "comment"}]},
    });
    for (key, value) in extra.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn read(json: &Json) -> Result<PluginGrammar, Vec<String>> {
    parse("dusk-pack", FILE, json.to_string().as_bytes())
}

/// The problems of `json`, without the file's name.
fn problems(json: &Json) -> Vec<String> {
    let lines = read(json).unwrap_err();
    let prefix = format!("{FILE}: ");
    let bare = lines
        .iter()
        .map(|line| line.strip_prefix(&prefix).unwrap_or(line));
    bare.map(str::to_owned).collect()
}

/// The one rule `rule` in `start`.
fn rule(rule: Json) -> Json {
    grammar(json!({"states": {"start": [rule], "other": []}}))
}

/// Why `pattern` is refused, or `None`.
fn refused(pattern: &str) -> Option<String> {
    check_pattern(pattern).err()
}

#[test]
fn the_spikes_grammar_is_read_as_written() {
    let json = json!({
        "$schema": "https://example.com/grammar.json",
        "name": "  Dusk ",
        "files": ["*.dusk", "Duskfile", "*.d.dusk"],
        "comment": {"line": "//", "block": {"open": "/*", "close": "*/"}},
        "states": {
            "start": [
                {"match": "//.*", "token": "comment"},
                {"match": "\"(?:[^\"\\\\]|\\\\.)*\"", "token": "string"},
                {"match": "\\b(?:model|enum|datasource|generator|type)\\b", "token": "keyword"},
                {"match": "@@?[A-Za-z_][\\w.]*", "token": "function"},
                {"match": "\\b[A-Z][\\w]*\\b", "token": "type"},
                {"match": "\\b\\d+(?:\\.\\d+)?\\b", "token": "constant"},
                {"match": "/\\*", "token": "comment", "push": "comment"},
                {"match": "\\{", "token": "operator", "next": "start", "pop": false},
            ],
            "comment": [
                {"match": "\\*/", "token": "comment", "pop": true},
                {"match": "[^*]+", "token": "comment"},
                {"match": "\\*", "token": "comment"},
            ],
        },
    });
    let read = read(&json).unwrap();
    assert_eq!(read.plugin, "dusk-pack");
    assert_eq!(read.file, FILE);
    assert_eq!(read.name, "Dusk");
    assert_eq!(read.files, ["*.dusk", "Duskfile", "*.d.dusk"]);
    assert_eq!(read.comment.line.as_deref(), Some("//"));
    let block = read.comment.block.as_ref().unwrap();
    assert_eq!((block.open.as_str(), block.close.as_str()), ("/*", "*/"));
    let start = &read.states["start"];
    assert_eq!(start.len(), 8);
    assert_eq!(start[1].pattern, "\"(?:[^\"\\\\]|\\\\.)*\"");
    assert_eq!(start[2].token, GrammarToken::Keyword);
    assert_eq!(start[6].push.as_deref(), Some("comment"));
    assert_eq!(start[7].next.as_deref(), Some("start"));
    assert!(!start[7].pop);
    assert!(read.states["comment"][0].pop);
    // No comment at all: the toggle does nothing.
    let mut bare = grammar(json!({}));
    bare.as_object_mut().unwrap().remove("comment");
    assert_eq!(
        super::tests::read(&bare).unwrap().comment,
        GrammarComment::default()
    );
}

#[test]
fn a_file_that_is_not_a_grammar_says_where() {
    let lines = parse("p", FILE, b"{\n  \"name\": ,\n}").unwrap_err();
    assert_eq!(lines, [format!("{FILE} line 2, column 11: expected value")]);
    assert_eq!(
        parse("p", FILE, b"[]").unwrap_err(),
        [format!("{FILE}: a grammar is a JSON object")]
    );
    assert_eq!(
        problems(&json!({})),
        [
            "name is missing",
            "files is missing: write the file names it highlights, like [\"*.prisma\"]",
            "states is missing: write at least \"start\"",
        ]
    );
    assert_eq!(
        problems(&grammar(json!({"indent": true, "states": 1}))),
        [
            "indent is not a grammar key",
            "states must be an object (got 1)",
        ]
    );
}

#[test]
fn the_name_is_a_line_never_a_built_in_languages() {
    let at_limit = "é".repeat(NAME_LIMIT);
    assert_eq!(
        read(&grammar(json!({"name": at_limit}))).unwrap().name,
        at_limit
    );
    for bad in [
        json!(""),
        json!("  "),
        json!("a\nb"),
        json!(3),
        json!("é".repeat(65)),
    ] {
        let lines = problems(&grammar(json!({"name": bad})));
        assert_eq!(lines.len(), 1, "{bad}");
        assert!(
            lines[0].starts_with("name must be 1 to 64 characters"),
            "{lines:?}"
        );
    }
    // A built-in's name or alias, in any case.
    for builtin in ["GraphQL", "graphql", "gql", "TypeScript", "yml"] {
        let lines = problems(&grammar(json!({"name": builtin})));
        assert_eq!(lines.len(), 1, "{builtin}");
        assert!(
            lines[0]
                .ends_with(" is built in: a plugin's grammar never replaces a built-in language"),
            "{lines:?}"
        );
    }
    assert_eq!(
        problems(&grammar(json!({"name": "graphql"}))),
        ["GraphQL is built in: a plugin's grammar never replaces a built-in language"]
    );
    assert_eq!(builtin_named("YML"), Some("YAML"));
    assert_eq!(builtin_named("Dusk"), None);
    // Prisma comes only from a plugin since 31.2k (the human, 2026-12-08).
    assert_eq!(builtin_named("Prisma"), None);
    assert_eq!(
        read(&grammar(json!({"name": "Prisma"}))).unwrap().name,
        "Prisma"
    );
}

#[test]
fn file_names_are_endings_or_whole_names_never_a_built_ins() {
    for good in [
        "*.dusk",
        "Duskfile",
        ".duskrc",
        "*.d.dusk",
        &"x".repeat(64),
        "dusk file",
    ] {
        assert!(is_file_pattern(good), "{good}");
    }
    let long = "x".repeat(65);
    for bad in [
        "", "*", "*.", "*dusk", "a/b", "a\\b", "a*b", "*.a*", " a", "a ", "a\tb", &long,
    ] {
        assert!(!is_file_pattern(bad), "{bad:?}");
    }
    let many: Vec<String> = (0..=FILES_LIMIT).map(|i| format!("*.d{i}")).collect();
    assert_eq!(
        read(&grammar(json!({"files": many[..FILES_LIMIT]})))
            .unwrap()
            .files
            .len(),
        FILES_LIMIT
    );
    for bad in [json!(many), json!([]), json!("*.dusk")] {
        let lines = problems(&grammar(json!({"files": bad})));
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].starts_with("files must be an array of 1 to 32 file names"),
            "{lines:?}"
        );
    }
    assert_eq!(
        problems(&grammar(json!({"files": ["*.dusk", 3, "a/b", "*.dusk"]}))),
        [
            "files[1] must be *.<ending> or a file name, without / or other *, at most 64 characters (got 3)",
            "files[2] must be *.<ending> or a file name, without / or other *, at most 64 characters (got \"a/b\")",
            "files: *.dusk is named twice",
        ]
    );
    // An ending the editor already gives a built-in language, case and all.
    assert_eq!(
        problems(&grammar(
            json!({"files": ["*.graphql", "schema.ts", "*.d.ts", "*.TS", "Makefile", "*.prisma"]})
        )),
        [
            "files: *.graphql is GraphQL's, built in: a plugin's grammar never replaces a built-in language",
            "files: schema.ts is TypeScript's, built in: a plugin's grammar never replaces a built-in language",
            "files: *.d.ts is TypeScript's, built in: a plugin's grammar never replaces a built-in language",
        ]
    );
    assert_eq!(builtin_ending("graphql"), Some("GraphQL"));
    assert_eq!(builtin_ending("dusk"), None);
    // Prisma's `*.prisma` is a plugin's to take since 31.2k.
    assert_eq!(builtin_ending("prisma"), None);
}

#[test]
fn comment_markers_are_short_words() {
    let read_comment = |comment: Json| read(&grammar(json!({"comment": comment})));
    let block = json!({"open": "<!--", "close": "-->"});
    let comment = read_comment(json!({"block": block})).unwrap().comment;
    assert_eq!(comment.line, None);
    assert_eq!(comment.block.unwrap().close, "-->");
    assert_eq!(
        read_comment(json!({"line": "é".repeat(8)}))
            .unwrap()
            .comment
            .line,
        Some("é".repeat(8))
    );
    let lines = |comment: Json| problems(&grammar(json!({"comment": comment})));
    assert_eq!(
        lines(json!("//")),
        ["comment must be an object (got \"//\")"]
    );
    assert_eq!(
        lines(json!({"line": "-- ", "lines": 1})),
        [
            "comment.lines is not a grammar key",
            "comment.line must be 1 to 8 characters, without spaces (got \"-- \")",
        ]
    );
    for bad in [json!(""), json!("123456789"), json!("a\u{1}"), json!(1)] {
        assert_eq!(lines(json!({"line": bad})).len(), 1, "{bad}");
    }
    assert_eq!(
        lines(json!({"block": {"open": "/*", "end": "*/"}})),
        [
            "comment.block.end is not a grammar key",
            "comment.block.close is missing",
        ]
    );
    assert_eq!(
        lines(json!({"block": {"close": "*/"}})),
        ["comment.block.open is missing"]
    );
    assert_eq!(
        lines(json!({"block": []})),
        ["comment.block must be an object (got [])"]
    );
}

#[test]
fn states_are_named_and_counted() {
    let state = |n: usize| -> Map<String, Json> {
        let mut states: Map<String, Json> = (1..n).map(|i| (format!("s{i}"), json!([]))).collect();
        states.insert("start".into(), json!([]));
        states
    };
    let read_states = |n| read(&grammar(json!({"states": state(n)})));
    assert_eq!(read_states(STATE_LIMIT).unwrap().states.len(), STATE_LIMIT);
    assert_eq!(
        problems(&grammar(json!({"states": state(STATE_LIMIT + 1)}))),
        ["states must hold at most 32 states (got 33)"]
    );
    assert_eq!(
        problems(&grammar(json!({"states": {"main": []}}))),
        ["states.start is missing: the state every file starts in"]
    );
    let long = "s".repeat(STATE_NAME_LIMIT);
    let fine = read(&grammar(
        json!({"states": {"start": [], "a-b_C9": [], long.clone(): []}}),
    ));
    assert_eq!(fine.unwrap().states.len(), 3);
    assert_eq!(
        problems(&grammar(
            json!({"states": {"start": [], "a b": [], format!("{long}s"): [], "": []}})
        )),
        [
            "states: \"\" must be 1 to 32 letters, digits, - and _",
            "states: \"a b\" must be 1 to 32 letters, digits, - and _",
            format!("states: \"{long}s\" must be 1 to 32 letters, digits, - and _").as_str(),
        ]
    );
    let rules = |n: usize| -> Vec<Json> {
        (0..n)
            .map(|i| json!({"match": format!("x{i}"), "token": "plain"}))
            .collect()
    };
    let fine = read(&grammar(json!({"states": {"start": rules(RULE_LIMIT)}})));
    assert_eq!(fine.unwrap().states["start"].len(), RULE_LIMIT);
    assert_eq!(
        problems(&grammar(
            json!({"states": {"start": rules(RULE_LIMIT + 1)}})
        )),
        ["states.start must hold at most 64 rules (got 65)"]
    );
    assert_eq!(
        problems(&grammar(json!({"states": {"start": {}}}))),
        ["states.start must be an array of rules (got {})"]
    );
}

#[test]
fn a_rule_matches_colours_and_moves_between_states() {
    assert_eq!(
        problems(&rule(json!({"regex": "a", "token": "plain"}))),
        [
            "states.start[0].regex is not a grammar key",
            "states.start[0].match is missing",
        ]
    );
    assert_eq!(
        problems(&rule(json!({"match": 1, "token": "plain"}))),
        ["states.start[0].match must be a regular expression in a string (got 1)"]
    );
    assert_eq!(
        problems(&rule(json!({"match": "a", "token": "variable"}))),
        [
            "states.start[0].token must be one of keyword, name, function, constant, type, operator, comment, string, plain (got \"variable\")"
        ]
    );
    assert_eq!(
        problems(&rule(json!({"match": "a"}))),
        [
            "states.start[0].token must be one of keyword, name, function, constant, type, operator, comment, string, plain (got nothing)"
        ]
    );
    for (name, token) in GrammarToken::ALL {
        let read = read(&rule(json!({"match": "a", "token": name}))).unwrap();
        assert_eq!(read.states["start"][0].token, token);
    }
    assert_eq!(
        problems(&rule(
            json!({"match": "a", "token": "plain", "next": "nowhere", "push": 1})
        )),
        [
            "states.start[0].next must name a state of states (got \"nowhere\")",
            "states.start[0].push must name a state of states (got 1)",
            "states.start[0] may have only one of next, push and pop",
        ]
    );
    assert_eq!(
        problems(&rule(
            json!({"match": "a", "token": "plain", "next": "other", "pop": true})
        )),
        ["states.start[0] may have only one of next, push and pop"]
    );
    assert_eq!(
        problems(&rule(
            json!({"match": "a", "token": "plain", "push": "other", "pop": true})
        )),
        ["states.start[0] may have only one of next, push and pop"]
    );
    assert_eq!(
        problems(&rule(json!({"match": "a", "token": "plain", "pop": "yes"}))),
        ["states.start[0].pop must be true or false (got \"yes\")"]
    );
    assert_eq!(
        problems(&rule(json!("a"))),
        ["states.start[0] must be an object (got \"a\")"]
    );
    let read = read(&rule(
        json!({"match": "a", "token": "plain", "push": "other"}),
    ))
    .unwrap();
    let pushed = &read.states["start"][0];
    assert_eq!(
        (pushed.next.as_deref(), pushed.push.as_deref(), pushed.pop),
        (None, Some("other"), false)
    );
    // The pattern's own problem, after the rule's place.
    assert_eq!(
        problems(&rule(json!({"match": "(a+)+", "token": "plain"}))),
        ["states.start[0].match nests quantifiers, as (a+)+ does, which can take very long"]
    );
}

#[test]
fn patterns_that_backtrack_badly_are_refused() {
    let nested = Some("nests quantifiers, as (a+)+ does, which can take very long".to_owned());
    for pattern in [
        "(a+)+",
        "x(?:a+)*",
        "(a*b)+",
        "(?:a|b+){2,}",
        "((ab)+c)+",
        "(a{2})+",
        "(?:\\w+\\.)+\\w",
    ] {
        assert_eq!(refused(pattern), nested, "{pattern}");
    }
    let empty = Some(
        "repeats a part that can match an empty text, as (a*)* does, which can take very long"
            .to_owned(),
    );
    for pattern in ["(a*)*b", "(a?)+b", "(?:a|)+b", "(a*)?b"] {
        assert_eq!(refused(pattern), empty, "{pattern}");
    }
    let nothing =
        Some("can match an empty text: a rule must take at least one character".to_owned());
    for pattern in ["", "a*", "a?", "^", "\\b", "(?:a|)", "a{0}"] {
        assert_eq!(refused(pattern), nothing, "{pattern}");
    }
    // One repetition, or one inside a part taken at most once, is fine.
    for pattern in [
        "a+",
        "a*b",
        "\\b\\d+(?:\\.\\d+)?\\b",
        "(?:-?\\d)?x",
        "(a+)?b",
        "(?:ab)+",
        "[a-z]{2,8}",
        "\"(?:[^\"\\\\]|\\\\.)*\"",
        "a+?",
        "x(?:a+)",
    ] {
        assert_eq!(refused(pattern), None, "{pattern}");
    }
}

#[test]
fn backreferences_and_look_around_are_refused() {
    let back = Some("uses a backreference (\\1), which is not allowed".to_owned());
    assert_eq!(refused("(a)\\1"), back);
    let around =
        Some("uses look-around ((?=…), (?!…), (?<=…), (?<!…)), which is not allowed".to_owned());
    for pattern in ["a(?=b)", "a(?!b)", "(?<=a)b", "(?<!a)b"] {
        assert_eq!(refused(pattern), around, "{pattern}");
    }
    assert_eq!(
        refused("(a"),
        Some("is not a regular expression: unclosed group".to_owned())
    );
}

#[test]
fn what_javascript_reads_differently_is_refused() {
    let says = |pattern: &str, part: &str, why: &str| {
        assert_eq!(
            refused(pattern),
            Some(format!("uses {part}, which {why}")),
            "{pattern}"
        );
    };
    let no_flags = "JavaScript does not read: no flags";
    says("(?i)a", "(?i)", no_flags);
    says("(?i:a)", "i", no_flags);
    says(
        "(?P<word>a)",
        "word",
        "is a group's name: use (…) or (?:…), JavaScript names groups differently",
    );
    says(
        "(?<word>a)",
        "word",
        "is a group's name: use (…) or (?:…), JavaScript names groups differently",
    );
    let anchors = "JavaScript does not have: use ^, $, \\b or \\B";
    for anchor in ["\\A", "\\z", "\\<", "\\>", "\\b{start}"] {
        says(&format!("{anchor}a"), anchor, anchors);
    }
    let unicode = "JavaScript reads differently: use a class like [A-Za-z]";
    says("\\pL", "\\pL", unicode);
    says("\\p{Greek}", "\\p{Greek}", unicode);
    says("[\\pL]", "\\pL", unicode);
    says(
        "[[:alpha:]]",
        "[:alpha:]",
        "JavaScript does not have: use a class like [A-Za-z]",
    );
    says(
        "[a[b]]",
        "[b]",
        "is a class inside a class, which JavaScript reads differently: escape the [",
    );
    says(
        "[a-z&&b]",
        "a-z&&b",
        "is a class operation (&&, --, ~~), which JavaScript does not have",
    );
    let escape = "JavaScript reads differently: escape it with \\, or write it as \\x.. or \\u{..}";
    for (pattern, part) in [
        ("a]", "]"),
        // A `]` first in a class: JavaScript reads `[]`, then a lone `]`.
        ("[]a]", "]"),
        ("[^]a]", "]"),
        ("a}", "}"),
        ("\\a", "\\a"),
        ("\\x{41}", "\\x{41}"),
        ("\\U00000041", "\\U00000041"),
        ("\\U{41}", "\\U{41}"),
        ("\\#", "\\#"),
        ("\\&", "\\&"),
        ("\\~", "\\~"),
        ("\\-", "\\-"),
        ("[\\#]", "\\#"),
        ("[a-\\x{7A}]", "\\x{7A}"),
        ("[\\a-z]", "\\a"),
    ] {
        says(pattern, part, escape);
    }
    // What both read the same way.
    for pattern in [
        "\\x41",
        "\\u0041",
        "\\u{41}",
        "\\t\\n\\r\\f\\v",
        "\\/",
        "\\.\\*\\+\\?\\(\\)\\[\\]\\{\\}\\|\\^\\$\\\\",
        "[\\-a]",
        "[a-]",
        "[\\]]",
        "[{}]",
        "\\d\\D\\s\\S\\w\\W",
        "^a$",
        "\\ba\\B",
        "(?:a)",
        "(a)",
        "a|b",
        "#",
        " ",
        ".",
        "[^a]",
        "é",
    ] {
        assert_eq!(refused(pattern), None, "{pattern}");
    }
}

#[test]
fn sizes_are_counted_in_bytes() {
    assert_eq!(refused(&"a".repeat(PATTERN_LIMIT)), None);
    assert_eq!(
        refused(&"a".repeat(PATTERN_LIMIT + 1)),
        Some("is longer than 256 bytes".to_owned())
    );
    // Bytes, not characters: 128 two-byte characters are 256.
    assert_eq!(refused(&"é".repeat(128)), None);
    assert_eq!(
        refused(&"é".repeat(129)),
        Some("is longer than 256 bytes".to_owned())
    );
}

#[test]
fn two_grammars_of_a_plugin_never_share_a_name_or_a_file() {
    let of = |file: &str, name: &str, files: &[&str]| PluginGrammar {
        plugin: "p".into(),
        file: file.into(),
        name: name.into(),
        files: files.iter().map(|f| (*f).to_owned()).collect(),
        comment: GrammarComment::default(),
        states: BTreeMap::new(),
    };
    let grammars = [
        of("grammars/a.json", "Dusk", &["*.dusk", "*.dk"]),
        of("grammars/b.json", "dusk", &["*.dk"]),
        of("grammars/c.json", "Dawn", &["*.dawn", "*.dusk"]),
    ];
    assert_eq!(
        clashes(&grammars),
        [
            "grammars/b.json: another grammar of this plugin is named dusk",
            "grammars/b.json: *.dk is grammars/a.json's already",
            "grammars/c.json: *.dusk is grammars/a.json's already",
        ]
    );
    assert!(clashes(&grammars[..1]).is_empty());
}

#[test]
fn ambiguity_is_checked_as_written_not_as_simplified() {
    // `regex-syntax`'s HIR folds `a|a` into `a`; each of these is polynomial or exponential in
    // JavaScript on a short line of a's (measured 1.3 s on 27 characters).
    let alternation = Some("repeats an alternation whose branches can start with the same character, as (a|ab)+ does, which can take very long".to_owned());
    for pattern in [
        "(a|a)+$",
        "(a|aa)+$",
        "(?:ab|a)+$",
        "(?:x|y|xz)*q",
        "(?:[a-c]|b)+",
        "(?:x(?:a|ab))+",
        // Any most above one repeats it.
        "(?:a|ab){2,5}c",
    ] {
        assert_eq!(refused(pattern), alternation, "{pattern}");
    }
    let adjacent = Some("puts repetitions of the same characters one after the other, as a*a* does, which can take very long".to_owned());
    for pattern in [
        "a*a*a*a*b",
        "\\w+\\w+\\w+\\w+\\w+!",
        ".*.*.*.*.*.*.*!",
        // Parts that can match nothing between them, through groups and alternations.
        "\\w+\\d*\\w+",
        "a+(?:b?)a+",
        "a+(?:b|)a+",
        "(?:x\\w+)\\w+",
        "\\w+(?:\\w+y)",
        "(?:a+|b)a+",
        "x(?:a+|b)a+",
        "[a]+[a]+",
        "a{2,}a{3,}",
    ] {
        assert_eq!(refused(pattern), adjacent, "{pattern}");
    }
    // Disjoint branches or characters, bounded repetitions, or something in between: fine.
    for pattern in [
        "\\w+\\s+\\w+",
        "[a-z]+\\d+",
        "(?:a|b)+",
        "\\w+\\.\\w+",
        "a+b+a+",
        "(?:ab|cd)+",
        "(?:a|ab)?c",
        "a{2}a{3}",
        "a{1,3}a+",
        "[ab]+[cd]+",
        "(?:x\\w+)y\\w+",
        "\"(?:[^\"\\\\]|\\\\.)*\"",
    ] {
        assert_eq!(refused(pattern), None, "{pattern}");
    }
}

#[test]
fn a_file_name_another_takes_first_is_hidden() {
    for (earlier, later) in [
        ("*.dusk", "*.dusk"),
        ("*.dusk", "x.dusk"),
        ("*.dusk", "*.d.dusk"),
        ("Duskfile", "Duskfile"),
    ] {
        assert!(hides(earlier, later), "{earlier} {later}");
    }
    for (earlier, later) in [
        ("*.dusk", ".dusk"),
        ("*.dusk", "*.dawn"),
        ("x.dusk", "*.dusk"),
        ("*.d.dusk", "*.dusk"),
        ("Duskfile", "duskfile"),
    ] {
        assert!(!hides(earlier, later), "{earlier} {later}");
    }
    let earlier = [("*.dusk", "a.json"), ("Duskfile", "b.json")];
    assert_eq!(hidden("*.dawn", earlier.into_iter()), None);
    assert_eq!(
        hidden("Duskfile", earlier.into_iter()).as_deref(),
        Some("Duskfile is b.json's already")
    );
    assert_eq!(
        hidden("x.dusk", earlier.into_iter()).as_deref(),
        Some("x.dusk is never used: a.json's *.dusk takes those files first")
    );
}

#[test]
fn the_built_in_languages_are_read() {
    // `languages.json` read at all: a file that is not would leave no built-in to clash with.
    assert!(BUILTIN.len() > 100, "{}", BUILTIN.len());
    assert_eq!(builtin_named("typescript"), Some("TypeScript"));
    assert_eq!(builtin_ending("rs"), Some("Rust"));
}

use serde_json::json;

use super::*;

const RECORDED: &[u8] = include_bytes!("../../../tests/fixtures/gh/pr-threads.json");

fn thread_of(id: &str, resolved: bool, outdated: bool, body: usize) -> PullThread {
    PullThread {
        id: id.into(),
        path: "f".into(),
        lines: None,
        resolved,
        outdated,
        url: None,
        comments: vec![ThreadComment {
            id: String::new(),
            author: String::new(),
            body: "b".repeat(body),
            at: String::new(),
        }],
        more: 0,
    }
}

fn ids(threads: &[PullThread]) -> Vec<&str> {
    threads.iter().map(|t| t.id.as_str()).collect()
}

#[test]
fn threads_have_their_file_lines_and_comments_fit_to_show() {
    let page = parse(RECORDED).unwrap();
    assert_eq!((page.held, page.total, page.before), (5, 5, None));
    // The last one's only comment is hidden: nothing of it to show.
    assert_eq!(ids(&page.threads), ["PRRT_1", "PRRT_2", "PRRT_3", "PRRT_4"]);
    let [resolved, removed, open, file] = &page.threads[..] else {
        panic!()
    };
    // Outdated: where its code was.
    let at = |from, to, old| Some(ThreadLines { from, to, old });
    assert_eq!(resolved.lines, at(10, 12, false));
    assert!(resolved.resolved && resolved.outdated);
    assert_eq!(removed.lines, at(40, 40, true));
    assert!(!removed.resolved && removed.outdated);
    let comment = |id: &str, author: &str, body: &str, at: &str| ThreadComment {
        id: id.into(),
        author: author.into(),
        body: body.into(),
        at: at.into(),
    };
    let expected = PullThread {
        id: "PRRT_3".into(),
        path: "pkg/cmd/api/api.go".into(),
        lines: at(85, 88, false),
        resolved: false,
        outdated: false,
        url: Some("https://github.com/cli/cli/pull/14337#discussion_r3".into()),
        comments: vec![
            comment(
                "PRRC_3",
                "octo-2",
                "This leaks\nthe [31mhost.",
                "2026-09-24T09:00:00Z",
            ),
            comment("PRRC_5", "ghost", "Agreed.", "2026-09-24T09:02:00Z"),
        ],
        // 23, less the three GitHub gave (one of them hidden).
        more: 20,
    };
    assert_eq!(open, &expected);
    // On the whole file, whatever line GitHub gives it; a link that is not `https://` is none.
    assert_eq!((file.lines, file.url.as_deref()), (None, None));
}

#[test]
fn a_thread_that_names_no_file_or_is_no_list_is_left_out() {
    let comments = json!({"totalCount": 1, "nodes": [{"body": "b"}]});
    let page = |nodes: Value, info: Value| {
        let list = json!({"totalCount": 9, "nodes": nodes, "pageInfo": info});
        let answer = json!({"data": {"repository": {"pullRequest": {"reviewThreads": list}}}});
        parse(answer.to_string().as_bytes())
    };
    let of = |path: &str| json!({"path": path, "comments": comments});
    let long = "p".repeat(PATH_LIMIT);
    let nodes = json!([of(""), of(&long), of(&format!("{long}p")), {"path": "a"}]);
    let got = page(nodes, json!({})).unwrap();
    assert_eq!((got.threads.len(), got.held, got.total), (1, 4, 9));
    assert_eq!(got.threads[0].path, long);
    // A start past the end (hostile) does not turn the lines around.
    let odd = json!({"path": "a", "line": 3, "startLine": 7, "comments": comments});
    let got = page(json!([odd]), json!({})).unwrap();
    let lines = got.threads[0].lines.unwrap();
    assert_eq!((lines.from, lines.to), (3, 3));
    // The page before, only when there is one and its cursor is one.
    let cursor = "c".repeat(CURSOR_LIMIT);
    for (more, cursor, before) in [
        (true, cursor.clone(), Some(cursor.clone())),
        (false, cursor.clone(), None),
        (true, format!("{cursor}c"), None),
        (true, String::new(), None),
    ] {
        let info = json!({"hasPreviousPage": more, "startCursor": cursor});
        assert_eq!(page(json!([]), info).unwrap().before, before);
    }
    let none = "gh gave no review threads";
    for out in ["{}", r#"{"data":{"repository":{"pullRequest":null}}}"#] {
        assert_eq!(parse(out.as_bytes()).err().as_deref(), Some(none));
    }
    let error = parse(b"nope").err().unwrap();
    assert!(error.starts_with("gh gave no review threads: "), "{error}");
}

#[test]
fn open_threads_come_first_and_the_newest_are_kept_within_the_limits() {
    // Newest first, as they are fetched.
    let found = vec![
        thread_of("resolved-new", true, false, 1),
        thread_of("open-new", false, false, 1),
        thread_of("outdated-new", false, true, 1),
        thread_of("open-old", false, false, 1),
        thread_of("resolved-outdated-old", true, true, 1),
        thread_of("outdated-old", false, true, 1),
    ];
    let (threads, cut) = kept(found);
    let expected = [
        "open-old",
        "open-new",
        "outdated-old",
        "outdated-new",
        "resolved-new",
        "resolved-outdated-old",
    ];
    assert_eq!((ids(&threads), cut), (expected.to_vec(), 0));

    // At most `SHOWN`: the oldest open one goes, with the resolved one.
    let mut found = vec![thread_of("resolved", true, false, 1)];
    let open = (0..=SHOWN).map(|n| thread_of(&n.to_string(), false, false, 1));
    found.extend(open);
    let (threads, cut) = kept(found);
    assert_eq!((threads.len(), cut), (SHOWN, 2));
    assert_eq!(threads[SHOWN - 1].id, "0");
    assert_eq!(threads[0].id, (SHOWN - 1).to_string());

    // At most `BYTES`, each thread's path (one byte here) counted with its comments.
    let half = BYTES / 2 - 1;
    let of = |last: usize| {
        vec![
            thread_of("a", false, false, half),
            thread_of("b", false, false, last),
        ]
    };
    assert_eq!(kept(of(half)).1, 0);
    let (threads, cut) = kept(of(half + 1));
    assert_eq!((ids(&threads), cut), (vec!["a"], 1));
}

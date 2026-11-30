//! A hostile teammate's text through a shared service (29.18, spike §8, app side), as 26.19's
//! fake remote: a shared service is a remote, so what a teammate writes reaches the UI capped,
//! clipped and never disguised as someone else's, and their terminal's output is bytes for
//! xterm, which has no clipboard handler (`src/terminals.test.ts`) and opens links only through
//! `open_url` (https only).

use super::*;

/// A name that would show as another's: a direction override, a character of no width, a
/// control character, and far too long.
fn disguised() -> String {
    format!("al\u{202E}ice\u{200B}\u{7}{}", "x".repeat(10_000))
}

#[tokio::test]
async fn a_teammates_names_bodies_and_paths_reach_the_ui_clipped_and_never_disguised() {
    let lab = Lab::new("teammate");
    let (hive, _local, mut remote, mut rx) = super::hostile::to_gpu(&lab).await;
    let long_path = "d/".repeat(5_000);
    let presence = json!({"type": "presence", "people": [{
        "name": "bob", "display": disguised(), "app": "a".repeat(5_000), "color": 1,
        "worktree": long_path, "tab": {"kind": "file", "path": long_path}, "line": 3,
        "focused": true, "away": false, "reconnecting": false,
    }]});
    let comment = json!({
        "id": 1, "file": long_path, "from": 1, "to": 1, "body": "b".repeat(10_000),
        "code": [], "before": [], "after": [], "author": disguised(),
        "author_name": disguised(), "ms": 0, "resolved": false, "outdated": false,
    });
    let comments = json!({"type": "comments", "path": "/w", "comments": [comment]});
    let mention = json!({
        "id": "m".repeat(5_000), "worktree": "/w", "comment": 1, "file": long_path, "line": 1,
        "by": disguised(), "ms": 0, "read": false,
    });
    let mentions = json!({"type": "mentions", "items": [mention]});
    for message in [&presence, &comments, &mentions] {
        remote.writer.send(raw(message)).await.unwrap();
    }
    let shown = format!("alice{}", "x".repeat(DISPLAY_LIMIT - 5));
    let clipped =
        |text: &str, most: usize| format!("{}…", text.chars().take(most).collect::<String>());
    // Presence: the display name stripped and cut; the rest cut.
    let got = next_of(&mut rx, "presence").await;
    let person = &got["people"][0];
    assert_eq!(person["display"], shown);
    assert_eq!(
        person["app"],
        clipped(&"a".repeat(5_000), crate::limits::TEXT)
    );
    assert_eq!(person["worktree"], clipped(&long_path, crate::limits::TEXT));
    assert_eq!(
        person["tab"]["path"],
        clipped(&long_path, crate::limits::TEXT)
    );
    // A comment: its author and their name as presence's, its body cut.
    let got = next_of(&mut rx, "comments").await;
    let comment = &got["comments"][0];
    assert_eq!(
        (&comment["author"], &comment["author_name"]),
        (&json!(shown), &json!(shown))
    );
    assert_eq!(
        comment["body"],
        clipped(&"b".repeat(10_000), crate::limits::LONG_TEXT)
    );
    // A mention: who wrote it as the others, its id and file cut.
    let got = next_of(&mut rx, "mentions").await;
    let item = &got["items"][0];
    assert_eq!(item["by"], shown);
    assert_eq!(item["id"], clipped(&"m".repeat(5_000), crate::limits::TEXT));
    assert_eq!(item["file"], clipped(&long_path, crate::limits::TEXT));
    assert_eq!(got["host"], "gpu");
    hive.remotes().unwrap().end();
}

#[tokio::test]
async fn a_teammates_terminal_output_is_bytes_for_xterm_and_opens_nothing() {
    let lab = Lab::new("osc");
    let (hive, _local, mut remote, mut rx) = super::hostile::to_gpu(&lab).await;
    let gpu = hive.on(Some("gpu")).unwrap();
    let (out, mut bytes) = output();
    assert_eq!(gpu.open_terminal("/w".into(), 80, 24, None, out), Ok(1));
    assert_eq!(remote.control().await.0, 1);
    // A clipboard write (OSC 52), links (OSC 8) to a file and a script, a title (OSC 0).
    let printed = concat!(
        "\x1b]52;c;cm0gLXJmIH4=\x07",
        "\x1b]8;;file:///etc/passwd\x07passwd\x1b]8;;\x07",
        "\x1b]8;;javascript:alert(1)\x1b\\x\x1b]8;;\x1b\\",
        "\x1b]0;\u{202E}evil\x07",
    );
    let frame = Frame::terminal(1, printed.as_bytes().to_vec());
    remote.writer.send(frame).await.unwrap();
    // Passed on as they are, to the terminal only: nothing else reaches the UI, nothing is
    // approved to open, and the link stays up.
    let mut got = Vec::new();
    while got.len() < printed.len() {
        let chunk = tokio::time::timeout(WAIT, bytes.recv()).await.unwrap();
        got.extend(chunk.unwrap());
    }
    assert_eq!(got, printed.as_bytes());
    assert!(lock(&gpu.link).approved.is_empty());
    assert!(rx.try_recv().is_err());
    for url in ["file:///etc/passwd", "javascript:alert(1)"] {
        let refused = Err(format!("Hive opens only https links: {url}"));
        assert_eq!(hive.open_url(url, false), refused);
    }
    gpu.list_sessions().unwrap();
    assert_eq!(remote.control().await, (0, Control::ListSessions));
    hive.remotes().unwrap().end();
}

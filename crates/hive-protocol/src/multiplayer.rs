//! Payloads of a shared service's multiplayer messages (Stage 29, `docs/spike/multiplayer.md`
//! §6 and §7): what presence says a person has open and whom an app follows (`view` and
//! `presence`, 29.15), how many of a diff's files another person saw, and a mention kept for a
//! person (its `Control` messages come with 29.17b).

use serde::{Deserialize, Serialize};

/// The longest path a [`ViewTab`] names, in bytes (29.15).
pub const VIEW_PATH_LIMIT: usize = 1024;
/// The avatar colours presence picks from (29.15): `0..COLORS`, mapped to theme tokens by the
/// app.
pub const COLORS: u8 = 8;
/// The most mentions kept for one person (spike §7, the inbox's size).
pub const MENTIONS_MOST: usize = 100;
/// The most other people a `changes` names in its `seen_by` (spike §7).
pub const SEEN_BY_MOST: usize = 8;

/// Another person's seen marks in a `changes` (29.17): how many of its files they saw as they
/// are now, against the same base. Only the owner and people on the Sharing list, each with at
/// least one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenBy {
    /// Their login name.
    pub name: String,
    pub count: u32,
    /// How many of `count` hold nothing to read ([`crate::FileClass::is_noise`], 37.14). Left
    /// out when none.
    #[serde(default, skip_serializing_if = "no_noise")]
    pub noise: u32,
}

fn no_noise(noise: &u32) -> bool {
    *noise == 0
}

/// One terminal of a shared service (29.14a, spike §5), as `terminals` lists it: every app
/// of the service may watch it from the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedTerminal {
    /// Its id in the service (never given again while the service runs): what `watch_terminal`
    /// names.
    pub id: u32,
    /// The login of who opened it, and their display name (the Sharing list's, else the login).
    pub opener: String,
    pub opener_name: String,
    /// The login of who types in it, and their display name: its opener until 29.14b hands it
    /// over.
    pub driver: String,
    pub driver_name: String,
    /// The folder it was opened in, and the worktree holding it, if any.
    pub cwd: String,
    pub worktree: Option<String>,
    /// The PTY's size: its driver's (D29.7).
    pub cols: u16,
    pub rows: u16,
    /// The Claude account it runs as, by its name (never its folder, spike §3).
    pub account: String,
}

/// The tab a person has open in a `view` (29.15): a terminal, a file or a file's diff. A path is
/// relative to the worktree, `/`-separated, at most [`VIEW_PATH_LIMIT`] bytes, with no `..`;
/// the service checks its form only, never whether it exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ViewTab {
    /// A terminal: its service-wide id (29.14b), set by the service from the `view`'s
    /// terminal when it is a shared one, never taken from an app.
    Terminal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u32>,
    },
    File {
        path: String,
    },
    Diff {
        path: String,
    },
}

/// One person in a `presence` message (29.15): where one of their apps is in a shared space.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresencePerson {
    /// Their login name.
    pub name: String,
    /// Their display name, else the login.
    pub display: String,
    /// Which of their apps (their `app_id`): a person may have two.
    pub app: String,
    /// Their avatar colour, `0..`[`COLORS`], picked by the service from the login.
    pub color: u8,
    /// The worktree they are on, the tab they have open and the first line in view; `None`
    /// outside the shared spaces.
    pub worktree: Option<String>,
    pub tab: Option<ViewTab>,
    pub line: Option<u32>,
    pub focused: bool,
    /// Its window has had no focus for 5 minutes (the service's clock).
    pub away: bool,
    /// This app dropped less than 30 s ago and may come back; no other app of theirs is
    /// connected.
    pub reconnecting: bool,
}

/// Where the UI is, the part of a `view` presence comes from (29.15), as the app's UI hands it
/// to the app side: the worktree shown, its tab, the first line in view and whom it follows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewAt {
    pub worktree: Option<String>,
    pub tab: Option<ViewTab>,
    pub line: Option<u32>,
    pub following: Option<Following>,
}

/// Whom an app follows (29.15's `view.following`): a person's login and which of their apps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Following {
    pub name: String,
    pub app: String,
}

/// A mention kept for a person (29.17): a comment that names them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    /// Given by the service, unique among the mentions it keeps.
    pub id: String,
    /// The worktree of the comment, and its id there.
    pub worktree: String,
    pub comment: u64,
    /// The comment's file and first line when it mentioned them (they may have moved since),
    /// so the inbox reads "bob mentioned you in src/x.rs:12".
    pub file: String,
    pub line: u32,
    /// The comment's author's login.
    pub by: String,
    /// When the comment was written (or last edited), in milliseconds since the Unix epoch.
    pub ms: u64,
    /// Whether that person has read it (opened the inbox).
    pub read: bool,
    /// Its worktree's space is silenced for this app (36.15): no tone and no OS notification.
    /// As it is sent; never kept. Omitted when it is not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<T>(value: &T, json: &str)
    where
        T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug,
    {
        assert_eq!(serde_json::to_string(value).unwrap(), json);
        assert_eq!(&serde_json::from_str::<T>(json).unwrap(), value);
    }

    #[test]
    fn tabs_are_tagged_by_kind() {
        round_trip(&ViewTab::Terminal { id: None }, r#"{"kind":"terminal"}"#);
        round_trip(
            &ViewTab::Terminal { id: Some(5) },
            r#"{"kind":"terminal","id":5}"#,
        );
        let path = "src/a.rs".to_owned();
        round_trip(
            &ViewTab::File { path: path.clone() },
            r#"{"kind":"file","path":"src/a.rs"}"#,
        );
        round_trip(
            &ViewTab::Diff { path },
            r#"{"kind":"diff","path":"src/a.rs"}"#,
        );
        assert!(serde_json::from_str::<ViewTab>(r#"{"kind":"browser"}"#).is_err());
    }

    #[test]
    fn a_person_in_presence_round_trips() {
        let person = PresencePerson {
            name: "bob".into(),
            display: "Bob".into(),
            app: "a1".into(),
            color: 3,
            worktree: Some("/r".into()),
            tab: Some(ViewTab::Terminal { id: None }),
            line: Some(12),
            focused: true,
            away: false,
            reconnecting: false,
        };
        round_trip(
            &person,
            r#"{"name":"bob","display":"Bob","app":"a1","color":3,"worktree":"/r","tab":{"kind":"terminal"},"line":12,"focused":true,"away":false,"reconnecting":false}"#,
        );
        let nowhere = PresencePerson {
            worktree: None,
            tab: None,
            line: None,
            ..person
        };
        round_trip(
            &nowhere,
            r#"{"name":"bob","display":"Bob","app":"a1","color":3,"worktree":null,"tab":null,"line":null,"focused":true,"away":false,"reconnecting":false}"#,
        );
        round_trip(
            &Following {
                name: "bob".into(),
                app: "a1".into(),
            },
            r#"{"name":"bob","app":"a1"}"#,
        );
        round_trip(
            &ViewAt::default(),
            r#"{"worktree":null,"tab":null,"line":null,"following":null}"#,
        );
        let at = ViewAt {
            worktree: Some("/r".into()),
            tab: Some(ViewTab::Terminal { id: None }),
            line: Some(3),
            following: None,
        };
        round_trip(
            &at,
            r#"{"worktree":"/r","tab":{"kind":"terminal"},"line":3,"following":null}"#,
        );
    }

    #[test]
    fn seen_by_round_trips() {
        let seen = |noise| SeenBy {
            name: "bob".into(),
            count: 4,
            noise,
        };
        round_trip(&seen(0), r#"{"name":"bob","count":4}"#);
        round_trip(&seen(1), r#"{"name":"bob","count":4,"noise":1}"#);
    }

    #[test]
    fn a_mention_round_trips() {
        let mention = Mention {
            id: "7".into(),
            worktree: "/r".into(),
            comment: 2,
            file: "src/x.rs".into(),
            line: 12,
            by: "alice".into(),
            ms: 9,
            read: false,
            quiet: false,
        };
        round_trip(
            &mention,
            r#"{"id":"7","worktree":"/r","comment":2,"file":"src/x.rs","line":12,"by":"alice","ms":9,"read":false}"#,
        );
    }
}

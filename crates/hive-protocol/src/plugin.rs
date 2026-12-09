//! Plugins (31.2a, `docs/spike/plugins.md` §4–§8): what the service sends the app about them,
//! and the shapes `~/.hive/plugins.json` keeps. The service (`hive::plugins`) reads and checks
//! every plugin folder; the app only lists what it is sent.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod host;

/// What a plugin may reach beyond its own data (spike §6): what its manifest asks for, or what
/// the user granted of it. Nothing is granted by default.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissions {
    /// `files: "read"`: read files in the followed worktrees.
    pub files: bool,
    /// `network`: the hosts it may reach over `https` (`api.github.com`, `*.sentry.io`).
    pub network: Vec<String>,
    /// `process`: the programs it may run, by name.
    pub process: Vec<String>,
    /// `agents: "read"`: the agents' states, titles and activity.
    pub agents: bool,
    /// `notify: true`: show notifications.
    pub notify: bool,
}

impl Permissions {
    /// What of `self` `asked` also holds: a grant never reaches past what the manifest asks.
    #[must_use]
    pub fn within(&self, asked: &Self) -> Self {
        let both = |granted: &[String], asked: &[String]| {
            let kept = granted.iter().filter(|item| asked.contains(item));
            kept.cloned().collect()
        };
        Self {
            files: self.files && asked.files,
            network: both(&self.network, &asked.network),
            process: both(&self.process, &asked.process),
            agents: self.agents && asked.agents,
            notify: self.notify && asked.notify,
        }
    }

    /// Whether it holds nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A plugin's entry of the settings' `plugins` (31.2g, spike §5.7, Q10): its settings by key,
/// each a boolean, a number or a text, read by its code through `get-setting` against the
/// types and ranges its manifest declares.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginSettings {
    pub settings: std::collections::BTreeMap<String, serde_json::Value>,
}

/// Where an installed plugin came from (spike §7.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PluginSource {
    /// Copied from a folder into `~/.hive/plugins/<id>/`; `path` is where it was.
    Folder { path: String },
    /// Cloned over `https` at a tag, then copied as a folder; `commit` is the id cloned.
    Git {
        url: String,
        #[serde(rename = "ref")]
        reference: String,
        commit: String,
    },
    /// Loaded in place from `path` (`hive plugin dev`), never copied.
    Dev { path: String },
}

/// How many of each contribution a plugin's manifest declares (spike §5), for Settings →
/// Plugins and the install dialog.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Contributions {
    pub grammars: u32,
    pub themes: u32,
    pub servers: u32,
    pub commands: u32,
    pub views: u32,
    pub status: u32,
    pub layout: u32,
    pub settings: u32,
    /// Whether it has code (`plugin.wasm`), run by `hive-plugins` (31.2f).
    pub code: bool,
}

/// A command a plugin adds to the palette (31.2d, spike §5.4): shown as "<name>: <label>",
/// bound in the keymap as `<plugin>.<id>`, never with a default chord (Q5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCommand {
    pub id: String,
    pub label: String,
}

/// One plugin of the list: one of `~/.hive/plugins/<id>/`, or one loaded in place (`dev`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInfo {
    /// The plugin's id: its folder's name, which its manifest's `id` must match.
    pub id: String,
    /// The manifest's `name`; the id when the manifest gave none.
    pub name: String,
    /// The manifest's `version`; empty when unknown.
    pub version: String,
    pub description: String,
    /// `None`: a folder Hive did not install (copied by hand), which stays off.
    pub source: Option<PluginSource>,
    /// The user's switch, as `plugins.json` keeps it (false for one Hive did not install). It is
    /// in use only when also `usable`.
    pub enabled: bool,
    /// Whether its folder passed every check; one that did not is never loaded, its reasons in
    /// `plugin_problems`.
    pub usable: bool,
    /// What its manifest asks for.
    pub permissions: Permissions,
    /// What the user granted of it.
    pub granted: Permissions,
    pub contributes: Contributions,
    /// Its commands, in the manifest's order (31.2d): what its manifest says when it could be
    /// read; the palette and the keymap take them only of a plugin in use (`enabled` and
    /// `usable`).
    pub commands: Vec<PluginCommand>,
    /// Why Hive turned it off while it runs (31.2f): its code crashed 3 times in 10 minutes. Not
    /// in use while set, whatever `enabled` says; `None` for a plugin that may run.
    #[serde(default)]
    pub stopped: Option<String>,
}

/// A problem of the plugins: of one plugin (`plugin` its id), or of the folder or
/// `plugins.json` (`plugin` empty). One line, shown as is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginProblem {
    pub plugin: String,
    pub message: String,
}

/// The user's own layout changes (31.2e, spike §5.5 and Q4): `layout` in the settings, a list of
/// `{"hide": <id>}` and `{"move": <id>, "to": <slot>, "order": <0–99>}`, applied after every
/// plugin's. Kept as any JSON value, so a wrong entry never makes the settings file invalid: the
/// service names it in `layout`'s `problems`, and it stays in the file as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LayoutSettings(pub Value);

impl Default for LayoutSettings {
    fn default() -> Self {
        Self(Value::Array(Vec::new()))
    }
}

/// A layout change in effect (31.2e): the last one made to an element, by a plugin or the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutChange {
    /// The element: `statusbar.version`, or a plugin's view or status item `<plugin>.<id>`.
    pub id: String,
    /// The plugin that made it; empty: the user's settings.
    pub by: String,
    /// The slot it moved to; `None`: hidden.
    pub to: Option<String>,
    /// Its place in the slot, 0 the first (0 when hidden).
    pub order: u64,
}

/// A language's highlighting from a plugin (31.2b, spike §5.1): a declarative stream grammar,
/// checked by the service and run by the app's own worker (`src/viewer/grammarWorker.ts`), never
/// as plugin code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginGrammar {
    /// The plugin's id.
    pub plugin: String,
    /// Its file in the plugin, `grammars/<name>.json`.
    pub file: String,
    /// The language's name ("Prisma").
    pub name: String,
    /// The file names it highlights: `*.<ending>` or a whole name, as `code.servers`' `files`.
    pub files: Vec<String>,
    /// The markers of the editor's comment toggle.
    pub comment: GrammarComment,
    /// The states by name, `start` among them: each an ordered list of rules, the first that
    /// matches at the reader's place winning.
    pub states: std::collections::BTreeMap<String, Vec<GrammarRule>>,
}

/// A grammar's comment markers; none: the toggle does nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GrammarComment {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<BlockComment>,
}

/// A block comment's markers (`/*`, `*/`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockComment {
    pub open: String,
    pub close: String,
}

/// One rule of a state: `pattern` (the JSON's `match`), run at the reader's place as a sticky
/// JavaScript regex, colours what it matched as `token`, then the state may change: `next`
/// replaces the current one, `push` enters another over it, `pop` goes back to the one below.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrammarRule {
    #[serde(rename = "match")]
    pub pattern: String,
    pub token: GrammarToken,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pop: bool,
}

/// What a grammar may colour a match as: the theme's syntax groups (28.16 §9), so a plugin's
/// language follows every theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrammarToken {
    Keyword,
    Name,
    Function,
    Constant,
    Type,
    Operator,
    Comment,
    String,
    Plain,
}

impl GrammarToken {
    /// Every token, as a grammar names it.
    pub const ALL: [(&'static str, Self); 9] = [
        ("keyword", Self::Keyword),
        ("name", Self::Name),
        ("function", Self::Function),
        ("constant", Self::Constant),
        ("type", Self::Type),
        ("operator", Self::Operator),
        ("comment", Self::Comment),
        ("string", Self::String),
        ("plain", Self::Plain),
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Control;

    fn texts(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn a_grant_never_reaches_past_what_is_asked() {
        let granted = Permissions {
            files: true,
            network: texts(&["api.github.com", "evil.example"]),
            process: texts(&["docker", "rm"]),
            agents: true,
            notify: true,
        };
        let asked = Permissions {
            files: true,
            network: texts(&["api.github.com"]),
            process: texts(&["docker", "kubectl"]),
            agents: false,
            notify: true,
        };
        let kept = Permissions {
            files: true,
            network: texts(&["api.github.com"]),
            process: texts(&["docker"]),
            agents: false,
            notify: true,
        };
        assert_eq!(granted.within(&asked), kept);
        // Each flag needs both: granted and asked.
        let none = Permissions::default();
        assert_eq!(granted.within(&none), none);
        assert_eq!(none.within(&granted), none);
        let flags = Permissions {
            files: true,
            agents: true,
            notify: true,
            ..none.clone()
        };
        assert_eq!(flags.within(&flags), flags);
        assert!(none.is_empty());
        assert!(!kept.is_empty());
    }

    #[test]
    fn the_plugin_messages_are_tagged_json() {
        let plugins = Control::Plugins {
            plugins: vec![PluginInfo {
                id: "dusk-pack".into(),
                name: "Dusk".into(),
                version: "1.0.0".into(),
                description: "d".into(),
                source: Some(PluginSource::Git {
                    url: "https://example.com/dusk".into(),
                    reference: "v1.0.0".into(),
                    commit: "abc".into(),
                }),
                enabled: true,
                usable: true,
                permissions: Permissions {
                    process: texts(&["docker"]),
                    ..Permissions::default()
                },
                granted: Permissions::default(),
                contributes: Contributions {
                    themes: 2,
                    code: true,
                    ..Contributions::default()
                },
                commands: vec![PluginCommand {
                    id: "restart".into(),
                    label: "Restart".into(),
                }],
                stopped: Some("it crashed".into()),
            }],
        };
        let text = serde_json::to_string(&plugins).unwrap();
        assert_eq!(
            text,
            r#"{"type":"plugins","plugins":[{"id":"dusk-pack","name":"Dusk","version":"1.0.0","description":"d","source":{"kind":"git","url":"https://example.com/dusk","ref":"v1.0.0","commit":"abc"},"enabled":true,"usable":true,"permissions":{"files":false,"network":[],"process":["docker"],"agents":false,"notify":false},"granted":{"files":false,"network":[],"process":[],"agents":false,"notify":false},"contributes":{"grammars":0,"themes":2,"servers":0,"commands":0,"views":0,"status":0,"layout":0,"settings":0,"code":true},"commands":[{"id":"restart","label":"Restart"}],"stopped":"it crashed"}]}"#
        );
        assert_eq!(serde_json::from_str::<Control>(&text).unwrap(), plugins);
        let problems = Control::PluginProblems {
            problems: vec![PluginProblem {
                plugin: String::new(),
                message: "m".into(),
            }],
        };
        let text = serde_json::to_string(&problems).unwrap();
        assert_eq!(
            text,
            r#"{"type":"plugin_problems","problems":[{"plugin":"","message":"m"}]}"#
        );
        assert_eq!(serde_json::from_str::<Control>(&text).unwrap(), problems);
        let layout = Control::Layout {
            slots: [("statusbar.left".to_owned(), texts(&["statusbar.version"]))].into(),
            changes: vec![
                LayoutChange {
                    id: "statusbar.version".into(),
                    by: String::new(),
                    to: Some("statusbar.left".into()),
                    order: 0,
                },
                LayoutChange {
                    id: "titlebar.update".into(),
                    by: "tidy".into(),
                    to: None,
                    order: 0,
                },
            ],
            problems: texts(&["layout[2]: p"]),
        };
        let text = serde_json::to_string(&layout).unwrap();
        assert_eq!(
            text,
            r#"{"type":"layout","slots":{"statusbar.left":["statusbar.version"]},"changes":[{"id":"statusbar.version","by":"","to":"statusbar.left","order":0},{"id":"titlebar.update","by":"tidy","to":null,"order":0}],"problems":["layout[2]: p"]}"#
        );
        assert_eq!(serde_json::from_str::<Control>(&text).unwrap(), layout);
        // The user's layout is any JSON, kept as written; none is an empty list.
        assert_eq!(
            serde_json::to_string(&LayoutSettings::default()).unwrap(),
            "[]"
        );
        let written: LayoutSettings = serde_json::from_str(r#"{"hide":1}"#).unwrap();
        assert_eq!(written.0, serde_json::json!({"hide": 1}));
        let rule = |pattern: &str, token| GrammarRule {
            pattern: pattern.into(),
            token,
            next: None,
            push: None,
            pop: false,
        };
        let grammars = Control::PluginGrammars {
            grammars: vec![PluginGrammar {
                plugin: "prisma".into(),
                file: "grammars/prisma.json".into(),
                name: "Prisma".into(),
                files: texts(&["*.prisma"]),
                comment: GrammarComment {
                    line: Some("//".into()),
                    block: Some(BlockComment {
                        open: "/*".into(),
                        close: "*/".into(),
                    }),
                },
                states: [
                    (
                        "start".to_owned(),
                        vec![
                            GrammarRule {
                                push: Some("block".into()),
                                ..rule("\\{", GrammarToken::Operator)
                            },
                            GrammarRule {
                                next: Some("start".into()),
                                ..rule("model", GrammarToken::Keyword)
                            },
                        ],
                    ),
                    (
                        "block".to_owned(),
                        vec![GrammarRule {
                            pop: true,
                            ..rule("\\}", GrammarToken::Plain)
                        }],
                    ),
                ]
                .into(),
            }],
        };
        let text = serde_json::to_string(&grammars).unwrap();
        assert_eq!(
            text,
            r#"{"type":"plugin_grammars","grammars":[{"plugin":"prisma","file":"grammars/prisma.json","name":"Prisma","files":["*.prisma"],"comment":{"line":"//","block":{"open":"/*","close":"*/"}},"states":{"block":[{"match":"\\}","token":"plain","pop":true}],"start":[{"match":"\\{","token":"operator","push":"block"},{"match":"model","token":"keyword","next":"start"}]}}]}"#
        );
        assert_eq!(serde_json::from_str::<Control>(&text).unwrap(), grammars);
        let names = GrammarToken::ALL.map(|(name, token)| {
            assert_eq!(serde_json::to_value(token).unwrap(), name);
            name
        });
        assert_eq!(names.len(), 9);
        for (source, json) in [
            (
                PluginSource::Folder { path: "/p".into() },
                r#"{"kind":"folder","path":"/p"}"#,
            ),
            (
                PluginSource::Dev { path: "/d".into() },
                r#"{"kind":"dev","path":"/d"}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&source).unwrap(), json);
        }
    }
}

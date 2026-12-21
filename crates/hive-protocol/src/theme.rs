//! Themes from a file (30.5, `docs/spike/themes.md` §7): what the service sends the app about
//! them. The service (`hive::theme`) reads, checks and resolves every theme; the app only applies
//! a [`ResolvedTheme`]: its CSS variables as they are, its terminal palette to xterm.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The built-in dark theme (#23), the default of `appearance.theme` and `dark_theme`.
pub const ONE_DARK: &str = "one-dark";
/// The built-in light theme, the default of `appearance.light_theme`.
pub const ONE_LIGHT: &str = "one-light";
/// Hive's own dark theme (33.20, the identity of `docs/review/design/identity.md` §5): a
/// built-in beside One Dark, which stays the root of the user's themes.
pub const HIVE_DARK: &str = "hive-dark";
/// Hive's own light theme (33.20), beside One Light.
pub const HIVE_LIGHT: &str = "hive-light";
/// The `appearance.theme` that follows the system's dark or light appearance (D18.10 b), with
/// `dark_theme` and `light_theme` naming the theme of each.
pub const SYSTEM: &str = "system";

/// Whether a theme is dark or light: native controls, the window, font smoothing, CodeMirror's
/// `dark` flag, and the built-in a broken theme falls back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
}

/// One theme of the list (Settings → Appearance): the built-ins first, then the files by id, then
/// the plugins' themes by id (31.2c).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeInfo {
    /// The file's name without `.json`, or a built-in's id.
    pub id: String,
    pub name: String,
    pub appearance: Appearance,
    pub builtin: bool,
    /// How many errors the theme has (a value ignored, or the theme unusable), so the select can
    /// mark a broken one; hints and contrast warnings are not counted.
    pub problems: u32,
    /// The plugin whose theme it is (`<plugin>.<name>`, 31.2c), which Settings lists it under;
    /// `None` for a built-in or a user's.
    #[serde(default)]
    pub plugin: Option<ThemePlugin>,
}

/// The plugin a theme comes from (31.2c): its id, which groups its themes (names may repeat),
/// and its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemePlugin {
    pub id: String,
    pub name: String,
}

/// Which of a [`Control::Theme`](crate::Control::Theme)'s themes the app shows: the one of a
/// named theme's appearance, or with `system` the one of the system's appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    Dark,
    Light,
    System,
}

/// A theme ready to apply: every value checked and written by the service.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedTheme {
    /// The theme asked for, even when it fell back.
    pub id: String,
    pub name: String,
    pub appearance: Appearance,
    /// CSS custom properties (`--bg` → `#282c33`), named by the service's fixed table.
    pub vars: BTreeMap<String, String>,
    /// The ones that replace `vars` while Settings → "Diff colours" is "Colour-blind" (28.6).
    pub colorblind_vars: BTreeMap<String, String>,
    pub terminal: ThemeTerminal,
    /// The theme could not be used: this is the built-in of its appearance, `problems` says why.
    pub fallback: bool,
    /// Errors, one line each: the reason a theme fell back, or a value ignored (the parent's
    /// kept). Shown in red.
    pub problems: Vec<String>,
    /// Keys that are not theme keys, ignored.
    pub hints: Vec<String>,
    /// Pairs under WCAG AA (never refused); none for a pair a built-in accepts.
    pub warnings: Vec<ContrastWarning>,
}

/// The terminal's look: xterm's `ITheme` and search decoration colours by their xterm names
/// (`background`, `brightWhite`, `matchBackground`, …), its line height and font.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeTerminal {
    pub colors: BTreeMap<String, String>,
    pub line_height: f64,
    pub font_family: String,
    pub font_size: f64,
}

/// A pair of colours under its WCAG AA threshold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContrastWarning {
    /// The theme key of the text or mark (`colors.text-2`).
    pub text: String,
    /// The theme key of what it is on; layers composited in order are joined by ` + `
    /// (`colors.bg + diff.added-line`).
    pub background: String,
    /// The ratio, rounded to two decimals; `None` when the background is translucent, which
    /// cannot be judged.
    pub ratio: Option<f64>,
    /// 4.5 for text, 3 for large text and marks.
    pub needs: f64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppearanceSettings, Control, DiffColors};

    #[test]
    fn the_theme_settings_are_ids_with_the_built_ins_by_default() {
        let defaults = AppearanceSettings::default();
        assert_eq!(
            (defaults.theme.as_str(), defaults.dark_theme.as_str()),
            (ONE_DARK, ONE_DARK)
        );
        assert_eq!(defaults.light_theme, ONE_LIGHT);
        assert_eq!(defaults.diff_colors, DiffColors::Standard);
        // Any id reads: whether the theme is there is the service's to say.
        let read: AppearanceSettings =
            serde_json::from_str(r#"{"theme":"system","dark_theme":"dusk"}"#).unwrap();
        assert_eq!(
            (
                read.theme.as_str(),
                read.dark_theme.as_str(),
                read.light_theme.as_str()
            ),
            (SYSTEM, "dusk", ONE_LIGHT)
        );
        assert!(serde_json::from_str::<AppearanceSettings>(r#"{"theme":1}"#).is_err());
    }

    #[test]
    fn the_theme_messages_are_tagged_json() {
        let themes = Control::Themes {
            themes: vec![ThemeInfo {
                id: "dusk".into(),
                name: "Dusk".into(),
                appearance: Appearance::Light,
                builtin: false,
                problems: 2,
                plugin: Some(ThemePlugin {
                    id: "dusk-pack".into(),
                    name: "Dusk Pack".into(),
                }),
            }],
            problems: vec!["p".into()],
        };
        let text = serde_json::to_string(&themes).unwrap();
        assert_eq!(
            text,
            r#"{"type":"themes","themes":[{"id":"dusk","name":"Dusk","appearance":"light","builtin":false,"problems":2,"plugin":{"id":"dusk-pack","name":"Dusk Pack"}}],"problems":["p"]}"#
        );
        assert_eq!(serde_json::from_str::<Control>(&text).unwrap(), themes);
        let theme = ResolvedTheme {
            id: "dusk".into(),
            name: "Dusk".into(),
            appearance: Appearance::Dark,
            vars: [("--bg".to_string(), "#000000".to_string())].into(),
            colorblind_vars: BTreeMap::new(),
            terminal: ThemeTerminal {
                colors: [("brightWhite".to_string(), "#ffffff".to_string())].into(),
                line_height: 1.2,
                font_family: "monospace".into(),
                font_size: 13.0,
            },
            fallback: false,
            problems: vec![],
            hints: vec!["h".into()],
            warnings: vec![ContrastWarning {
                text: "colors.text".into(),
                background: "colors.bg + diff.hunk".into(),
                ratio: None,
                needs: 4.5,
            }],
        };
        let message = Control::Theme {
            shown: Shown::Dark,
            dark: Some(Box::new(theme)),
            light: None,
        };
        let text = serde_json::to_string(&message).unwrap();
        assert_eq!(
            text,
            r##"{"type":"theme","shown":"dark","dark":{"id":"dusk","name":"Dusk","appearance":"dark","vars":{"--bg":"#000000"},"colorblind_vars":{},"terminal":{"colors":{"brightWhite":"#ffffff"},"line_height":1.2,"font_family":"monospace","font_size":13.0},"fallback":false,"problems":[],"hints":["h"],"warnings":[{"text":"colors.text","background":"colors.bg + diff.hunk","ratio":null,"needs":4.5}]}}"##
        );
        assert_eq!(serde_json::from_str::<Control>(&text).unwrap(), message);
        let system = r#"{"type":"theme","shown":"system"}"#;
        assert_eq!(
            serde_json::from_str::<Control>(system).unwrap(),
            Control::Theme {
                shown: Shown::System,
                dark: None,
                light: None
            }
        );
        assert_eq!(Appearance::default(), Appearance::Dark);
    }
}

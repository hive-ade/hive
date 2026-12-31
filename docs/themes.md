# Themes

Hive ships four themes: **Hive Dark** and **Hive Light**, its own, which a new install starts on, and **One Dark** and **One Light**. An install that already has a settings file keeps the theme it shows. You can make your own: a theme is a small JSON file that names a theme to start from and sets only what it changes. Colors, the terminal's palette, fonts, text sizes, spacing, row heights, radii and border widths are all theme keys. Hive applies a theme file as soon as you save it.

## Where themes live

Your themes are the `*.json` files of the `themes` folder beside Hive's `settings.json`:

- macOS, and Windows with the service in WSL: `~/.hive/themes` (`$HIVE_HOME/themes` when `HIVE_HOME` is set);
- Windows with the service on Windows: `%APPDATA%\hive\themes`.

The service makes the folder when it starts. Themes belong to this computer, like the settings: a remote host's themes are never read, and teammates on a shared Hive never see yours.

A theme's **id** is its file name without `.json`: lower case letters, digits, `.`, `_` and `-`, starting with a letter or a digit, at most 64 characters (`dusk.json` is the theme `dusk`). Other files in the folder are not themes:

- a `.json` file whose name is not an id (`Dusk.json`) is listed as a problem under the Theme setting;
- `one-dark.json`, `one-light.json`, `hive-dark.json` and `hive-light.json` are refused: those ids are the built-ins';
- hidden files and files not ending in `.json` are ignored;
- only the first 64 themes, by id, are read; the rest are named in a problem.

### Themes from plugins

A plugin in use (enabled, with every check passed) may bring themes: its `themes/<name>.json` files are theme files exactly as these, and each is the theme `<plugin>.<name>` (the plugin `dusk-pack`'s `themes/dawn.json` is `dusk-pack.dawn`), which fits the 64 characters of an id. A file of yours with the same id (`dusk-pack.dawn.json`) wins: the plugin's theme is left out, with a problem naming both. A plugin's theme may extend a built-in, one of yours, or another theme of the same plugin by its whole id, never another plugin's; one of yours may extend a plugin's. At most 64 plugins' themes are read. When the plugin is removed or turned off, a setting naming one of its themes shows the fallback with "no plugin in use has the theme dusk-pack.dawn", as a deleted file does. While the plugins are read at start (at most a second), the app waits for them, so a plugin's theme in the settings never shows its fallback for that moment.

### From the app

Settings → Appearance:

- **Theme**: System, the built-ins, your themes, then each plugin's themes under the plugin's name and id ("Dusk Pack (dusk-pack)"), each with its appearance and its problems ("Dusk (dark)", "Broken (dark, 1 problem)"). With **System**, two more selects pick the **Dark theme** and the **Light theme** (see [Dark, light and System](#dark-light-and-system)).
- **New theme…** asks for a name and writes a new file that extends the theme shown (its built-in when the theme shown can't be used), then opens it in your default app for JSON files. The id is the name's letters and digits in lower case, joined by `-` ("My Dusk" is `my-dusk.json`). The file starts as:

  ```json
  {
    "name": "My Dusk",
    "extends": "one-dark",
    "colors": {}
  }
  ```

  Hive never writes over a file that exists, and does not switch to the new theme: pick it in Theme once you have changed something.
- **Edit theme** (one of your themes is shown, not a built-in or a plugin's) opens its file in your default app for JSON files.
- **Open themes folder** opens the folder in the Finder (the Explorer on Windows).

Under the selects, Settings shows the theme's problems (red), its hints and its contrast warnings. In a remote space the buttons are hidden, and so are the palette's Edit current and Open folder: the themes are this computer's.

The command palette has the same: **Theme: Select…** (each theme is shown as the arrow keys reach it; Esc puts the one before back), **Theme: Edit current** and **Theme: Open folder**.

## The file

A theme file is one JSON object (no comments, no trailing commas), at most 64 KiB, a regular file (a link is never followed). Its top level:

| Key | Value | Meaning |
|---|---|---|
| `name` | text, 1–64 characters, no control characters | Shown in Settings and the palette. Default: the id |
| `appearance` | `"dark"` or `"light"` | Required without `extends`; inherited from the parent otherwise. Sets the native controls and scrollbars, the window's look, the font smoothing, the editor's dark or light mode, and which built-in is shown when the theme can't be used |
| `extends` | a theme id | The theme this one starts from: a built-in (`one-dark`, `one-light`, `hive-dark`, `hive-light`) or another of your files. Unset: One Dark or One Light, as `appearance` says |
| `$schema` | anything | Ignored, for editors that read it |

Every other top-level key is a section (`colors`, `syntax`, `terminal`, …), an object of keys. A theme sets only the keys it changes; every other key is its parent's, key by key (a section is merged, never replaced), down to a built-in. So every theme is complete, and this is a whole theme:

```json
{ "appearance": "light", "colors": { "accent": "#3d5bcc" } }
```

Up to 8 of your themes may extend each other in a chain, the built-in at its root not counted.

Nested keys are written as nested objects: `fonts.code.size` is `"fonts": { "code": { "size": 13 } }`, and `colorblind.diff.added` is `"colorblind": { "diff": { "added": "#85beff" } }`.

### Values

- **Color:** `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`, any case. Named colors, `rgb()`, `hsl()` and `color-mix()` are refused. A few keys take an **opaque** color only (no transparency, or an alpha of `ff`): they say so below.
- **Pixels:** a number, whole or with one decimal (`12.5`), within the key's range.
- **Font family:** a comma-separated list, at most 256 bytes, of names that are either bare (letters, digits, spaces and `-`) or quoted (`"IBM Plex Sans"`). Quoted names can't hold quotes, backslashes or `;{}<>`. The app applies a family only when it is made of ASCII letters, digits, spaces and `.,'"-`, so a name with other letters or `_` is dropped there. A theme can only name fonts: Hive's own (IBM Plex Sans, IBM Plex Mono, Hive Mono, Symbols Nerd Font, Twemoji for a terminal and Twemoji Text for `code`) or ones installed on the computer. A font that is not installed falls through the list, as in CSS.
- **Line height** (the terminal's): a number from 1 to 2, with at most two decimals.
- **Syntax style:** a color, or an object `{ "color": <color>, "italic": true|false, "bold": true|false }` that sets only the fields it names. A plain color keeps the parent's italic and bold.

No references and no arithmetic: a value is always a literal, never another key's name.

## Every key

Each key sets one CSS variable of the app (`colors.bg` sets `--bg`), or a field of the terminal. Their values in the built-ins are in [One Dark's file](../crates/hive/themes/one-dark.json), [One Light's](../crates/hive/themes/one-light.json), [Hive Dark's](../crates/hive/themes/hive-dark.json) and [Hive Light's](../crates/hive/themes/hive-light.json); the [UI reference](ui-reference.md) shows where each variable is used.

### `colors`

| Key | CSS variable | Colors |
|---|---|---|
| `colors.bg` | `--bg` | Terminal and editor background, the active tab, text fields, the window behind the page |
| `colors.panel` | `--panel` | Tab bar, right panel, dialogs; the sidebar too while `colors.window` is unset |
| `colors.bar` | `--bar` | Title bar, status bar |
| `colors.window` | `--window` | The frame: the sidebar and the window behind the panes (34.1); the title bar and the status bar stay `colors.bar`, the same colour in Hive's pair. Unset in the whole chain: `colors.panel` (the sidebar's surface, as before). A theme that extends Hive Dark or Hive Light inherits theirs (their bar's colour): one that sets `colors.bar` or `colors.panel` sets `colors.window` too to move the frame with them |
| `colors.pane` | `--pane` | The pane where the work is (terminals, editor, the side panel's views), in Hive's own look; nothing reads it yet (the Stage 34–37 passes will). Unset in the whole chain: `colors.bg` |
| `colors.raised` | `--raised` | What floats over the pane (menus, dialogs, toasts, tooltips), in Hive's own look; nothing reads it yet (the Stage 34–37 passes will). Unset in the whole chain: `colors.panel` |
| `colors.hover` | `--hover` | Rows and buttons under the pointer, outside the frame. In the title bar, the sidebar and the status bar (their rows and buttons, not what opens from them), hover and selection are steps of `colors.text` over the frame, 4 %, 8 % and 12 %, in every theme (34.1) |
| `colors.selected` | `--selected` | The selected row and an active icon button outside the frame, scrollbar thumbs |
| `colors.selected-hover` | `--selected-hover` | A selected-colored button under the pointer; a scrollbar thumb under the pointer |
| `colors.border` | `--border` | Borders |
| `colors.border-subtle` | `--border-subtle` | Inner separators |
| `colors.tree-line` | `--tree-line` | The subagent tree's lines, Claude Code's box borders |
| `colors.focus` | `--focus` | The focus ring, resize handles. Unset in the whole chain: `colors.accent` (the built-in themes set none, so their ring is their accent) |
| `colors.accent` | `--accent` | The primary action, links, the bar beside commented lines |
| `colors.accent-hover` | `--accent-hover` | The primary button under the pointer |
| `colors.accent-disabled` | `--accent-disabled` | A disabled primary button |
| `colors.on-accent` | `--on-accent` | Text on the primary button |
| `colors.on-accent-border` | `--on-accent-border` | A key chip's border on the primary button |
| `colors.text` | `--text` | Text |
| `colors.text-2` | `--text-2` | Secondary text |
| `colors.text-3` | `--text-3` | Tertiary text |
| `colors.text-4` | `--text-4` | Separators, line numbers, key chip borders |
| `colors.close-hover` | `--close-hover` | The window's close button under the pointer |
| `colors.on-close-hover` | `--on-close-hover` | Its cross |
| `colors.danger-hover` | `--danger-hover` | A danger button under the pointer |
| `colors.warning-surface` | `--warning-surface` | The editor's conflict banner |
| `colors.warning-border` | `--warning-border` | Its border |
| `colors.warning` | `--warning` | A warning that is not about an agent: its text, icon, the usage ring's warning, a settings badge, an editor diagnostic's warning. Unset in the whole chain: `git.modified` |
| `colors.pending` | `--pending` | A wait that is not an agent's: the connection's dot while connecting, a pull request's checks running, a paused progress. Unset in the whole chain: `git.modified` |
| `colors.progress` | `--progress` | A program's progress on its terminal's tab. Unset in the whole chain: `git.renamed` |
| `colors.connected` | `--connected` | The connection's dot while connected. Unset in the whole chain: `git.added` |
| `colors.error` | `--error` | A refused value: a field's error, its invalid field, a menu's danger item. Unset in the whole chain: `git.deleted` |
| `colors.merged` | `--merged` | A merged pull request. Unset in the whole chain: `states.subagents` |
| `colors.match` | `--match` | Search matches highlighted in lists |
| `colors.active-line` | `--active-line` | The editor's cursor line (keep it translucent, so a selection under it shows) |
| `colors.editor-selection` | `--editor-selection` | Selected text in the editor and the viewers |
| `colors.backdrop` | `--backdrop` | Behind a modal dialog, drawn at 78 % of its own opacity (30 % behind Settings, where a change shows as it is made). Unset in the whole chain: `colors.panel`, as `colors.window` |
| `colors.shadow` | `--shadow` | The shadow of dialogs, popovers and toasts |
| `colors.shadow-picker` | `--shadow-picker` | The worktree picker's shadow |
| `colors.shadow-toast` | `--shadow-toast` | The terminal search bar's shadow |

The editor's cursor takes `colors.accent`.

### `states` and `git`

| Key | CSS variable | Colors |
|---|---|---|
| `states.permission` | `--state-permission` | An agent waiting for permission, plan approval or your answer |
| `states.error` | `--state-error` | An agent stopped by an error |
| `states.you` | `--state-you` | An agent you interrupted |
| `states.working` | `--state-working` | A working agent |
| `states.subagents` | `--state-subagents` | An agent whose subagents are working |
| `states.idle` | `--state-idle` | An agent done and waiting |
| `states.ended` | `--state-ended` | An agent whose session ended |
| `states.amber` | `--amber` | The state cell's fill when an agent needs you (permission, plan, question, waiting for you). Unset in the whole chain: `states.permission` |
| `states.amber-edge` | `--amber-edge` | That cell's edge, and an amber mark on a surface. Unset in the whole chain: `states.permission` |
| `states.amber-hover` | `--amber-hover` | That fill under the pointer. Unset in the whole chain: `states.permission` |
| `states.amber-ink` | `--amber-ink` | What is drawn on the amber cell (the dash, the lines, the "?"). Unset in the whole chain: `presence.ink` |
| `states.error-ink` | `--error-ink` | What is drawn on the error cell. Unset in the whole chain: `presence.ink` |
| `git.modified` | `--git-modified` | Git's modified status (the file lists and the editor's gutter use `diff.modified`); search matches in the editor and in tables |
| `git.added` | `--git-added` | Git's added status; a pull request's passing checks, an open pull request, a command that succeeded, a running script, a copied code block |
| `git.deleted` | `--git-deleted` | Git's deleted status; a pull request's failing checks, a closed pull request, a command or a progress that failed, an error that is not an agent's (a toast, a list's, a plugin's, the lost connection, an editor diagnostic), a danger button |
| `git.renamed` | `--git-renamed` | Git's renamed status (the file lists use `diff.renamed`); a file changed since seen, an editor diagnostic's information |

The state colors are the icons and dots of the agents everywhere but the menu bar, whose icon keeps fixed colors, and nothing else: what is not about an agent takes the `colors` keys above (`warning`, `pending`, `progress`, `connected`, `error`, `merged`) or the `git` colors (a command or a check that passed or failed, an open or closed pull request, a file changed since seen, search matches, an editor diagnostic), so amber means only an agent that needs you (33.20). The state cell's keys (`states.amber`, `amber-edge`, `amber-hover`, `amber-ink`, `error-ink`) are for the state cell Hive's pair draws; until it is drawn nothing reads them, and a theme can set them ahead. Hive Dark and Hive Light draw the states in three colors (neutral, amber when an agent needs you, red when one failed); a theme on One Dark or One Light, or on none, shows them in its own colors, and Settings says so under the Theme select in one line, a hint.

### `diff`

| Key | CSS variable | Colors |
|---|---|---|
| `diff.added` | `--diff-added` | Added: status letters, names and counts in the file lists, the editor's change gutter, the merge view's gutter |
| `diff.modified` | `--diff-modified` | Modified, as above |
| `diff.removed` | `--diff-removed` | Removed, as above |
| `diff.renamed` | `--diff-renamed` | Renamed, as above |
| `diff.added-line` | `--diff-added-line` | An added line's background (translucent, over `colors.bg`) |
| `diff.added-text` | `--diff-added-text` | The changed words of an added line, over its background |
| `diff.removed-line` | `--diff-removed-line` | A removed line's background |
| `diff.removed-text` | `--diff-removed-text` | The changed words of a removed line |
| `diff.moved` | `--diff-moved` | The label over a block of lines that moved: neither added nor removed (37.16) |
| `diff.moved-line` | `--diff-moved-line` | A moved line's background, on the side it left and on the one it came to |
| `diff.hunk` | `--diff-hunk` | The collapsed unchanged lines' background |
| `diff.hunk-text` | `--diff-hunk-text` | Their text |
| `diff.comment` | `--diff-comment` | A comment on an added, removed or moved line, where `syntax.comment` can be too quiet. Unset, `syntax.comment` |

### `colorblind`

Used in place of the `diff` and `git` keys when Settings → Appearance → Diff colors is **Color-blind**. A key left unset keeps the standard one's value. Every built-in sets the `colorblind.diff` keys (blue for added, orange for removed; the grey of `diff.moved` stays) and leave `colorblind.git` unset, so a theme that changes `diff.added` and wants its own color-blind palette sets `colorblind.diff.added` too.

| Key | Replaces |
|---|---|
| `colorblind.diff.added` | `--diff-added` |
| `colorblind.diff.modified` | `--diff-modified` |
| `colorblind.diff.removed` | `--diff-removed` |
| `colorblind.diff.renamed` | `--diff-renamed` |
| `colorblind.diff.added-line` | `--diff-added-line` |
| `colorblind.diff.added-text` | `--diff-added-text` |
| `colorblind.diff.removed-line` | `--diff-removed-line` |
| `colorblind.diff.removed-text` | `--diff-removed-text` |
| `colorblind.diff.moved` | `--diff-moved` |
| `colorblind.diff.moved-line` | `--diff-moved-line` |
| `colorblind.diff.hunk` | `--diff-hunk` |
| `colorblind.diff.hunk-text` | `--diff-hunk-text` |
| `colorblind.git.modified` | `--git-modified` |
| `colorblind.git.added` | `--git-added` |
| `colorblind.git.deleted` | `--git-deleted` |
| `colorblind.git.renamed` | `--git-renamed` |

### `syntax`

Code in the editor, the diff and the Markdown preview. Each group is a syntax style: a color, or `{ "color", "italic", "bold" }`. The color sets `--syn-<group>`; italic sets `--syn-<group>-style` (`italic` or `normal`) and bold `--syn-<group>-weight` (`bold` or `normal`). Unset, italic and bold are off.

| Color | Italic | Bold | Colors |
|---|---|---|---|
| `syntax.keyword` | `syntax.keyword.italic` | `syntax.keyword.bold` | Keywords |
| `syntax.name` | `syntax.name.italic` | `syntax.name.bold` | Names: variables, properties, macros, characters; Markdown headings |
| `syntax.function` | `syntax.function.italic` | `syntax.function.bold` | Function names, labels |
| `syntax.constant` | `syntax.constant.italic` | `syntax.constant.bold` | Constants, standard names, booleans, atoms, CSS colors |
| `syntax.type` | `syntax.type.italic` | `syntax.type.bold` | Types, classes, numbers, namespaces, annotations, modifiers, `self` |
| `syntax.operator` | `syntax.operator.italic` | `syntax.operator.bold` | Operators, URLs, escapes, regular expressions |
| `syntax.comment` | `syntax.comment.italic` | `syntax.comment.bold` | Comments and meta; links in Markdown source |
| `syntax.string` | `syntax.string.italic` | `syntax.string.bold` | Strings, inserted text |
| `syntax.plain` | `syntax.plain.italic` | `syntax.plain.bold` | Definitions, separators, and the editor's text outside any token |
| `syntax.invalid` | `syntax.invalid.italic` | `syntax.invalid.bold` | Invalid code |

### `presence`

The avatars of the people on a shared Hive: each person gets one of eight colors.

| Key | CSS variable | Colors |
|---|---|---|
| `presence.0` | `--presence-0` | Avatar color 1 |
| `presence.1` | `--presence-1` | Avatar color 2 |
| `presence.2` | `--presence-2` | Avatar color 3 |
| `presence.3` | `--presence-3` | Avatar color 4 |
| `presence.4` | `--presence-4` | Avatar color 5 |
| `presence.5` | `--presence-5` | Avatar color 6 |
| `presence.6` | `--presence-6` | Avatar color 7 |
| `presence.7` | `--presence-7` | Avatar color 8 |
| `presence.ink` | `--presence-ink` | The initials on every avatar |

### `terminal`

The terminal's colors go to the terminal itself (xterm's theme), not to CSS variables.

| Key | Terminal field | Sets |
|---|---|---|
| `terminal.background` | `background` | Background. Unset in the whole chain: `colors.bg` |
| `terminal.foreground` | `foreground` | Text. Unset in the whole chain: `colors.text` |
| `terminal.cursor` | `cursor` | The cursor |
| `terminal.cursor-accent` | `cursorAccent` | The character under a block cursor. Unset in the whole chain: `colors.bg` |
| `terminal.selection` | `selectionBackground` | Selected text's background |
| `terminal.scrollbar` | `scrollbarSliderBackground` | The scrollbar |
| `terminal.scrollbar-hover` | `scrollbarSliderHoverBackground`, `scrollbarSliderActiveBackground` | The scrollbar under the pointer and while dragged |
| `terminal.black` | `black` | ANSI black |
| `terminal.red` | `red` | ANSI red |
| `terminal.green` | `green` | ANSI green |
| `terminal.yellow` | `yellow` | ANSI yellow |
| `terminal.blue` | `blue` | ANSI blue |
| `terminal.magenta` | `magenta` | ANSI magenta |
| `terminal.cyan` | `cyan` | ANSI cyan |
| `terminal.white` | `white` | ANSI white |
| `terminal.bright-black` | `brightBlack` | ANSI bright black |
| `terminal.bright-red` | `brightRed` | ANSI bright red |
| `terminal.bright-green` | `brightGreen` | ANSI bright green |
| `terminal.bright-yellow` | `brightYellow` | ANSI bright yellow |
| `terminal.bright-blue` | `brightBlue` | ANSI bright blue |
| `terminal.bright-magenta` | `brightMagenta` | ANSI bright magenta |
| `terminal.bright-cyan` | `brightCyan` | ANSI bright cyan |
| `terminal.bright-white` | `brightWhite` | ANSI bright white |
| `terminal.search-match` | `matchBackground` | A search match. Opaque only |
| `terminal.search-match-active` | `activeMatchBackground` | The current search match. Opaque only |
| `terminal.search-match-border` | `activeMatchBorder` | The current match's outline. Opaque only |
| `terminal.search-ruler` | `matchOverviewRuler` | A match's mark beside the scrollbar. Opaque only |
| `terminal.search-ruler-active` | `activeMatchColorOverviewRuler` | The current match's mark. Opaque only |
| `terminal.line-height` | `lineHeight` | The line height, 1 to 2 |

The three linked keys follow the color only while no theme in the chain sets them, so a theme that changes `colors.bg` gets a matching terminal without saying so.

### `fonts`

| Key | Sets | Range |
|---|---|---|
| `fonts.ui.family` | `--font-sans`: the interface's text | |
| `fonts.ui-mono.family` | `--font-mono`: worktree, branch and tab names, text fields | |
| `fonts.code.family` | `--font-code`: the editor's text | |
| `fonts.code.size` | `--fs-code` | 8–32 px |
| `fonts.code.line-height` | `--lh-code` | 10–48 px |
| `fonts.terminal.family` | The terminal's font | |
| `fonts.terminal.size` | The terminal's font size | 8–32 px |

Settings → Terminal → Font family and Font size override the theme's terminal font; leave them empty to use the theme's. On macOS ⌘0 puts the terminal's size back to the setting's, or the theme's.

### `text`

| Key | CSS variable | Range |
|---|---|---|
| `text.title` | `--fs-title`: empty-state titles | 8–32 px |
| `text.body` | `--fs-body`: the interface's text | 8–32 px |
| `text.small` | `--fs-small`: labels, metadata, bars, hints | 8–32 px |
| `text.mono` | `--fs-mono`: worktree and branch names, tabs, text fields | 8–32 px |
| `text.meta` | `--fs-meta`: times, row badges | 8–32 px |
| `text.kbd` | `--fs-kbd`: key chips | 8–32 px |
| `text.button-small` | `--fs-button-small`: small buttons, segmented controls | 8–32 px |
| `text.body-line-height` | `--lh-body`: the interface text's line height | 10–48 px |

### `space`

The spacing scale: paddings, margins and gaps.

| Key | CSS variable | Range |
|---|---|---|
| `space.1` | `--space-1` | 0–48 px |
| `space.2` | `--space-2` | 0–48 px |
| `space.3` | `--space-3` | 0–48 px |
| `space.4` | `--space-4` | 0–48 px |
| `space.5` | `--space-5` | 0–48 px |
| `space.6` | `--space-6` | 0–48 px |
| `space.7` | `--space-7` | 0–48 px |
| `space.8` | `--space-8` | 0–48 px |

### `sizes`

Heights. Panel widths are not here: you drag them.

| Key | CSS variable | Range |
|---|---|---|
| `sizes.bar` | `--bar-h`: title bar, tab bar, panel headers | 24–64 px |
| `sizes.status` | `--status-h`: status bar | 16–48 px |
| `sizes.row-project` | `--row-project-h`: a project's row | 14–64 px |
| `sizes.row-worktree` | `--row-worktree-h`: a worktree's row | 14–64 px |
| `sizes.row-file` | `--row-file-h`: a file's row | 14–64 px |
| `sizes.row-picker` | `--row-picker-h`: a row of the worktree picker | 14–64 px |
| `sizes.row-branch` | `--row-branch-h`: a branch list's row | 14–64 px |
| `sizes.row-subagent` | `--row-subagent-h`: a subagent's line | 14–64 px |
| `sizes.button` | `--button-h`: primary and secondary buttons | 14–64 px |
| `sizes.button-ghost` | `--button-ghost-h`: ghost buttons | 14–64 px |
| `sizes.field` | `--field-h`: text fields and selects | 14–64 px |

### `radius`

| Key | CSS variable | Range |
|---|---|---|
| `radius.sm` | `--radius-sm`: key chips, checkboxes, branch rows | 0–16 px |
| `radius.base` | `--radius`: buttons, text fields | 0–16 px |
| `radius.md` | `--radius-md`: cards, Claude Code's boxes | 0–16 px |
| `radius.lg` | `--radius-lg`: dialogs, the worktree picker | 0–16 px |

### `borders`

| Key | CSS variable | Range |
|---|---|---|
| `borders.width` | `--border-w`: every border | 0–3 px |
| `borders.focus-width` | `--focus-w`: the focus ring's thickness (2 in the built-in themes) | 1–3 px |

## When something is wrong

A theme never crashes Hive or leaves a blank window: the built-ins are compiled in. A mistake has one of two effects.

**A bad value** (a color that is not one, a size out of its range) is ignored: that key keeps its parent's value and the rest of the theme applies. Settings shows a problem, e.g.

> dusk.json: colors.accent must be a color like #rrggbb (got "gold")

A `name` that is too long or empty is a problem too: the theme is then named by its id. A section that is not an object (`"colors": "#000"`) is one problem.

**A file that can't be used** shows the built-in of its appearance (when that is not known either: One Dark, or with System the built-in of the slot) and says why, in Settings and once as a notice:

> dusk cannot be used: dusk.json line 4, column 12: expected `,` or `}`. Showing One Dark.

(The theme is named by its id there: a file that is not JSON has no name to read.)

That happens when the file is not JSON or not an object, is larger than 64 KiB, is a link or can't be read; when `appearance` is not `"dark"` or `"light"`, or is missing without `extends`; when `extends` is not an id, names no theme, or names one that can't be used; when themes extend each other in a circle, or more than 8 deep. The setting is kept, so fixing the file brings the theme back.

**An unknown key** (`colors.bgg`) changes nothing and is listed as a hint, so a typo does not go unseen:

> dusk.json: colors.bgg is not a theme key

A theme that is not on Hive Dark or Hive Light (One Dark, One Light, or one of yours on them) also gets one hint, never a refusal: Hive's own colors come with its pair, and this theme shows the states in its own.

Settings lists at most 32 problems and 32 hints of a file, and quotes at most 80 characters of it.

## Contrast checks

Hive checks the theme's colors against WCAG 2 AA and lists what falls short under the theme in Settings ("3 contrast warnings", each with its pair, its ratio and the ratio it needs). A warning never stops a theme from applying.

| Needs | Pairs |
|---|---|
| 4.5:1 | `colors.text` and `colors.text-2` on `colors.bg`, `colors.panel`, `colors.bar`, `colors.window`, `colors.hover` and `colors.selected`; `colors.on-accent` on `colors.accent`, on `colors.merged` and on `diff.added` and `diff.removed` (a pull request's labels); `terminal.foreground` on `terminal.background`; `colors.text` on each diff line background and on its changed words (over `colors.bg`); `diff.moved` on `diff.moved-line`; `diff.added`, `diff.modified`, `diff.removed` and `diff.renamed` on `colors.bg`, `colors.panel`, `colors.hover` and `colors.selected`; the same diff pairs with the `colorblind` colors; each `syntax` color on `colors.bg`; `presence.ink` on each `presence` color |
| 3:1 | `colors.text-3` on `colors.bg`, `colors.panel` and `colors.window`; each `states` color (not the state cell's `amber`, `amber-hover` and inks) and each `git` color on `colors.panel` and `colors.window`; `states.amber-edge` on `colors.panel` and `colors.window`; `states.amber-ink` on `states.amber` and `states.amber-hover`; `states.error-ink` on `states.error`; `diff.hunk-text` on `diff.hunk` (over `colors.bg`); `colors.focus` on `colors.bg`; `colors.warning`, `colors.pending`, `colors.progress`, `colors.connected`, `colors.error` and `colors.merged` on `colors.panel` |

The pairs on `colors.window` are checked only when it is not `colors.panel`'s color (unset, it is): the panel's pairs already say it.

Not checked: `colors.text-4` (separators and line numbers), borders and lines, the terminal's 16 ANSI colors (programs choose them). Translucent text is laid over its surface first. A translucent surface can't be judged without what is under it: a pair on one (other than the diff's line backgrounds and `diff.hunk`, which are laid over `colors.bg`) gets a warning shown as "translucent". The ratio shown is rounded down, so a failing pair never reads as passing.

One Light, Hive Dark and Hive Light pass every check. One Dark keeps three pairs as they are, its look being Hive's reference, and they give no warning while both colors are still One Dark's: `colors.text-2` on `colors.selected`, and `syntax.name` and `syntax.comment` on `colors.bg`.

## Live reload

Hive watches the themes folder. Save a theme file and the change shows within a moment (Hive waits for 150 ms without a change, at most one second, so an editor's burst of writes is read once), on the interface, the open terminals and the editor. A change that alters nothing visible sends nothing. Adding, removing or renaming a file updates the Theme select.

A theme file deleted while in use shows the built-in of its appearance with the reason ("dusk cannot be used: there is no dusk.json in ~/.hive/themes. Showing One Dark."); the setting keeps naming it (Settings shows "dusk (missing)"), so putting the file back brings it back.

The settings file is not watched: choose a theme in Settings or the palette.

## Dark, light and System

`settings.json`'s `appearance` holds three theme ids:

- `theme`: the theme shown, or `"system"` to follow the system's appearance (default `one-dark`);
- `dark_theme`: the theme shown with System while the system is dark (default `one-dark`);
- `light_theme`: the theme shown with System while the system is light (default `one-light`).

A new install, where Hive has never run, starts on `hive-dark`, `hive-dark` and `hive-light`, and Hive writes a settings file naming just those three, so they stay. An install that has run keeps what its file says, and with no settings file the defaults above.

With System, Hive switches between the two as soon as the system's appearance changes. Settings saves only an id that names a theme (a built-in or one of your files, usable or not).

## A worked example

Dusk is One Dark with a deeper background, a focus ring of its own blue, a gold accent, upright comments, bold keywords, a taller terminal line and rounder dialogs. Save it as `~/.hive/themes/dusk.json`:

```json
{
  "name": "Dusk",
  "extends": "one-dark",
  "colors": {
    "bg": "#1e2127",
    "panel": "#23272e",
    "bar": "#2c313a",
    "focus": "#5578b5",
    "accent": "#e5c07b",
    "accent-hover": "#ecd09a"
  },
  "syntax": {
    "comment": { "color": "#8b919c", "italic": false },
    "keyword": { "color": "#c678dd", "bold": true }
  },
  "terminal": {
    "cursor": "#e5c07b",
    "line-height": 1.3
  },
  "radius": { "md": 8, "lg": 12 }
}
```

What each part does:

- `"extends": "one-dark"`: every key Dusk does not set is One Dark's, and so is its appearance (dark).
- `colors.bg`, `panel` and `bar` darken the three surfaces. The terminal's background and the character under its cursor follow `colors.bg`, since neither Dusk nor One Dark sets `terminal.background` or `terminal.cursor-accent`.
- `colors.focus` gives the focus ring a blue of its own. Without it the ring would be gold: a theme that sets no `colors.focus`, as One Dark, has its ring in `colors.accent`, here Dusk's.
- `colors.accent` and `accent-hover` turn the primary button and the links gold. One Dark's `on-accent` (#1f2329) stays the button's text and still passes 4.5:1 on the gold.
- `syntax.comment` sets the color and turns italic off (One Dark's comments are italic); `syntax.keyword` keeps One Dark's keyword color and makes it bold.
- `terminal.cursor` matches the accent; `terminal.line-height` spaces the terminal's lines.
- `radius.md` and `radius.lg` round the cards and dialogs more.

Pick it in Settings → Appearance → Theme, as "Dusk (dark)". Now change `"accent"` to `"gold"` and save: Settings shows "dusk.json: colors.accent must be a color like #rrggbb (got "gold")" and the accent goes back to One Dark's blue while the rest of Dusk stays. Put the color back and it is gold again.

A light version needs only what differs from One Light:

```json
{ "name": "Dawn", "extends": "one-light", "colors": { "accent": "#a0522d", "accent-hover": "#8b4513" } }
```

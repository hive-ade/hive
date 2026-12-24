# The design system, measured (33.1)

What the code draws with, measured against `docs/ui-reference.md` (the tokens' reference) and `docs/prototype/` (#32), with every value that was off its scale put on it. Every padding, margin, gap, font size and weight, radius, border and outline width, shadow, duration and colour of `src/styles.css` now comes from a token, and so does every token a rule defines for itself; `src/tokens.test.ts` keeps it so, and a later change that writes one of these raw fails `bun test`. Widths, heights, line heights and offsets are not guarded: a fixed width of a dialog or a column is that element's own and stays written in its rule.

Tokens live in two `:root` blocks of `src/styles.css`: the first holds the keys a theme sets (One Dark's values, `src/theme.test.ts` keeps it equal to the service's One Dark; every key is in `docs/themes.md`); the second holds the measures no theme sets (named layout sizes, elevations, durations). The inventory of screens and states is [inventory.md](inventory.md).

## How it was measured

- **Style sheet:** `src/tokens.test.ts` parses `src/styles.css` (every declaration with its selector and line) and lists every value that is not a token: paddings, margins and gaps; font sizes and weights (`bold` only in code, Hive Mono's); radii; border, outline and shadow geometry; transition and animation durations; colours; and a raw length in a token a rule defines for itself (outside the two `:root`s). Widths, heights, line heights and offsets are left out. At the start of 33.1 it listed 148 declarations, three tokens used but never defined (two set from code, one dead fallback) and four icon sizes off the scale; now none.
- **Components:** the inline `style` of every component (`grep style={{ src`) and every icon's `size`.
- **Colours:** the contrast of each text colour on each surface, in both themes, with `src/contrast.ts` (WCAG 2.2: 4.5:1 for text, 3:1 for large text and for non-text such as icons, borders and focus rings).

## The scales

### Spacing

| Token | px | Use |
|---|---|---|
| `--space-1` … `--space-8` | 2, 4, 6, 8, 10, 12, 16, 24 | Every padding, margin and gap (theme keys) |
| `--indent-project`, `--indent-worktree`, `--indent-agent`, `--indent-subagent`, `--indent-step` | 6, 16, 36, 52, 14 (34.1: inside the tree's 4px inset, so the text stays where it was) | The tree's indents (prototype); a group's repositories and a review's worktrees add `--indent-step` (before: ten raw lengths, 20 to 84px) |
| `--list-indent` | 20 | A list's items past their marker: Markdown, the dialogs' steps, a run's steps, release notes (before: 20px four times and 18px once) |
| `--traffic-lights-w` | 70 | Room for macOS' window buttons |
| `--icon` | 14 | The icon scale's base, for a measure that lines up under an icon (`calc(var(--space-4) + var(--icon) + var(--space-3))`) |
| `--scrollbar-w` / `--scrollbar-inset` | 10 / 3 | The scrollbar and its thumb's transparent edge (D20.5) |
| `--dialog-top`, `--dialog-top-settings`, `--dialog-top-picker` | 120, 80, 44 | A dialog's place from the top; Settings and the picker set theirs from the other two, and the connection block uses it too (before: its own 120px) |
| `--tree-line-x` | 5 | A subagent's tree line right of its agent's indent: `--line` is `calc(var(--indent-agent) + var(--tree-line-x))`, plus `--indent-step` per level in a group or a review (before: 45, 59 and 73px written out) |
| `--stepper-w` | 22 | A number field's up and down buttons, and the room its text leaves them |

The prototype's own steps off this scale (1, 3, 5, 7 and 14px, `--proto-*` after 33.1) are gone since 33.19: see [The approved changes](#the-approved-changes-3319).

### Type

| Token | Size | Use |
|---|---|---|
| `--fs-title` | 15 | Empty-state title |
| `--fs-body` / `--lh-body` | 13 / 18 | Base UI text |
| `--fs-small` | 12 | Labels, metadata, bars, hints |
| `--fs-mono` | 12.5 mono | Worktree and branch names, tabs, text fields |
| `--fs-button-small` | 11.5 | Small buttons, segmented control |
| `--fs-meta` | 11 | Time since, row badges |
| `--fs-kbd` | 10.5 mono | Keyboard hints |
| `--fs-badge` | 10 | A badge's count or initials: the bell's count, the seen chip, a tree row's presence marks (before: 10, 10 and 9px) |
| `--fs-h1`, `--fs-h2`, `--fs-h3` | 20, 16, 14 | A Markdown document's headings (Preview) |
| `--fs-code` / `--lh-code` | 12 / 18 | The editor |

Weights: 400, 500 and 600, the ones IBM Plex Sans and Mono ship bundled (since 33.20 the UI face is Atkinson Hyperlegible Next, bundled with the same three); `bold` only for Hive Mono in code (the syntax tokens, the completion list's matched letters). Two rules asked for 700: the bell's count, in IBM Plex Sans, which the browser drew as a synthesized bold of 600, now asks for 600; the completion list's matched letters, in Hive Mono, which has a bold, ask for `bold`.

### Colours and their contrast

The colours are the theme's tokens only (since 30.5a); the one raw colour left, a web page's white under the Preview (`.page-frame`), is now the token `--page-bg`. The test's exemption for `.preview-frame`, a class that no longer exists, is gone.

Text on each surface (✗ under 3:1, ◐ under 4.5:1), as the built-in themes are since 33.19 (33.1 measured `--text-3` at #878a98 and #74767c, One Light's state and git colours a step lighter and `--focus` at #47679e and #7b80e8; the values before are in [The approved changes](#the-approved-changes-3319)):

#### One Dark

| Text | `--bg` | `--panel` | `--bar` | `--hover` | `--selected` |
|---|---|---|---|---|---|
| `--text` #dce0e5 | 10.57 | 9.42 | 7.73 | 8.37 | 6.69 |
| `--text-2` #a9afbc | 6.37 | 5.68 | 4.66 | 5.05 | 4.03 ◐ |
| `--text-3` #9a9eab | 5.24 | 4.67 | 3.83 ◐ | 4.15 ◐ | 3.32 ◐ |
| `--text-4` #5d636f | 2.32 ✗ | 2.07 ✗ | 1.70 ✗ | 1.84 ✗ | 1.47 ✗ |
| `--accent` #74ade8 | 5.93 | 5.28 | 4.34 ◐ | 4.70 | 3.75 ◐ |
| `--state-permission` #dec184 | 8.05 | 7.18 | 5.89 | 6.38 | 5.10 |
| `--state-error` #d07277 | 4.24 ◐ | 3.78 ◐ | 3.10 ◐ | 3.36 ◐ | 2.69 ✗ |
| `--state-you` #e08a5a | 5.31 | 4.73 | 3.88 ◐ | 4.20 ◐ | 3.36 ◐ |
| `--state-working` #74ade8 | 5.93 | 5.28 | 4.34 ◐ | 4.70 | 3.75 ◐ |
| `--state-subagents` #b477cf | 4.33 ◐ | 3.85 ◐ | 3.16 ◐ | 3.43 ◐ | 2.74 ✗ |
| `--state-idle` #a1c181 | 6.98 | 6.22 | 5.10 | 5.53 | 4.42 ◐ |
| `--state-ended` #878a98 | 4.08 ◐ | 3.64 ◐ | 2.99 ✗ | 3.23 ◐ | 2.59 ✗ |
| `--git-modified` #dec184 | 8.05 | 7.18 | 5.89 | 6.38 | 5.10 |
| `--git-added` #a1c181 | 6.98 | 6.22 | 5.10 | 5.53 | 4.42 ◐ |
| `--git-deleted` #d07277 | 4.24 ◐ | 3.78 ◐ | 3.10 ◐ | 3.36 ◐ | 2.69 ✗ |
| `--git-renamed` #74ade8 | 5.93 | 5.28 | 4.34 ◐ | 4.70 | 3.75 ◐ |
| `--diff-added` #a4c384 | 7.15 | 6.37 | 5.23 | 5.67 | 4.53 |
| `--diff-modified` #dec184 | 8.05 | 7.18 | 5.89 | 6.38 | 5.10 |
| `--diff-removed` #f5a3a7 | 7.13 | 6.35 | 5.21 | 5.65 | 4.51 |
| `--diff-renamed` #8fbded | 7.12 | 6.34 | 5.21 | 5.64 | 4.51 |
- `--on-accent` on `--accent`: 6.68
- `--on-accent` on `--accent-hover`: 7.85
- `--on-close-hover` on `--close-hover`: 5.66
- `--text-3` on `--accent-disabled`: 3.36
- `--presence-ink` on `--presence-0`: 4.94
- `--on-accent` on `--state-you`: 5.98
- non-text `--border` on `--panel`: 1.43 (under 3:1)
- non-text `--border` on `--bg`: 1.60 (under 3:1)
- non-text `--border-subtle` on `--panel`: 1.12 (under 3:1)
- non-text `--focus` (the accent's since 33.19) on `--bg`, `--panel`, `--bar`, `--hover`, `--selected`: 5.93, 5.28, 4.34, 4.70, 3.75
- non-text `--accent` on `--panel`: 5.28

#### One Light

| Text | `--bg` | `--panel` | `--bar` | `--hover` | `--selected` |
|---|---|---|---|---|---|
| `--text` #2e3036 | 11.56 | 10.55 | 9.51 | 9.60 | 8.70 |
| `--text-2` #55575c | 6.34 | 5.78 | 5.21 | 5.26 | 4.77 |
| `--text-3` #626469 | 5.19 | 4.74 | 4.27 ◐ | 4.31 ◐ | 3.91 ◐ |
| `--text-4` #aaacb1 | 1.99 ✗ | 1.82 ✗ | 1.64 ✗ | 1.65 ✗ | 1.50 ✗ |
| `--accent` #3d5bcc | 5.16 | 4.71 | 4.24 ◐ | 4.28 ◐ | 3.88 ◐ |
| `--state-permission` #887215 | 4.12 ◐ | 3.76 ◐ | 3.39 ◐ | 3.42 ◐ | 3.10 ◐ |
| `--state-error` #cb4633 | 4.12 ◐ | 3.76 ◐ | 3.39 ◐ | 3.42 ◐ | 3.10 ◐ |
| `--state-you` #a06622 | 4.17 ◐ | 3.80 ◐ | 3.43 ◐ | 3.46 ◐ | 3.13 ◐ |
| `--state-working` #4c6adf | 4.15 ◐ | 3.79 ◐ | 3.41 ◐ | 3.45 ◐ | 3.12 ◐ |
| `--state-subagents` #a449ab | 4.47 ◐ | 4.08 ◐ | 3.67 ◐ | 3.71 ◐ | 3.36 ◐ |
| `--state-idle` #527e47 | 4.15 ◐ | 3.79 ◐ | 3.41 ◐ | 3.45 ◐ | 3.12 ◐ |
| `--state-ended` #717379 | 4.15 ◐ | 3.79 ◐ | 3.42 ◐ | 3.45 ◐ | 3.13 ◐ |
| `--git-modified` #887215 | 4.12 ◐ | 3.76 ◐ | 3.39 ◐ | 3.42 ◐ | 3.10 ◐ |
| `--git-added` #527e47 | 4.15 ◐ | 3.79 ◐ | 3.41 ◐ | 3.45 ◐ | 3.12 ◐ |
| `--git-deleted` #cb4633 | 4.12 ◐ | 3.76 ◐ | 3.39 ◐ | 3.42 ◐ | 3.10 ◐ |
| `--git-renamed` #4c6adf | 4.15 ◐ | 3.79 ◐ | 3.41 ◐ | 3.45 ◐ | 3.12 ◐ |
| `--diff-added` #406338 | 6.01 | 5.49 | 4.95 | 4.99 | 4.53 |
| `--diff-modified` #6c5910 | 5.99 | 5.46 | 4.92 | 4.97 | 4.51 |
| `--diff-removed` #a03728 | 5.99 | 5.47 | 4.93 | 4.97 | 4.51 |
| `--diff-renamed` #264bd7 | 5.99 | 5.47 | 4.93 | 4.98 | 4.51 |
- `--on-accent` on `--accent`: 5.49
- `--on-accent` on `--accent-hover`: 6.44
- `--on-close-hover` on `--close-hover`: 5.66
- `--text-3` on `--accent-disabled`: 3.97
- `--presence-ink` on `--presence-0`: 5.07
- `--on-accent` on `--state-you`: 3.89
- non-text `--border` on `--panel`: 1.25 (under 3:1)
- non-text `--border` on `--bg`: 1.37 (under 3:1)
- non-text `--border-subtle` on `--panel`: 1.10 (under 3:1)
- non-text `--focus` (the accent's since 33.19) on `--bg`, `--panel`, `--bar`, `--hover`, `--selected`: 5.16, 4.71, 4.24, 4.28, 3.88
- non-text `--accent` on `--panel`: 4.71

What it means:
- `--text` and `--text-2` pass AA everywhere but `--text-2` on `--selected` in One Dark (4.03).
- `--text-3`, the tertiary text of every row's metadata, was under AA on `--panel` in both themes (3.64 and 3.63) and under 3:1 on `--bar` and `--selected` in One Dark; since 33.19 (**changes #2**) it passes AA on `--bg` and `--panel` in both themes and 3:1 on every surface. On `--bar`, `--hover` and `--selected` it stays under 4.5:1 (3.32 on One Dark's `--selected`): reaching it there would take `--text-2`'s colour and lose the level.
- `--text-4` (2.07 on `--panel`) is for separators, line numbers and disabled items (`docs/ui-reference.md`); two hints used it as text, now `--text-3` (fixed below). The placeholders of the find bars still use it: 33.9.
- One Light's state and git colours as icons (non-text, 3:1) were under 3:1 on `--bar`, `--hover` and `--selected` (2.5–2.9); since 33.19 (**changes #3**) each is 3.10 or more on every surface. Written as text in their colour (an agent's "waiting for permission") they are still under 4.5:1: 33.3's. One Dark's `--state-ended`, `--state-error`, `--state-subagents` and `--git-deleted` are under 3:1 on `--selected` (2.59–2.74), and `--state-ended` on `--bar` (2.99): not part of the approved changes, for 33.3.
- The focus ring was 2.20:1 on `--panel` in One Dark and 2.76:1 in One Light, 1px thick; since 33.19 (**changes #4**) it is the accent's colour, 2px thick, 3.75:1 or more on every surface in both themes.

### Radius

`--radius-sm` 3, `--radius` 4, `--radius-md` 6, `--radius-lg` 8, `50%` for a circle, `0`. Before: seven raw radii (2, 4 and 8px): the table's sheet, a run's log and the Markdown block editor now take `--radius`; the bell's count and a search result's count, pills 15–16px high, `--radius-lg`; the tab's progress bar `--radius-sm` (on a 4px bar it draws a 2px round end, as before); a search match's mark, 2px → `--radius-sm` (3px, a pixel rounder; listed in What was fixed).

### Borders, focus rings and elevation

| Token | Value | Use |
|---|---|---|
| `--border-w` | 1px | Every border |
| `--border-w-thick` | 2px | A selection or drop stripe (the rail's tab, a focused session or pull, a tree drop line, a pane drop), an attention outline, a quote's rule, a shell mark, a hollow presence chip, the bell count's cut-out (before: 2px raw in 17 declarations, and the toast's 3px stripe) |
| `--focus-w` | 2px | The focus ring's thickness (1px before 33.19): `inset 0 0 0 var(--focus-w) var(--focus)` on a row, a tab or a ghost button; a text field's ring is its border in `--focus` and `0 0 0 calc(var(--focus-w) - var(--border-w)) var(--focus)` outside it, 2px in all as before (an invalid field's the same in `--state-error`); a composite field (the folder and branch pickers, the find bars, the terminal's search) shows its border in `--focus`, 1px, as the prototype draws it |
| `--ring-gap` | 2px | A primary or secondary button's outer ring: `0 0 0 var(--ring-gap) <surface>, 0 0 0 calc(var(--ring-gap) + var(--focus-w)) var(--accent)`. The title bar's update button, 26px in a 34px bar, has the same ring with a `--border-w` gap |
| `--elevation-popover` | `0 8px 24px var(--shadow)` | Menus, selects, popovers, tooltips, toasts, the completion list (before: written out in nine rules) |
| `--elevation-dialog` | `0 16px 40px var(--shadow)` | Dialogs and the connection block |
| `--elevation-picker` | `0 12px 32px var(--shadow-picker)` | The worktree picker |
| `--elevation-bar` | `0 4px 12px var(--shadow-toast)` | The terminal's search bar |

### Icons

Phosphor, regular at 14px (`ICON`), on a scale of 10 (carets), 12 (beside text), 14 (the icon), 16 (the title bar's) and 28 (an empty state's, as the prototype's). Before, four more sizes: the dialogs' close cross at 15 (now 14 bold), the sessions row's ⋯ at 18 (now 16), the background-terminal mark at 11 (now 12) and the terminal area's empty state at 32 (now 28). `src/tokens.test.ts` checks every `size={…}` of the components.

### Motion

| Token | Value | Use |
|---|---|---|
| `--duration-arrive` | 140ms | What the app brings arriving once: a call's state cell, the bell's count (33.23, 34.1) |
| `--duration-quick` | 120ms | A dialog gliding to its place |
| `--duration-fade` | 300ms | A confirmation toast fading out |
| `--duration-busy` | 1.2s | The indeterminate progress bar's sweep |
| `--duration-breath` | 2.8s | The working state cell's breath (33.20, renamed in 34.1 after 33.23; was `--duration-spin`, 3s, the Phosphor icon's spin) |
| `--ease-out` | `cubic-bezier(0.2, 0, 0, 1)` | The curve of every finite motion (33.23): an arrival, a progress fill's step (which takes `--duration-quick`, 34.2) |

A confirmation toast's life was written twice, `INFO_MS = 4000` in `Toasts.tsx` and `300ms … 3700ms` in the style sheet; the toast now passes `INFO_MS` to its rule (`--toast-life`), which fades it over its last `--duration-fade`. The endless animations and the dialog's glide stop under `prefers-reduced-motion`, and the endless ones rest while the window is unfocused (D19.8), as before.

## What was fixed

Each change keeps the look's intent; most move a thing by one or two pixels. The inventory's pictures are the after ones; the whole inventory was taken before and after, and every picture that changed was compared (1,339 of 2,520, nearly all by a pixel or two: the close cross, an icon's place, a badge's width). Pairs of the visible ones, in `docs/review/design/tokens/`:

| What | Before → after | Pictures |
|---|---|---|
| Badges and count pills: the tab's badge, a tree row's badge, the hosts popover's "shown", a search result's count, a pull's state, a plugin's badge | `0 5px` → `0 var(--space-3)` (6px) | [before](tokens/chrome-tree-agent-focus-dark-before.webp) · [after](tokens/chrome-tree-agent-focus-dark-after.webp), [before](tokens/terminals-tabbar-badges-dark-before.webp) · [after](tokens/terminals-tabbar-badges-dark-after.webp), [before](tokens/panel-files-contents-results-dark-before.webp) · [after](tokens/panel-files-contents-results-dark-after.webp), [before](tokens/panel-pulls-states-dark-before.webp) · [after](tokens/panel-pulls-states-dark-after.webp) |
| The dialogs' close cross | 15px bold → 14px bold (the icon scale) | [before](tokens/dialogs-add-project-initial-dark-before.webp) · [after](tokens/dialogs-add-project-initial-dark-after.webp) |
| The toast's stripe | 3px → `--border-w-thick` (2px) | [before](tokens/dialogs-toast-stack-dark-before.webp) · [after](tokens/dialogs-toast-stack-dark-after.webp) |
| Two hints written in `--text-4` (2.07:1): the hosts popover's, the space switcher's host notes | `--text-4` → `--text-3` | [before](tokens/chrome-hosts-popover-3-dark-before.webp) · [after](tokens/chrome-hosts-popover-3-dark-after.webp), [before](tokens/chrome-hosts-popover-3-light-before.webp) · [after](tokens/chrome-hosts-popover-3-light-after.webp), [before](tokens/chrome-switcher-long-host-light-before.webp) · [after](tokens/chrome-switcher-long-host-light-after.webp) |
| The terminal area's empty-state icon | 32px → 28px, the prototype's | [before](tokens/terminals-empty-no-terminal-dark-before.webp) · [after](tokens/terminals-empty-no-terminal-dark-after.webp) |
| The background-terminal mark in the tree | 11px → 12px | [before](tokens/chrome-tree-background-running-dark-before.webp) · [after](tokens/chrome-tree-background-running-dark-after.webp) |
| The sessions row's ⋯ | 18px → 16px | [before](tokens/panel-sessions-states-dark-before.webp) · [after](tokens/panel-sessions-states-dark-after.webp) |
| A tree row's presence initials | 9px → `--fs-badge` (10px, as the seen chip's) | [before](tokens/chrome-tree-presence-marks-dark-before.webp) · [after](tokens/chrome-tree-presence-marks-dark-after.webp) |
| Settings → Keyboard rows | `5px 0` → `var(--space-2) 0` | [before](tokens/settings-keyboard-row-dark-before.webp) · [after](tokens/settings-keyboard-row-dark-after.webp) |
| Scripts rows | `5px 12px` → `var(--space-3) var(--space-6)`; a running script's `3px 6px 3px 14px` → `var(--space-1) var(--space-3) var(--space-1) var(--space-6)` | [before](tokens/panel-scripts-row-hover-dark-before.webp) · [after](tokens/panel-scripts-row-hover-dark-after.webp) |
| The editor's conflict banner | `5px 8px 5px 12px` → `var(--space-3) var(--space-4) var(--space-3) var(--space-6)` | [before](tokens/editor-conflict-changed-dark-before.webp) · [after](tokens/editor-conflict-changed-dark-after.webp) |
| The connection block's card | `16px 20px` → `var(--space-7)`; its top `120px` → `var(--dialog-top)` | [before](tokens/dialogs-connection-disconnected-dark-before.webp) · [after](tokens/dialogs-connection-disconnected-dark-after.webp) |
| A search match's mark (the Files view's contents results) | `border-radius: 2px` → `var(--radius-sm)` (3px) | [before](tokens/panel-files-contents-results-dark-before.webp) · [after](tokens/panel-files-contents-results-dark-after.webp) |
| The rail's separators | `margin: 3px 0` → `var(--space-2) 0` | [before](tokens/panel-rail-files-selected-dark-before.webp) · [after](tokens/panel-rail-files-selected-dark-after.webp) |
| A comment's text field | `3px 8px` → `var(--space-1) var(--space-4)`: with its border, exactly its 24px | [before](tokens/panel-comments-editing-dark-before.webp) · [after](tokens/panel-comments-editing-dark-after.webp) |
| A Markdown document: headings' top margin 22px, the rule's 20px → `--space-8`; inline code `1px 4px` and the panel's `0 3px` → `0 var(--space-2)`; a nested task list 42px → `calc(var(--list-indent) + var(--space-8))` | | [before](tokens/editor-markdown-preview-dark-before.webp) · [after](tokens/editor-markdown-preview-dark-after.webp) |
| The host-down overlay's text | `8px 14px` → `var(--space-4) var(--space-7)` | [before](tokens/terminals-remote-host-down-dark-before.webp) · [after](tokens/terminals-remote-host-down-dark-after.webp) |

Without a picture of their own (a pixel or none): the completion list's rows, `1px 6px` → `var(--row-pad) var(--space-3)` with `--row-pad` (1px, in the second `:root`) shared with the list's `max-height` (twelve rows of `--lh-code` and two `--row-pad`, which wrote `2px` itself), and its matched letters `700` → `bold` (Hive Mono has a bold), the same look; an icon's `margin-top: 1px` → `var(--space-1)` beside an 18px line (the agent state's, a usage alert's; centred now), the find bars' `3px` → `var(--space-1)`, the find field's `1px` gap → `var(--space-1)`, a toast's text `3px` → `--proto-3` (2px since 33.19), the seen label's `5px` gap → `var(--space-3)`, the Markdown table cells' `3px 8px` → `var(--space-2) var(--space-4)`, an image chip's `1px` → `0`, release notes' 18px list indent → `--list-indent` (20px), raw values that were already on the scale written as tokens (the language servers' status line and log, `4px 8px 4px 12px`, `6px`, `8px`, `12px`), the bell's count 700 → 600, radii 4 and 8px → `--radius`, `--radius-lg`.

The e2e screenshot baselines these changes move were taken again: the Markdown document and its task list (`e2e/markdown.e2e.ts`), the PR view scrolled (`e2e/mac-look.e2e.ts`) and the split bar (`e2e/split.e2e.ts`, the close cross), on macOS here and on Linux in Playwright's `v1.65.0-noble` container.

## Duplicates unified

- **Elevations:** `0 8px 24px var(--shadow)` was written out in nine rules (the usage tip, the hosts popover, the select's list, the context menu, the toast, "Who wrote this line?", the editor's hover tooltip, the completion list and its docs), `0 16px 40px` in two (the dialog, the connection block): now `--elevation-popover` and `--elevation-dialog`.
- **The outer focus ring** of primary and secondary buttons and of the empty state's button: one formula on `--ring-gap` and `--focus-w`, written twice with the surface it sits on.
- **The tree's indents:** ten raw lengths (20, 34, 48, 54, 68, 70 and 84px) for a group's and a review's rows are now `calc()` of four indents and one step, so the indents are named once.
- **List indents:** Markdown, the dialogs' steps, a run's steps and release notes share `--list-indent`.
- **Badge paddings:** six badges and pills with `0 5px` share `0 var(--space-3)`.
- **Inline code** in the panel's Markdown and in the Preview had two paddings; one now.
- **A confirmation toast's life** was written in `Toasts.tsx` (`INFO_MS`) and again in the style sheet (`300ms` + `3700ms`); the style sheet now reads it from the toast (`--toast-life`).
- **Dialog tops:** the picker's `margin-top: 44px` and the connection block's `120px` now use the dialogs' own `--dialog-top`.
- **Dead code:** `var(--bg-editor, var(--panel))` named a token nothing defines (now `var(--panel)`); the test's exemption for `.preview-frame`, a class no longer in the app, is gone.

## The approved changes (33.19)

33.1 left four changes that move the prototype's measures (#32) or its colours for the human to decide (D33.4), and two recommendations on 33.17's and 33.18's screens. The human approved them all on 2026-12-20, from a page showing each one before and after in both themes; 33.19 made them. `docs/prototype/` and `docs/hive.md` (#32's measures, the "Foco" colour, the tertiary text) are the human's to update.

### changes #1 — the prototype's off-scale steps

The 26 declarations that kept the prototype's 1, 3, 5, 7 and 14px are on the spacing scale, and `--proto-*` is gone. Three rules: an icon and its label are 6px apart everywhere; the dialogs', Settings' and the empty state's rhythm is 16px; a two-line row's lines are 2px apart; the rest took the next step.

| Rule | Before (px) | Now (px) | |
|---|---|---|---|
| `.ghost` | gap 5 | 6 | icon and label |
| `.sidebar .ghost` | padding 0 7 0 5 | 0 8 0 6 | the same lean (less on the icon's side) |
| `.tab`, `.tab-label` | gap 7 | 6 | icon and label |
| `.terminal-host` | padding 12 16 14 | 12 16 12 | the same above and below |
| `.files-info` | gap 3 | 4 | |
| `.status-dot` | margin-right 3 | 4 | |
| `.tree-row.agent` | padding 4 8 5 56 | 4 8 4 56 | an agent's row is a pixel lower |
| `.agent .row-main` | gap 7 | 6 | as a project's and a worktree's row |
| `.subagent-line` | gap 5 | 6 | icon and label |
| `.agent-lines` | gap 1 | 2 | a two-line row |
| `.session-main` | gap 3 | 2 | a two-line row |
| `.empty-state-content` | gap 14 | 16 | the dialogs' rhythm |
| `.empty-state-example` | padding-top 14 | 16 | |
| `.dialog-body` | padding 14 16 16 | 16 | 16px on every side |
| `.dialog-body.wide`, `.settings-body` | gap 14 | 16 | |
| `.settings-group + .settings-group` | padding-top 14 | 16 | |
| `.host-join` | margin-top 14 | 16 | |
| `.branch-list`, `.folder-list` | padding 3 | 4 | a list inside a field |
| `.picker-hints` | gap 14, padding 7 12 | gap 16, padding 8 12 | |
| `.picker-hints > span` | gap 5 | 6 | key and label |
| `.toast-text` | padding-top 3 | 2 | its 18px line beside the 14px icon |
| `.pulls-bar .ghost:not(.icon)` | gap 5 | 6 | icon and label |

### changes #2 — the tertiary text

| Theme | Before | Now | On `--panel` | On `--bg` |
|---|---|---|---|---|
| One Dark | `#878A98` (the prototype's) | `#9A9EAB` | 3.64 → 4.67 | 4.08 → 5.24 |
| One Light | `#74767C` | `#626469` | 3.63 → 4.74 | 3.98 → 5.19 |

It stays apart from `--text-2` (1.22:1 between the two, 1.56 before). On `--bar`, `--hover` and `--selected` it is 3.3–4.3:1: over the 3:1 it missed in One Dark, under 4.5:1.

### changes #3 — One Light's state and git colours

The same hue and saturation, darker, as 28.24 did for the diff colours: each is 3.10:1 or more as an icon on every surface (2.48–2.75 on `--selected` before). One Dark's are unchanged.

| Colour | Before | Now |
|---|---|---|
| `--state-permission`, `--git-modified` | `#9B8118` | `#887215` |
| `--state-error`, `--git-deleted` | `#D36050` | `#CB4633` |
| `--state-you` | `#AD6E25` | `#A06622` |
| `--state-working`, `--git-renamed` | `#5C78E2` | `#4C6ADF` |
| `--state-idle`, `--git-added` | `#5D9051` | `#527E47` |
| `--state-ended` | `#7E8086` | `#717379` |

### changes #4 — the focus ring

`--focus` is the accent (`#74ADE8` in One Dark, `#3D5BCC` in One Light; before `#47679E` and `#7B80E8`, 2.20 and 2.76:1 on `--panel`) and `--focus-w` is 2px (before 1px). In a theme file `colors.focus` is now a linked key: unset in the whole chain, it takes `colors.accent` (`follows` in `crates/hive/src/theme/keys.rs`), so a user theme that only changes its accent gets a ring to match, and One Dark's accepted pairs lose `colors.focus` on `colors.bg`. A text field already drew 2px (its border in the focus colour and 1px outside): it keeps 2px, the shadow now `--focus-w` less the border; an invalid field's ring the same.

### The update button and the close question

- **"Restart to update"** (33.17) is filled with the primary's colours: `--on-accent` on `--accent` (6.68:1 in One Dark, 5.49 in One Light), `--accent-hover` under the pointer (7.85, 6.44); before, the accent as text on the bar (4.34 and 4.24, 3.70 and 3.77 hovered). "Restarting…" is the primary's disabled look; the waiting states ("Updating when 2 agents finish") stay text on the bar. Its ring is the primary's, outside it.
- **"Close Hive?"** (33.18) opened only for unsaved edits, `agents.confirm_close` off, no longer says how many agents are running nor asks about a remote host's (they are kept, as when nothing is asked); a path held in two worktrees names each ("README.md · fix-login"), two worktrees of one name by their folders, another host's with "on <host>".

### What keeps them

- `src/tokens.test.ts`: no `--proto-*` defined or used; the 26 declarations at their approved step; `--focus` equal to `--accent` and `--focus-w` 2px in the first `:root`; no field ring a border thicker than `--focus-w`; the update button's three colours and their 4.5:1 in both themes.
- `crates/hive/src/theme/tests.rs` (`the_built_ins_keep_the_floors_33_19_set`): in both built-in themes `--text-3` at 4.5:1 on `--bg` and `--panel` and 3:1 on every surface, `--focus` equal to the accent, 2px and 3:1 on every surface, `--on-accent` at 4.5:1 on `--accent` and `--accent-hover`; in One Light every state and git colour at 3:1 on `--bg`, `--panel`, `--bar`, `--hover` and `--selected`, and each approved colour by its value.
- `e2e/update.e2e.ts` (axe on the button at rest and hovered, both themes), `e2e/unsaved.e2e.ts` (the close question with the setting off, the worktree's name), `e2e/sharing.e2e.ts` (axe now covers the form's help lines, which `--text-3` kept out).

### Pictures

Before (33.1's look) and after, WebKit, 1440×900:

| What | Pictures |
|---|---|
| An agent's rows: gap 7 → 6, bottom 5 → 4, the two lines 1 → 2; the tertiary text; One Light's state colours | One Dark: [before](tokens/33.19-agents-dark-before.webp) · [after](tokens/33.19-agents-dark-after.webp), One Light: [before](tokens/33.19-agents-light-before.webp) · [after](tokens/33.19-agents-light-after.webp) |
| The tab bar: icon and label 7 → 6 | One Dark: [before](tokens/33.19-tabs-dark-before.webp) · [after](tokens/33.19-tabs-dark-after.webp) |
| A dialog (Add project): body 14 → 16, the folder list 3 → 4, its help line's text | One Dark: [before](tokens/33.19-dialog-dark-before.webp) · [after](tokens/33.19-dialog-dark-after.webp) |
| Settings: rhythm 14 → 16 | One Dark: [before](tokens/33.19-settings-dark-before.webp) · [after](tokens/33.19-settings-dark-after.webp) |
| The empty state: 14 → 16 | One Dark: [before](tokens/33.19-empty-dark-before.webp) · [after](tokens/33.19-empty-dark-after.webp) |
| The palette's hints: padding 7 → 8, gap 14 → 16, key and label 5 → 6 | One Dark: [before](tokens/33.19-palette-dark-before.webp) · [after](tokens/33.19-palette-dark-after.webp) |
| The Sessions view: a row's lines 3 → 2, its metadata | One Dark: [before](tokens/33.19-sessions-dark-before.webp) · [after](tokens/33.19-sessions-dark-after.webp) |
| Every agent state in One Light, and on the selected row's colour (painted on every row to compare) | One Light: [before](tokens/33.19-states-light-before.webp) · [after](tokens/33.19-states-light-after.webp), One Light: [before](tokens/33.19-states-selected-light-before.webp) · [after](tokens/33.19-states-selected-light-after.webp) |
| The status bar's text in One Light | One Light: [before](tokens/33.19-statusbar-light-before.webp) · [after](tokens/33.19-statusbar-light-after.webp) |
| The focus ring on the selected tree row and on a ghost button | One Dark: [before](tokens/33.19-focus-tree-dark-before.webp) · [after](tokens/33.19-focus-tree-dark-after.webp), One Light: [before](tokens/33.19-focus-tree-light-before.webp) · [after](tokens/33.19-focus-tree-light-after.webp), One Dark: [before](tokens/33.19-focus-ghost-dark-before.webp) · [after](tokens/33.19-focus-ghost-dark-after.webp) |
| "Restart to update" | One Dark: [before](tokens/33.19-update-dark-before.webp) · [after](tokens/33.19-update-dark-after.webp), One Light: [before](tokens/33.19-update-light-before.webp) · [after](tokens/33.19-update-light-after.webp) |
| "Close Hive?" with the confirmation off and an agent working | One Dark: [before](tokens/33.19-close-setting-off-dark-before.webp) · [after](tokens/33.19-close-setting-off-dark-after.webp) |
| "Close Hive?" with README.md edited in two worktrees | One Dark: [before](tokens/33.19-close-same-path-dark-before.webp) · [after](tokens/33.19-close-same-path-dark-after.webp) |
| A text field focused, and invalid: 2px in all | [focused](tokens/33.19-field-focus-dark-after.webp) · [invalid](tokens/33.19-field-invalid-dark-after.webp) |

### Seen, not changed

- A composite field (the folder and branch pickers, the find bars, the terminal's search) shows focus by its border alone, 1px in the focus colour, as the prototype draws it (`style-focus-within="border-color"`); a text field's ring is 2px. Making them alike moves the prototype's pattern: a proposal for 33.4.
- One Dark's `--state-ended`, `--state-error`, `--state-subagents` and `--git-deleted` are under 3:1 as icons on `--selected` (2.59–2.74), `--state-ended` on `--bar` too (2.99). changes #3 was One Light's only.
- Rules that took `--text-2` because `--text-3` was 3.6:1 on the panel (the references list's counts and folders, the plugins' section and dialog, the close and update questions' help lines) and the axe checks that leave `--text-3` out (`e2e/guest.e2e.ts`, `e2e/outline.e2e.ts`) can go back to `--text-3` now that it passes: each area pass decides for its screens.
- The inventory's pictures ([inventory.md](inventory.md)) are from before these changes; each area pass takes its section again.

## Left for later

### For the area passes

- The Files and Diff trees indent in TypeScript (`src/shell/RightPanel.tsx`, `FileRow`: `8 + depth × 14`, `13`, `18 + indent`, `6 + indent` as inline styles); moving them to CSS on the indent tokens changes `RightPanel.test.tsx`'s assertions, so it is left to 33.6.
- The theme keys `--git-modified` and `--git-renamed` are no rule's since the Diff colours (28.6) took over, but plugin views still read them: a plugin's file icon tinted `modified` or `renamed` (`docs/plugins.md`, `crates/hive/src/plugins/view.rs`, `src/shell/pluginIcons.tsx`). They stay.
- Placeholders of the find bars are `--text-4` (2.07:1); disabled items are too (WCAG exempts them). For 33.9.
- The area notes in [inventory.md](inventory.md) ("Seen while capturing") are leads for each pass, not fixed here.

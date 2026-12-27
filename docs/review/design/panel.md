# 35.2 — Pass: the right panel's views

The right panel's pass (was 33.6): Files, Diff, Comments, Scripts, References, Pull requests, Actions,
Sessions and a plugin's view, with the panel's header and rail around them. It applies the
combination R of [identity.md](identity.md) §5 — §5.6 gives this area "D's base, not redesigned in this
round": R's base (the inset pane of 34.5, the neutral frame, no accent colour, the approved state cell,
the type) on every view, and rows, headings, notes and failures a structure of their own within it —
and the motion of [motion.md](motion.md) (33.23). It fixes what the inventory
([inventory.md](inventory.md), "The right panel's views (33.6)", panel-1 … panel-220 and its leads)
and this pass found. Code: `src/styles.css` (the panel's blocks), `src/shell/RightPanel.tsx` (all but
`FileView` and `BaseMenu`, 35.1's), `src/shell/panelParts.tsx` (new), `ScriptsView`, `ReferencesView`,
`PullsView`, `RunsView`, `SessionsView`, `PluginView`, `CommentsView` in `src/viewer/review.tsx`,
`src/runs.ts`, `src/sessions.ts`.

Pictures: [panel/](panel/), lossless WebP, captured by `e2e/inventory/panel.inv.ts` on the mock
transport (headless WebKit, 2x). `<state>-before-<theme>` is `main` at a16f54a5 in Hive Dark / Hive
Light (`INVENTORY_THEMES=hive`), `<state>-after-<theme>` this branch, `-after-one-<theme>` One Dark /
One Light (§5.5). All 220 states were captured before and after in Hive's pair, and after in One's,
and looked at; the folder keeps the ones that changed in a way worth seeing.

## 1. What R asked, and what the panel does now

| R (§5.2, §5.3, §5.6) | Now | Pictures |
|---|---|---|
| The approved side panel's header: the title inside the pane, × at the right, the worktree's line below, no tab, no rule | The bar is 31 px (`--tab-h` + the hairline, the strip's height), no rule under it; the title 13 px / 600 in `--text`, × a 24 px ghost in `--text-2`, the worktree's line under it. A folder project's line has the sidebar's folder mark, not a branch it does not have | [Files dark](panel/files-tree-open-before-dark.webp) → [after](panel/files-tree-open-after-dark.webp) · [light](panel/files-tree-open-before-light.webp) → [after](panel/files-tree-open-after-light.webp) · [folder](panel/frame-folder-project-before-dark.webp) → [after](panel/frame-folder-project-after-dark.webp) |
| The rail: small rounded squares of the frame; the selected one the frame's selection step; no edge, no colour | 28 px squares (`--button-h`, `--radius`) centred in the 36 px rail, the first level with the pane's top; hover `--frame-hover`, selected `--frame-selected` (hover `--frame-selected-hover`), icons `--text-3` → `--text`. The 2 px accent edge is gone. `e2e/panel-tabs.e2e.ts` checks the squares' size and centring at every width | same pictures |
| Rows follow the tree's grammar (inset rounded steps), divisions are surface steps, not rules (§5.8) | Every list row — the trees, the search results, References, scripts, pull requests, runs, sessions, comments — is a rounded step inset 4 px from the pane's edges, its text where it was; no hairlines between pull requests, runs, sessions or a pull request's notes | [PRs](panel/pulls-list-before-dark.webp) → [after](panel/pulls-list-after-dark.webp) · [runs](panel/runs-all-before-dark.webp) → [after](panel/runs-all-after-dark.webp) · [sessions](panel/sessions-list-before-dark.webp) → [after](panel/sessions-list-after-dark.webp) |
| One heading for a group | `PanelHead` (new, `src/shell/panelParts.tsx`): the group's name as written (sentence case, so "package.json" stays itself), 12 px / 600 in `--text-2`, its count after it as a quiet mono figure. It replaces five styles: Comments' "OPEN (4)", Scripts' "PACKAGE.JSON", PRs' and Actions' "YOURS" / "JOBS (2)", "From fix-login", a plugin's section. The regions keep their names ("Checks (3)", "Jobs (2)") for screen readers | [scripts](panel/scripts-settings-group-before-dark.webp) → [after](panel/scripts-settings-group-after-dark.webp) · [comments](panel/comments-open-before-dark.webp) → [after](panel/comments-open-after-dark.webp) |
| One line of facts | `Meta` (new): a meta line's items joined by " · ", each kept whole and wrapping as a unit, so a separator never starts a line ("· Approved"); its text stays "a · b · c" for tests and readers | [pull](panel/pull-open-before-dark.webp) → [after](panel/pull-open-after-dark.webp) |
| A failure is a plain line (§5.3): mono, the reason as given, no box, no icon | `.panel-error`: mono 11 px, `--error`, pre-wrap, selectable, at the view's 12 px inset. It replaces four looks: `.files-error` (no inset: "rg:" showed as "g:"), `.pulls-error` (24 px inside details), the plugin's yellow box with an icon, and the diff's red line under the summary | [search](panel/files-contents-error-before-dark.webp) → [after](panel/files-contents-error-after-dark.webp) · [plugin](panel/plugin-error-before-light.webp) → [after](panel/plugin-error-after-light.webp) |
| Every failure of a list is an alert | All of the PR and run lists' errors are the failure line with `role="alert"`, "No remote of this repository is on github.com" too: the service sends every error in one shape (`repo: null`, no list: `github.rs`, `failed`), so the app cannot tell a lasting fact from a failure (§8). Its colour is `--error`: an ink in the Hive pair (33.20: red there is an agent in error), red in One's | — |
| No accent colour | The worktree's own pull request: a short rounded `--text-2` mark in the row's inset (it was a flat 2 px accent edge along the rounded row); a script's play icon hovers to `--text` (it was git's green), a running script's dot is `--progress` (33.20's ink for a program at work); a drop target is a folder row filled with `--selected`, or the whole tree in a dashed `--text-3` outline for the root (both were the keyboard's active ring) | [PRs light](panel/pulls-list-before-light.webp) → [after](panel/pulls-list-after-light.webp) |

## 2. Findings and fixes, by the inventory's notes

| Inventory note ("Seen while capturing", "Looks generic") | Fix | Pictures |
|---|---|---|
| An eight-level path has no indent guides; the indents were inline styles | The trees' indents moved to CSS on `--indent-step` with `--depth` set per row (the handed item from 34.x; `tokens.test.ts` lists `--depth` as set from code); 1 px guides in `--tree-line`, one per level, drawn by the row's `::before` (no extra elements in a virtualized list). In the Diff the guides start after the staging box, and the box no longer carries the indent as an inline margin | [Diff](panel/diff-statuses-before-dark.webp) → [after](panel/diff-statuses-after-dark.webp) · [light](panel/diff-statuses-before-light.webp) → [after](panel/diff-statuses-after-light.webp) · [narrow](panel/files-long-names-narrow-before-light.webp) → [after](panel/files-long-names-narrow-after-light.webp) |
| With no changes the Diff says "No changes" twice; when git fails it still says both | Said once, by the summary; when git fails only git's reason shows (the summary keeps the base picker) | [none](panel/diff-none-before-dark.webp) → [after](panel/diff-none-after-dark.webp) |
| The "changed since seen" dot pushes the row's counts and letter out of their column | The dot sits on the eye's corner; the columns stay | — |
| The keyboard's active row and a drag's drop target look the same | §1: the drop target's own look | — |
| The search by name marks nothing and does not colour names by status | The query is marked where the path holds it, in the name, the folder or both when it crosses the slash ("auth/ses") (the contents search's `<mark>`), the names take their status's colour as in the tree | [names](panel/files-names-results-before-dark.webp) → [after](panel/files-names-results-after-dark.webp) |
| A grey pill with each file's count | The count is a quiet mono figure, as a group's | [References](panel/references-text-before-light.webp) → [after](panel/references-text-after-light.webp) |
| The Names / Contents control stretched to the panel's width (586 px at 640) | As wide as at the usual widths, at most 360 px (327 px, the field's width, in the default panel) | — |
| References' rows have no file icon, start 8 px in; "0 in 0 files" over the server's error | The Files search's icon and inset; no count over an error, which is the panel's failure line. Their count and folders are back to `--text-3` (the handed item: it is AA on the pane since 33.19; `e2e/references.e2e.ts`'s axe check passes) | above |
| Scripts: the ports line wraps "Preview" alone; rows 28 px against the trees' 22; problem line olive on One Light; the preview a blank white frame, nothing said | The ports' facts wrap among themselves, Preview keeps the first line's end; rows are `--row-file-h`, the name 500; the problem line a plain mono line in `--text-2`; under the preview's address, "Blank if no server answers on this port." (the frame cannot tell nothing listening from a blank page, so the words are true of both) | [list](panel/scripts-settings-group-before-dark.webp) → [after](panel/scripts-settings-group-after-dark.webp) · [preview](panel/scripts-preview-before-dark.webp) → [after](panel/scripts-preview-after-dark.webp) |
| A comment's quoted code is cut at its right edge; editing has no Save or Cancel, said nowhere | The code scrolls sideways; under the edit field, "Enter saves · Shift+Enter a new line · Esc cancels" | [comments](panel/comments-open-before-dark.webp) → [after](panel/comments-open-after-dark.webp) |
| PR and run rows: bold titles, hairlines; meta wrapping with "·" first; a run's mark alone on its line | Titles 500; no rules (§1); `Meta`; in details the state pill or the run's mark leads the facts beside them however they wrap | [PRs](panel/pulls-list-before-dark.webp) → [after](panel/pulls-list-after-dark.webp) · [run](panel/run-log-before-dark.webp) → [after](panel/run-log-after-dark.webp) |
| "Conflicts with the base" is grey meta text | A line of its own in `--text`, 600 | [conflicts](panel/pull-conflicts-empty-before-dark.webp) → [after](panel/pull-conflicts-empty-after-dark.webp) |
| Busy says itself in the commit box, a pull request's or run's busy actions are only disabled | "Waiting for GitHub…" under the actions (`role="status"`) while one is under way; the element is always there, empty, so that a screen reader announces the words | — |
| A pull request's wide table and a run's log scroll in their boxes, but not by keyboard | `Scroller` (§6): a box that overflows is a stop of Tab's, with a name and a ring; one that fits is not. The same for a comment's code. (A table never ran past the edge, as this record first said: `.md-table`, 20.1) | — |
| Targets under WCAG 2.2's 24 px: a session's "5 files" (as before this pass); this pass's first script and job rows (22 px) | All 24 px high; axe runs on every view (`e2e/panel-tabs.e2e.ts`, `scripts-tab.e2e.ts`) | — |
| Inside details an error is inset 24 px | The details' headings, notes, failures and busy line take the details' inset only | — |
| Jobs have no disclosure mark and no hover; the log's buttons are in line with nothing | A caret that turns when open, a rounded hover step, a focus ring; steps and the log's buttons in one column under the job's mark | [log](panel/run-log-before-light.webp) → [after](panel/run-log-after-light.webp) |
| Durations stay in hours past a day ("1997h 59m"); old dates follow the machine's locale ("9/27/2026") | Past a day "83d 6h"; older than 30 days "Sep 27", with the year when it is not this one ("Dec 1, 2025"), in English (rule 2), for sessions, pull requests and runs alike | [runs](panel/runs-all-before-dark.webp) → [after](panel/runs-all-after-dark.webp) |
| The sessions' search has no magnifier | The Files search's | [sessions](panel/sessions-list-before-dark.webp) → [after](panel/sessions-list-after-dark.webp) |
| A plugin's view: a bordered table, buttons stacked one per line, the native progress bar | No box around the table, a rule under its heads and between rows; buttons side by side; a label of any length wraps inside its button; progress a 4 px `--progress` bar on a tab's track, and with no value a tab's busy sweep (§3), never the empty track of 0 %; sections headed as every group; loading the views' note | [plugin](panel/plugin-view-before-dark.webp) → [after](panel/plugin-view-after-dark.webp) · [light](panel/plugin-view-before-light.webp) → [after](panel/plugin-view-after-light.webp) |
| The middle cut of a session's files ("s./checkout f…") | Kept, 28.22's cut (the folder's head gives way first, its last part stays, the full path in the tooltip); the rows now sit in the card's inset | [files](panel/sessions-files-before-dark.webp) → [after](panel/sessions-files-after-dark.webp) |
| Long names cut at their end, losing the extension | Kept: a middle cut needs each row measured in a virtualized tree; the tooltip has the whole path. For 36.2 to weigh with the window's other long names | [narrow](panel/files-long-names-narrow-before-light.webp) → [after](panel/files-long-names-narrow-after-light.webp) |
| "PRs" on the rail and the bar, "Pull requests" on the back button | Kept: the back button names the list it goes back to, as the Actions' "Runs" does; `docs/hive.md` names neither | — |
| Empty and loading states: one line of grey text | Kept as one line each, now one note style everywhere (`.hint`, the view-specific overrides removed); a Files listing that has arrived with nothing in it says "No files in this worktree.", an empty folder project's too (it was "No changes in this worktree.", and nothing for a folder); nothing is said while it loads. R's empty screens are 36.2's | — |

## 3. Motion (33.23, approved)

One thing moves: a plugin's progress with no value sweeps as a tab's does (`hive-busy`,
`--duration-busy`, a transform; paused out of focus). Under reduced motion it stands still as a ramp
over the whole bar, which no percentage draws (`e2e/animations.e2e.ts`). It was the native bar's own
animation before. Nothing else moves: opening, closing and switching views is instant, the drop target shows at
once, loading is a line of text. The job's caret turns with no transition, as the tree's chevron. No
`transition` was added to the panel's rules.

## 4. Under other themes (§5.5)

The structure holds under One Dark and One Light ([PRs One Light](panel/pulls-list-after-one-light.webp),
[Diff One Dark](panel/diff-statuses-after-one-dark.webp), [scripts One Light](panel/scripts-list-after-one-light.webp),
[plugin One Dark](panel/plugin-view-after-one-dark.webp)): their pane is `--bg`, their failure line is
their red (`--error` falls back to git's), the worktree's pull request mark is `--text-2`. One Light's
olive "modified" stays the theme file's colour (28.16), as the inventory noted.

## 5. Review of the touched code (D33.5)

- Same behaviour, every test kept. Moved assertions: the trees' indents (`--depth` per row, the
  staging rows' `data-staging`), headings' names ("Open 2", "Files 1…"), the meta of a run's details
  read from `.pull-meta`, a note's class. New: `panelParts.test.tsx`, the folder project's mark, an
  empty listing, "Waiting for GitHub…", every list error as an alert in the
  shape the service sends, the conflicts line, the preview's note, the scripts' headings, `runs.ts`'s
  days and `sessions.ts`'s dates.
- Three hand-built meta joins (`[...].filter(Boolean).join(" · ")`) and five heading styles became
  `Meta` and `PanelHead`; four failure classes and five `.hint` overrides became `.panel-error` and the
  one note.
- `TreeRow` lost its indent arithmetic (TS) for CSS on tokens; the staging box lost its inline margin.
- `.plugin-list` was one class for Settings' plugins and a plugin view's list (two rules fought); the
  view's is now `.plugin-view-list`.
- The job's summary has its own class (`.run-job-summary`), which also keeps biome's
  `noDescendingSpecificity` warnings at the count on `main`.
- 100 % lines (`bun test --coverage`); no Rust touched.

## 6. Shared primitives changed (minimal)

- New measure token `--stage-w` (12 px, the staging box), and `--depth` set from code.
- New shared classes for the panel: `.panel-head`, `.panel-count`, `.meta-item`, `.panel-error`
  (`src/shell/panelParts.tsx`'s `PanelHead` and `Meta`).
- `src/runs.ts`'s `duration` (days past a day) and `src/sessions.ts`'s `ago` (English short dates):
  shared formatters, used by the sidebar's run mark and the sessions and pull requests lists.
- `.right-panel` is `flex: 0 1 auto` with its least width `LIMITS.panel.min` (280 px) inline: in a
  narrow window it gives way down to that instead of overflowing the window (at 640 px it fit
  376 px of the default 380; it ran 4 px past the edge). The terminals give way first, to nothing.
- `ResizeHandle`: the side panel's edge tells and moves from the width it shows, not the one it keeps,
  so in a squeezed panel the first ← / → already moves it.
- New `src/shell/Scroller.tsx`, used by a comment's code, a run's log and every rendered Markdown's
  table (`Markdown.tsx`): keyboard reach only while it overflows.
- `.search-results mark` (was `.result-line mark`), so the name search's marks share the contents'.

## 7. On probation for 37.3 (identity Q9)

Nothing new: the rail's squares and the plain header are the approved side panel's.

## 8. Proposed changes (wait for the human)

No change to a decision. One question: **"not on GitHub" as a quiet note.** It is a lasting fact, but it
arrives in the same shape as a missing `gh`, no sign-in, no network and the rate limit. Telling it apart
needs a field from the service (never a match on the message in the app, #37). *Recommended: a small
protocol task, if the human wants the note.*

## 9. Left to other passes, and what stays

- **36.1 (menus, buttons, dialogs):** the filled red "Close" / "Remove stopped" and the inverted primary
  "Merge" are the buttons' look; the session menu's Title Case ("Resume in Worktree") against the
  panel's sentence case; disabled Send and "Send all open" almost vanish on One Light; the selects'
  three looks (the Diff's base, the Actions' branch, the merge method and port).
- **36.2 (empty screens, narrow windows):** R's empty screens for the views' notes; at 640 px the
  terminals still get no width (the sidebar's least width and the terminal area's are the window's
  layout); long names' end cut (§2).
- **35.1:** the commit box, seen marks' look, the base menu, `FileView`.
- **34.1 / the inbox:** `e2e/guest.e2e.ts`'s axe exclusions are the status bar's `.connection-state`
  and the inbox's time, not the panel's (the handed item): left to their owners.
- A Viewer's Comments keep Send disabled and Resolve shown where the Diff hides its commit box: what a
  role may do is 29.13c's, not a look.
- An idle session's mark is no longer a check: the state cell's hollow hexagon (33.20), before this pass.
- **The jj note** ("commit with jj") stays a plain line over a box that still works: 28.26 chose to
  warn, not to block, and the commit box is 35.1's.
- **Two multi-line fields:** a commit message is mono, as git and the 72-column habit show it; a comment
  is prose, in the interface face. The first is 35.1's; both kept.
- **The account on every session row** ("Default") stays, since with two accounts it is the one a resume
  runs as; it now ends the meta line at the default width instead of taking a third line
  (`sessions-states`), and wraps whole in a narrower panel.
- **Counts far from the names at 640 px** stay in their right-hand columns: they are read down, as
  figures, and the row's hover and active fill join both ends. The Names / Contents control was the
  only thing there stretched for nothing.
- `viewer-diff` and `collaborator-diff` now have two changed files, so the boxes can be seen: none for
  a Viewer, one per row for a Collaborator ([Viewer](panel/viewer-diff-after-dark.webp),
  [Collaborator](panel/collaborator-diff-after-dark.webp)).
- The Linux baseline `e2e/mac-look.e2e.ts-snapshots/pulls-scrolled-webkit-linux.png` is CI's
  actual picture.

## 10. The resize line follows the panes (36.7)

The line of a draggable edge was the one from before the frame and the panes: 2 px over the window's full
height, on the right panel's left hairline and along the terminals' pane, past their rounded corners.
Only the drawing changed (`.resize-handle` and the tree's right inset, `.sidebar-tree`, in
`src/styles.css`); `src/shell/resize.tsx` is as it was.

| Edge | The line now | Hit area, before → after |
|---|---|---|
| Sidebar | In the middle of the 4 px between the tree's rows and the terminals' pane, 1 px from each (it touched the pane); a scrolling tree's thumb sits 1 px further left, so it is 1 px from the line too | 6 px, 4 on the frame and 2 over the pane → the same |
| Right panel | In the middle of the 6 px between the two panes (it was on the panel's hairline) | 6 px, 3 on each side of the panel's edge → 7 px, one more on the frame, so the whole line can be grabbed |
| Split | On the divider's hairline, which still shows at rest from the pane's top to its bottom | 6 px → the same |

- **Its ends** are round and stop `--radius-lg` short of the terminals' pane's top and bottom, where the
  corners' curves end. The right panel's pane starts higher, so its line is clear of both panes; the two
  side lines are the same length.
- **Hover and drag:** `--focus` at 70 %, as before; while an edge is dragged only its line shows.
- **Keyboard focus:** the side edges' line at full `--focus`, so it is told from the hover (at 70 % it is
  2.8:1 on One Light's frame, under WCAG's 3:1). The split's keeps 34.2's ring, with the same ends.
- No motion: it shows, follows and goes at once ([motion.md](motion.md)).

`e2e/resize-line.e2e.ts` checks the line's box against the panes' and their radius for the three edges, in
hover, drag and focus, and its colour, in the four built-in themes, the hit areas and a tree that scrolls. Every state was looked at in the four
themes at 1x and 2x; kept here at 2x, 1100 × 560 (headless WebKit, the mock transport):

| Edge | Hive Dark | Hive Light | One's | Focus |
|---|---|---|---|---|
| Sidebar | [before](panel/resize-sidebar-hover-before-dark.webp) → [after](panel/resize-sidebar-hover-after-dark.webp) | [before](panel/resize-sidebar-hover-before-light.webp) → [after](panel/resize-sidebar-hover-after-light.webp) | [One Dark](panel/resize-sidebar-hover-after-one-dark.webp) · [One Light](panel/resize-sidebar-hover-after-one-light.webp) | [before](panel/resize-sidebar-focus-before-dark.webp) → [after](panel/resize-sidebar-focus-after-dark.webp) |
| Right panel | [before](panel/resize-panel-hover-before-dark.webp) → [after](panel/resize-panel-hover-after-dark.webp) | [before](panel/resize-panel-hover-before-light.webp) → [after](panel/resize-panel-hover-after-light.webp) | [One Dark](panel/resize-panel-hover-after-one-dark.webp) · [One Light](panel/resize-panel-hover-after-one-light.webp) | [before](panel/resize-panel-focus-before-dark.webp) → [after](panel/resize-panel-focus-after-dark.webp) |
| Split | [before](panel/resize-split-hover-before-dark.webp) → [after](panel/resize-split-hover-after-dark.webp) | [before](panel/resize-split-hover-before-light.webp) → [after](panel/resize-split-hover-after-light.webp) | [One Dark](panel/resize-split-hover-after-one-dark.webp) · [One Light](panel/resize-split-hover-after-one-light.webp) | [before](panel/resize-split-focus-before-dark.webp) → [after](panel/resize-split-focus-after-dark.webp) |

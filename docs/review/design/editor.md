# 35.1 — Pass: the editor, the diff and reviews

The area's pass (was 33.5): the editor and its gutter, the notices and strips under a file's header,
code intelligence's popups, find, Markdown and previews, tables, the diff and its bases, seen marks,
comments, "Who wrote this line?", commit and push. It applies combination R of
[identity.md](identity.md) §5 as §5.6 sets it for this pass ("as D; not redesigned in this round":
the inset pane, the neutral frame, no accent colour, the type), and the rows of
[motion.md](motion.md) (33.23) that name it, and fixes what the inventory
([inventory.md](inventory.md), "The editor, the diff and reviews (33.5)", editor-1 … editor-160)
and this pass found. Code: `src/shell/RightPanel.tsx` (`FileView` only), `src/viewer/editor.ts`,
`searchPanel.tsx`, `occurrences.ts`, `diagnostics.ts`, `gutterMarkers.ts`, `lineAuthor.ts`,
`TableView.tsx`, `src/shell/PushDialog.tsx`, `ConfirmDialog.tsx` (one option), `src/git.ts`, and
the area's rules in `src/styles.css`.

Pictures: [editor/](editor/), lossless WebP, captured by `e2e/inventory/editor.inv.ts` on the mock
transport (headless WebKit) in Hive Dark and Hive Light (`INVENTORY_THEMES=hive`).
`<state>-before-<theme>` is `main` at a16f54a5, `<state>-after-<theme>` this branch;
`-after-one-<theme>` is One Dark / One Light (§5.5). Every one of the 160 states was captured before
and after in both pairs (Hive and One, 640 pictures each way) and looked at; the folder keeps the 27
states whose change is worth seeing. The inventory's own pictures (`inventory/editor/`) are not
retaken here, as 33.19's ledger row says.

## 1. What R asked, and what the area does now

| R (§5.2, §5.3) | Now | Pictures |
|---|---|---|
| The work is an inset pane; the open tab its ear, on the pane's surface and joined to it | A file's view, header and text are on `--pane` (they were `--bg` with the header on `--panel`, a lighter strip under the ear in Hive Dark and the One pair). The header has the right panel's hairline (`--border`), so the two panes' top rows read alike. The editor and its gutters are on `--pane` (a theme that sets `colors.pane` apart from `colors.bg` gets one surface) | [window dark](editor/text-window-before-dark.webp) → [after](editor/text-window-after-dark.webp) · [light](editor/text-window-before-light.webp) → [after](editor/text-window-after-light.webp) · [One Dark](editor/text-window-after-one-dark.webp), [One Light](editor/text-window-after-one-light.webp) |
| Lines under the header are strips of the same surface (frame and pane: anything floating is a small pane, everything else is pane) | The language server's line, a comment's field, a stopped grammar and the find bar sit on the pane, one hairline apart (they were `--panel` strips, and the find bar CodeMirror's grey panel); each is at least 30 px, the header's height. The conflict banner keeps its warning surface, its padding the same | [code status](editor/code-status-indexing-before-dark.webp) → [after](editor/code-status-indexing-after-dark.webp) · [find](editor/find-matches-before-dark.webp) → [after](editor/find-matches-after-dark.webp) · [comment](editor/comment-input-typed-before-dark.webp) → [after](editor/comment-input-typed-after-dark.webp) |
| No colour on Hive's own chrome; buttons neither inverted nor coloured | The strips' choices (Reload, Keep mine, View diff, Allow, Not now, Restart, Show log, Install a server) are the header's own text buttons in the text's ink, hover and press on the theme's steps (they were bordered boxes on `--panel`, a family of their own beside the header's). "Commit?" confirms with the primary, not the danger red | [conflict](editor/conflict-changed-before-dark.webp) → [after](editor/conflict-changed-after-dark.webp) · [crashed](editor/code-status-crashed-before-light.webp) → [after](editor/code-status-crashed-after-light.webp) · [Commit?](editor/commit-confirm-before-light.webp) → [after](editor/commit-confirm-after-light.webp) |
| One family for what floats (menu, popover, tooltip: surface, hairline, radius 6, short shadow) | The hover card, the completion list and its docs, a diagnostic's message and the "Who wrote this line?" answer are on `--raised` with the hairline, radius 6 and the popover's shadow (the hover and completion were on `--panel`; a diagnostic pinned by the keyboard had no shadow); a diagnostic's padding is the hover card's. The occurrence count is a small pane at the bottom right of the text (`--raised`, hairline, `--elevation-bar`, `--space-3` from the bottom, `--space-7` from the right, clear of the scrollbar), not a tab hanging from the top edge | [hover](editor/hover-info-before-dark.webp) → [after](editor/hover-info-after-dark.webp) · [completion](editor/completion-docs-before-dark.webp) → [after](editor/completion-docs-after-dark.webp) · [count](editor/text-window-after-dark.webp) |
| An error not about an agent is in the theme's error ink, never an agent's red | The file's notices (a save refused, "Open in external editor") take `--error` (ink under Hive's themes, git's red under One); the diagnostics keep their severity colours (§3) | [notice](editor/notice-external-editor-before-dark.webp) → [after](editor/notice-external-editor-after-dark.webp) |

## 2. Findings and fixes, by the inventory's notes

| Inventory note ("Seen while capturing", "Looks generic") | Fix | Pictures |
|---|---|---|
| Disabled header buttons (Save, Comment, Edit, Send to agent) nearly invisible | `--text-4` without the global half fade (it was both): there and dimmed | [header](editor/text-header-changed-before-dark.webp) → [after](editor/text-header-changed-after-dark.webp) |
| A file with no text, and a PDF, show "No changes in this file." above why they show nothing | Only why, in the middle of the view (`.file-why`); "No changes in this file." only above a file's text; an image or a PDF shows alone | [binary](editor/notice-binary-before-dark.webp) → [after](editor/notice-binary-after-dark.webp) |
| A file still loading: the view's body empty (not reachable on the mock) | "Loading…" in the middle of the view until the service answers, at once (motion.md: loading is a line of text, no spinner); unit-tested | — |
| The external-editor error and a save error share a line nothing dismisses | The editor's notice has × (Dismiss); a save the service refused stays until the next save, as before | [notice](editor/notice-external-editor-after-dark.webp) |
| Banner and status-line buttons: bordered boxes unlike the header's | §1, the strips' choices | above |
| The code status's count and the server's line run together ("1 error, 1 warning TypeScript: indexing… 3/12") | A middle dot between them | [indexing](editor/code-status-indexing-after-dark.webp) |
| Hover, diagnostic and completion popups: stock boxes, each its own padding and shadow; a diagnostic led by CodeMirror's coloured stripe | §1, one family; each diagnostic led by its severity's dot, as its gutter mark | [error](editor/diagnostics-hover-error-before-dark.webp) → [after](editor/diagnostics-hover-error-after-dark.webp) · [warning](editor/diagnostics-keyboard-warning-before-light.webp) → [after](editor/diagnostics-keyboard-warning-after-light.webp) |
| The occurrence count chip sits over the top right of the text, under the conflict banner and beside a completion | §1, at the bottom right; the code that kept it under the find bar is gone | [conflict](editor/conflict-changed-after-dark.webp) |
| The editor's find bar gives no count and no "No results" (the table's does) | "3 of 41" when the selection is a match, "41 matches" before, "No results", counted up to 1000 ("1000+"), following the text and the selection; the same words as the table's bar | [find dark](editor/find-matches-before-dark.webp) → [after](editor/find-matches-after-dark.webp) · [light](editor/find-matches-before-light.webp) → [after](editor/find-matches-after-light.webp) · [One Dark](editor/find-matches-after-one-dark.webp) |
| A file outside the worktree reads `usr/local/…/lib.es5.d.ts/` (the slash moved to the end) | The path is an isolate (`bdi`) inside its right-to-left cut: `/usr/local/…/lib.es5.d.ts`, still cut from its start; the whole path in its tooltip | [definition](editor/definition-external-file-before-dark.webp) → [after](editor/definition-external-file-after-dark.webp) |
| A renamed file's header shows R and the new path only | `old → new`, the old path quieter, both in the tooltip | [renamed](editor/diff-renamed-file-before-dark.webp) → [after](editor/diff-renamed-file-after-dark.webp) |
| Lines selected over added lines of the diff are hard to tell from the added-text highlight (dark) | In the diff the selection layer is drawn over the lines' colours, blended (`screen` in a dark theme, `multiply` in a light one) so the text keeps its ink | [selection](editor/diff-selection-before-dark.webp) → [after](editor/diff-selection-after-dark.webp) |
| Hover on the collapsed "30 unchanged lines" changes very little | A step of its own ink (14 % of the hunk colour over the pane) | [collapsed](editor/diff-collapsed-hover-before-dark.webp) → [after](editor/diff-collapsed-hover-after-dark.webp) |
| The change gutter's bars sit on the pane's edge | `--space-2` in from it, clear of the hairline and the round corner | [gutter](editor/text-gutter-markers-top-before-dark.webp) → [after](editor/text-gutter-markers-top-after-dark.webp) |
| The "Who wrote this line?" answer covers the line it is about | The question is placed under its line (the line block's bottom), so the menu and the answer open below it | [answer](editor/line-author-probably-before-light.webp) → [after](editor/line-author-probably-after-light.webp) |
| The table's two notes run together ("…12,000 rows Read-only: …") | Joined by a middle dot | [notes](editor/table-sheets-partial-before-dark.webp) → [after](editor/table-sheets-partial-after-dark.webp) |
| The edited cell's field is wider than its column and covers the next cells | As wide as its cell; a longer value scrolls inside it | [editing](editor/table-cell-editing-before-light.webp) → [after](editor/table-cell-editing-after-light.webp) |
| A workbook's sheet tabs are plain text buttons | The sheet shown is pressed (`--selected`, a segment of a choice, not a work-area tab: identity §5.2's table), others hover | [sheets](editor/table-sheets-partial-after-dark.webp) |
| A Viewer's text file says nowhere that it is read-only (the table does) | "Read-only: a Viewer of this Hive edits nothing." above the text, the table's words | [Viewer](editor/guest-viewer-file-before-dark.webp) → [after](editor/guest-viewer-file-after-dark.webp) |
| "Commit?" confirms with a danger-coloured button | The question's new `safe` option: the primary; Cancel keeps the focus, as every question | [Commit?](editor/commit-confirm-after-light.webp) |
| Push: the hint indented further than the question; "It has no commit to send." leaves Push enabled | The dialogs' `field-help` line (no `.hint` padding); Push disabled, and Enter sends nothing, with no commit to send | [nothing to send](editor/push-nothing-to-send-before-dark.webp) → [after](editor/push-nothing-to-send-after-dark.webp) |

## 3. Kept as they are, and why

- **The diagnostics' colours.** An error's dot and squiggle stay `--git-deleted` (red) and a
  warning's `--warning` (ink under Hive's themes): the code's colours, as git's are, not Hive's
  chrome. Moving the error to `--error` would make it ink under Hive's themes, the same as a
  warning, and the two could no longer be told apart (settles 33.20's row for this area).
- **The find bar's placeholders** (`--text-4`) are 37.1's; the composite fields' 1 px focus border
  stays (2 px is changes #1 of [terminals.md](terminals.md), for 36.1).
- **`--text-3` back from `--text-2`** (design-system "Left for later"): no rule of this area took
  `--text-2` because `--text-3` failed; the References view and the outline's palette, where the
  axe exclusions are (`e2e/outline.e2e.ts`), are 35.2's and 36.1's.
- **A mixed split pair's two sides start at different heights** (terminals.md §9): the file's header
  is its pane's top row, as the right panel's bar is its pane's; a terminal has none. Aligning the
  text would put an empty strip over the terminal's half. Kept; the file's header now sits on the
  pane's surface, so the two halves are one surface and only the header's hairline marks it.
- **A wide rendered Markdown table** scrolls sideways in its own box (`.md-table`); its last column
  keeps its least width, a word a line when the others are long paths. A least width per prose
  column was tried and dropped: it widened the short columns ("GET") too.
- **Rendered Markdown under "Changed on disk."** has no View diff: the diff needs the text view; a
  button that switches views from the banner is a behaviour, not this pass's look.
- **"Only the Hive app opens an external editor"** is the browser mock's notice (the app opens the
  editor); drawn as the notice it is.
- **Dialogs** (Push, Commit?, the review dialogs, the server log): the shared `Dialog` and its focus
  places are 36.1's (R's dialog as rows and a foot); this pass changed only their words' classes and
  the commit's button colour.
- **The comment field's resize grip and the commit box's checkbox and textarea**: R's fields are
  36.1's; the commit box keeps its look until then.

## 4. Motion (33.23, approved)

- Loading is a line of text at once ("Loading…" in the file view); no spinner, no shimmer.
- A file and a diff open at once; a jump to a line lands at once (CodeMirror's `scrollIntoView`
  without smooth scrolling, unchanged); the collapsed row's hover is instant.
- The editor's caret keeps blinking, also under reduced motion (Q9): CodeMirror's own, unchanged.

## 5. Under other themes (§5.5)

One Dark and One Light take the same construction ([text One Dark](editor/text-window-after-one-dark.webp),
[One Light](editor/text-window-after-one-light.webp), [find](editor/find-matches-after-one-dark.webp),
[a new file](editor/diff-added-file-before-one-light.webp) → [after](editor/diff-added-file-after-one-light.webp)):
`--pane` is their `--bg`, so the text is where it was and only the header and strips moved off the
panel colour; `--error` is git's red there.

## 6. Review of the touched code (D33.5)

- `occurrences.ts`: the count's placement under the find bar (`place()`, a measure on every update
  while shown) is gone with the count's move to the bottom; its unit test went with it and
  `e2e/code-intelligence.e2e.ts` checks the new place (6 px from the bottom, 16 px from the right)
  and that it is clear of the open find bar.
- `FileView`'s body: the media, why and text branches are one chain instead of nested fragments,
  so each state renders one thing (the stacked hints came from the nesting).
- `searchPanel.tsx`: the bar draws again only on a transaction (it drew on every view update), and
  skips the render when the query, the read-only state and the count are unchanged.
- `diagnostics.ts`: the stripe's per-severity border rules became the dot's background rules.
- `PushDialog`: the submit's guard matches the button's (no push with nothing to send).
- The diff's selection rules are a base theme (`diffSelection`): only a base theme tells dark from
  light in CodeMirror.
- New and changed tests: `RightPanel.test.tsx` (loading, one hint, the renamed path, the Viewer's
  line), `EditView.test.tsx` (Dismiss), `searchPanel.test.tsx` (the count, its cap),
  `lineAuthor.test.ts` (under the line), `TableView.test.tsx` / `RightPanel.table.test.tsx` (the
  notes), `PushDialog.test.tsx` (nothing to send), `ConfirmDialog.test.tsx` / `git.test.ts` (the
  commit's primary), `e2e/code-intelligence.e2e.ts` (the count's place). Also, at the
  orchestrator's request, `e2e/completion.e2e.ts`'s hover near the right edge waits for CodeMirror
  to place it (a new tooltip starts at left 0, top -10000 px; CI read it there), both bounds kept.

## 7. Shared primitives changed (minimal)

- `Question` (`src/store.ts`) gains `safe?: boolean`; `ConfirmDialog` draws a safe question's
  action as `primary` instead of `primary danger` (only `askCommit` sets it). Focus unchanged.
- `.files-error` is `--error` inside `.file-view` only; `.conflict-choice`, `.code-status`,
  `.comment-input`, `.grammar-stopped`, `.table-*`, `.file-view*` and `.find-bar` are this area's
  own rules. `.table-find` and `.find-field` (the editor's and the table's find bars) now sit on
  `--pane`.
- The popups' surface `--panel` → `--raised` (`.cm-tooltip-hover`, the completion popup and its
  docs, `.line-author`): equal under every built-in theme, apart only under a theme that sets
  `colors.raised`.

## 8. Proposed changes (wait for the human)

None: nothing in this pass moves a decision of `docs/hive.md` or a pattern of `docs/prototype/`
(the header keeps the prototype's screen 1g order: status letter, path, counts, actions).

## 9. Left to other passes

- References view (its rows, its error line, the definition's row: editor-49 … 57), the Comments
  view (editor-123 … 129: cards, a Viewer's enabled Resolve) and the Diff view's summary, base menu
  trigger and commit box placement: 35.2's (the right panel's views).
- The commit picker and the outline (the palette's list): 36.1's, with the palette.
- Dialog focus places (Push on ×, Commit? on Cancel, review on the primary): 36.1's.
- Keyboard: in WebKit on a Mac, Tab alone reaches no header button without the system's
  "keyboard navigation" setting (editor-4): 37.1's accessibility check.

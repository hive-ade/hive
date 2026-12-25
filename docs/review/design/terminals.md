# 34.2 — Pass: tabs, terminals and splits

The area's pass (was 33.4): the tab bar, chats and terminals, splits and their focus, drag and drop,
exited and kept terminals, the terminal's font, cursor and selection. It applies the combination R of
[identity.md](identity.md) §5 (§5.6's row: "Favo-style tabs with the fix, the strip under load, split,
split focus") and the motion of [motion.md](motion.md) (33.23), and fixes what the inventory
([inventory.md](inventory.md), "Tabs, terminals and splits (33.4)", terminals-1 … terminals-109) and
this pass found. Code: `src/styles.css` (the terminal area's block, the pair, the split, the in-pane
bars), `src/shell/TerminalArea.tsx`, `src/shell/StateCell.tsx`, `src/terminals.ts`, `src/connect.ts`.

Pictures: [terminals/](terminals/), lossless WebP, captured by `e2e/inventory/terminals.inv.ts` on the
mock transport (headless WebKit, 2x) in Hive Dark and Hive Light (`INVENTORY_THEMES=hive`, new in
this pass: the inventory's default pair stays One Dark / One Light). `<state>-before-<theme>` is `main`
at 680fa611, `<state>-after-<theme>` this branch; `-after-one-<theme>` is One Dark / One Light (§5.5).
Every one of the 109 states was captured before and after in both Hive themes and looked at; the
folder keeps the ones that changed in a way worth seeing.

## 1. What R asked, and what the area does now

| R (§5.2, §5.3) | Now | Pictures |
|---|---|---|
| The strip, the inactive tabs and the gaps on the frame's darker surface; the active tab a piece of the pane, on its surface and joined to it | `.terminals` is on `--window` (the frame, following `--bar`); `.terminal-body` is an inset pane on `--pane` with a hairline (`--border-subtle`) and `--radius-lg`, 6 px from the side panel and 2 px above the status bar, flush with the sidebar. The open tab is `--pane` with the same hairline on three sides, radius `--radius-md` at the top, one pixel taller than the others and overlapping the pane's top border, so the two are one shape. Strip → open tab: 1.16:1 (Hive Dark), 1.12:1 (Hive Light), the fix §5.2 measured; 1.37:1 and 1.22:1 under One Dark / One Light | [window dark](terminals/terminal-window-before-dark.webp) → [after](terminals/terminal-window-after-dark.webp) · [light](terminals/terminal-window-before-light.webp) → [after](terminals/terminal-window-after-light.webp) · [two tabs](terminals/tabbar-active-inactive-before-dark.webp) → [after](terminals/tabbar-active-inactive-after-dark.webp) |
| Inactive text quieter | Inactive tabs, their notes and their label chip in `--text-2`; the open tab in `--text`. `--text-3` was the first choice and fails AA on One Dark's frame (3.83:1); `--text-2` is AA on the frame and on the pane in all four built-in themes (the least: 4.66:1, One Dark's frame), and `src/tokens.test.ts` now checks it | [light](terminals/tabbar-active-inactive-before-light.webp) → [after](terminals/tabbar-active-inactive-after-light.webp) |
| An agent's state leads its tab; only an agent's tab has something in front (Q9 item 3, 33.20) | Kept from 33.20. The split mark on a pair's left half stays the one exception (33.20's ledger row) | [states](terminals/tabbar-agent-states-before-dark.webp) → [after](terminals/tabbar-agent-states-after-dark.webp) |
| Under load the active tab keeps its name and the others shrink; today the strip scrolls (Q9 item 4) | Tabs are `flex: 0 1 auto` and shrink by their name only: the name has a least width so that a plain tab stops at `--tab-min-w` (96 px, where "fix-…" still reads; 64 px cut names to "f…"), while its state cell, label chip, progress and notes keep their size (a labelled or ended tab is that much wider; the name is cut on one line, breakable anywhere, so its least width is not the whole name's). The open one and a shown pair `flex-shrink: 0`; past that the strip scrolls as before. "+" left the tablist (it is not a tab: WAI-ARIA) and follows it, so it stays in view while the tabs scroll | [12 tabs dark](terminals/tabbar-many-start-before-dark.webp) → [after](terminals/tabbar-many-start-after-dark.webp) · [light](terminals/tabbar-many-start-before-light.webp) → [after](terminals/tabbar-many-start-after-light.webp) |
| A split is one pane and one ear with two names | A pair's two tabs share one outline with a hairline between them (no gap); shown, the ear is the pane's surface and the half without the focus has the quieter name; hidden, only the outline, in `--border` (the subtle hairline vanished on One Light's frame: `#dcdcd9` on `#dbdbd8`) | [pairs dark](terminals/tabbar-pairs-before-dark.webp) → [after](terminals/tabbar-pairs-after-dark.webp) · [light](terminals/tabbar-pairs-before-light.webp) → [after](terminals/tabbar-pairs-after-light.webp) · [One Light](terminals/tabbar-pairs-after-one-light.webp) |
| Split focus | The panes of a pair are 12 px apart on each side of the divider (they touched it); the focused one is told by its tab, its filled cursor, and the attention outline when its agent needs you (offset `--space-2`, clear of the shell mark). The divider has its own keyboard focus, a 2 px ring in `--focus` (it was the hover's look) | [split](terminals/split-terminals-before-dark.webp) → [after](terminals/split-terminals-after-dark.webp) · [whole window](terminals/split-window-before-dark.webp) → [after](terminals/split-window-after-dark.webp) · [focus](terminals/split-divider-focus-before-dark.webp) → [after](terminals/split-divider-focus-after-dark.webp) · [attention](terminals/split-attention-before-dark.webp) → [after](terminals/split-attention-after-dark.webp) |
| Anything floating is a small pane (§5.3, 2) | The drive note, the ask, the watched label, "Reconnecting to gpu-box…" and the search bar are on `--raised` with the hairline, `--radius-md` and `--elevation-bar`, at one inset (`--space-3` from the top or bottom, `--space-7` from the right, clear of the terminal's scrollbar; they sat on its track) | [drive](terminals/shared-driving-asked-before-dark.webp) → [after](terminals/shared-driving-asked-after-dark.webp) · [watched](terminals/shared-watched-before-light.webp) → [after](terminals/shared-watched-after-light.webp) · [host down](terminals/remote-host-down-before-dark.webp) → [after](terminals/remote-host-down-after-dark.webp) |

## 2. Findings and fixes, by the inventory's notes

| Inventory note ("Seen while capturing", "Looks generic") | Fix | Pictures |
|---|---|---|
| The tab bar: flat rectangles divided by 1 px lines, the active tab told only by its colours | §1: the frame, the pane, the ear | above |
| One grey outlined chip for three meanings ("exited", `hive badge`, "… is typing") | The user's `hive badge` label stays the only chip; "exited" and "Alice is typing" are plain words in the small size (`.tab-note`) | [badges](terminals/tabbar-badges-before-dark.webp) → [after](terminals/tabbar-badges-after-dark.webp) · [typing](terminals/tabbar-driving-before-light.webp) → [after](terminals/tabbar-driving-after-light.webp) |
| The tab's progress bar, a 16 px track close to a stock element | Kept its size; the fill is now an element moved by `transform: scaleX()` (composite only), eased (§3); the indeterminate sweep is unchanged | [badges light](terminals/tabbar-badges-before-light.webp) → [after](terminals/tabbar-badges-after-light.webp) |
| More tabs than fit: the last visible tab is cut, "+" scrolls away | §1, under load; "+" stays in view | above |
| "+" shows nothing while its menu is open | Pressed (`--selected`, `--text`) while `aria-expanded` | [menu](terminals/tabbar-new-tab-menu-before-dark.webp) → [after](terminals/tabbar-new-tab-menu-after-dark.webp) |
| The focus rings differ inside one tab: the label's a rectangle inside the tab leaving the × out, the ×'s rounded outside it | The label's focus rings the whole tab (`.tab:has(> .tab-label:focus-visible)`, inset 2 px, the tab's own radius); the ×'s stays its own | [focus](terminals/tabbar-tab-focus-before-light.webp) → [after](terminals/tabbar-tab-focus-after-light.webp) |
| The divider's keyboard focus looks exactly like its hover | A ring of its own (§1) | above |
| The drop zone, an accent-tinted rounded rectangle; the drop line | The zone is inset `--space-2` inside the half it would take, a 2 px `--focus` edge on a 6 % tint (it was loud and touched the pane's edges); the line between two tabs now starts at the strip's top, as tall as the tab (it was a pixel short) | [drop](terminals/split-drop-left-before-dark.webp) → [after](terminals/split-drop-left-after-dark.webp) · [drag](terminals/tabbar-drag-before-before-light.webp) → [after](terminals/tabbar-drag-before-after-light.webp) |
| The terminal's scrollbar: xterm's 14 px square slab that fades | The thumb is the app's: 10 px track, a 3 px clear edge, round (`--radius-md`); no fade either way (33.23 Q8: it shows at once on a scroll and hides at once) | [scrollbar](terminals/terminal-scrollbar-before-dark.webp) → [after](terminals/terminal-scrollbar-after-dark.webp) |
| A shell mark's bar touches the prompt's first glyph; in a split the first column starts at the divider | The mark sits 6 px left of the text column; the split's gap (§1) | [marks](terminals/terminal-shell-marks-before-dark.webp) → [after](terminals/terminal-shell-marks-after-dark.webp) |
| An exited terminal says so only on its tab and keeps a filled cursor | Its cursor hides when the service says it exited (`terminal_exited`; the buffer stays, selectable) and stays hidden: output arrives on its own channel and can land after the exit, so the terminal then ignores a request to show it (`CSI ? 25 h`; other modes in the same sequence still apply). The tab says "exited" in words | [exited](terminals/terminal-exited-before-dark.webp) → [after](terminals/terminal-exited-after-dark.webp) |
| The drive note, the ask and the watched label sit over the scrollbar's track | §1, the floating panes | above |
| The search bar's width follows its count; in a split's half it covers the first line edge to edge | The count has a least width (84 px, "1000+ matches" fits), so the bar does not grow between counts; the field gives up width first in a narrow pane | [limit](terminals/search-limit-before-dark.webp) → [after](terminals/search-limit-after-dark.webp) · [split](terminals/search-in-split-before-light.webp) → [after](terminals/search-in-split-after-light.webp) |
| A chat's title in the sans face beside a terminal's name in mono | Kept: R's type (§5.4) gives an agent's title the interface face and a terminal's name the mono one; the two are different things | — |
| File tabs | The same construction; the preview's italics, the dirty dot and the pin unchanged | [files](terminals/tabbar-file-tabs-before-dark.webp) → [after](terminals/tabbar-file-tabs-after-dark.webp) |
| On WebKit a terminal sometimes keeps the cells it measured before Hive Mono applied (about 3 % of the inventory's states) | Not reproduced on this branch: 75 terminals opened three at a time in fresh WebKit pages all measured 20 px rows. The inventory spec's guard (measure again before each picture) stays | — |

## 3. Motion (33.23, approved)

- **A tab's state cell arrives** as the tree's does, with 34.1's mechanism (merged here): the store
  counts the service's calls (`callSeq`, `agentCalls`, keyed on its `alert`, #37), and the tab keys its
  cell on `useArrival(state, call)` and passes `arrive`: `.state-icon[data-arrive]`, 140 ms
  (`--duration-arrive`) on `--ease-out`, from 60 % and transparent; opacity only under reduced motion;
  out of focus too (D19.8 pauses only endless animations). Never for the status the tab mounted with,
  and a change away from you (no alert) is instant (Q7). This pass first built its own hook keyed on
  the status object; it gave way to 34.1's when the two met.
- **The progress fill** steps by a transform over `--duration-quick` on `--ease-out`; none under
  reduced motion.
- **The terminal's scrollbar** no longer fades (Q8).
- Hover, press and what the user opens stay instant (Q5, Q6). The working cell's breath is 33.20's
  (`--duration-breath`, 34.1's name).

## 4. Under other themes (§5.5)

The construction holds under One Dark and One Light: frame `--window` (= `--bar`), pane `--pane`
(= `--bg`), the ear on the pane, the quieter inactive text AA ([split One Dark](terminals/split-window-after-one-dark.webp),
[One Light](terminals/split-window-after-one-light.webp), [states One Dark](terminals/tabbar-agent-states-after-one-dark.webp)).
One Dark's frame is lighter than its pane, so there the open tab reads as a darker ear; that is the
theme's own pair. The states take the theme's seven colours (33.20).

## 5. Review of the touched code (D33.5)

- Same behaviour, every test kept: the progress test reads the fill's transform instead of a gradient
  stop; the shell-marks e2e reads the fill's colour and its drawn width.
- The progress fill moved from a repainted `linear-gradient` driven by `--progress-value` to a
  composite-only transform; `--progress-value` is gone (`tokens.test.ts`'s list of variables set from
  code with it).
- `.terminal-body` isolates its stacking context (`isolation: isolate`): xterm's layers no longer
  compete with the bar's menus (a "+" menu item's click was taken by the canvas once the bar overlapped
  the pane by a pixel). Only the open tab (and a shown pair's) is raised over the pane's top edge, not
  the bar, so the bar is no stacking context and the "+" menu stays above the side panel's resize
  handle (the code review's catch; `e2e/tab-bar.e2e.ts` checks every item is hit at its right end).
- `.tab-badge`, the progress and the notes do not shrink (`flex: none`) and the tab's least width is its content's, so the name is what gives way (the code review's catch: at a fixed 96 px a labelled tab clipped its chip and notes). The label's own padding is written out (`0 var(--space-3)`, the button's 6 px) since the name's least width counts it.
- The tab bar's selectors no longer reach into `.ghost` by structure (`.new-tab`), which also cleared
  four `noDescendingSpecificity` warnings the first version caused.
- New tests: `tokens.test.ts` (a tab's words AA on the frame and the pane in the four built-in themes),
  `StateCell.test.tsx` (an arriving cell says so), `TerminalArea.test.tsx` (the cell arrives only for a
  status with the service's alert; the fill's transform), `terminals.test.ts` (an exited terminal keeps
  its buffer and loses its cursor), `e2e/tab-bar.e2e.ts` (the construction in four themes with axe, the
  strip under load, the pressed "+"), `e2e/animations.e2e.ts` (the arrival, normal, reduced, out of
  focus; the fill's and the scrollbar's transitions). Baselines updated: `split-pairs-bar` (darwin; the
  Linux ones from CI's run).

## 6. Shared primitives changed (minimal)

- `StateCell` and the motion tokens (`--duration-arrive`, `--ease-out`) are 34.1's, reused; this pass
  adds the layout measures `--tab-h` and `--tab-min-w` (`docs/ui-reference.md` lists them).
- `.tab-badge` gets `flex: none`; `.terminal-search` sits on `--raised`; the split's
  `.resize-handle[data-side="split"]` has its own focus.
- **The Uninstall dialog (36.1's area), One Light only.** Isolating the terminal's layers let axe
  measure the dialogs drawn over a terminal (before, it gave up: "overlapped by another element"), and
  `e2e/dialog-focus.e2e.ts` found two real misses on One Light's dialog: the warning line (`--warning`
  on `--panel`, 3.76:1) and Uninstall's red at rest (4.39:1). As 33.18 did for the plugins' and the
  close question's, the fix is the dialog's own: the warning a quarter of the way to `--text` (4.83:1),
  the red a tenth (4.91:1); Hive's themes and One Dark are unchanged or darker. Every other dialog's
  warning and danger button (Add project, spaces, Settings, worktree removal) has the same colours and
  is left to 36.1, with the danger button's hover (`--danger-hover` under `--on-accent`).
- **Beside 34.1:** 34.1 put `.main` (the sidebar and the window behind the panes) on `--window` and
  left the inset panes to this pass and the right panel's (its ledger row); the terminal area's frame
  and pane here sit on it, and the sidebar has no border of its own any more.
- **Hover and selection on the strip (34.1's frame tokens):** the strip is frame, so what sits on it
  takes the frame's ink steps: `.terminals > .bar` defines `--frame-hover` (4 %) and `--frame-selected`
  (8 % of `--text` over `--window`), and "+" and an inactive tab's × use them (hover, and "+" pressed
  while its menu is open). An inactive tab's own hover stays ink only (no fill). On the pane, the open
  tab's and a shown pair's ×, and in the "+" menu (a popover), the theme's `--hover` and `--selected`
  stay. `e2e/tab-bar.e2e.ts` checks "+" at 4 % and 8 % and the menu item at `--hover`.

## 7. On probation for 37.3 (identity Q9)

- **Item 3, only an agent's tab has an icon** (built in 33.20): a plain terminal's and a file's tab have
  none; the split mark and a plugin's tab view's own icon are the exceptions (§9).
- **Item 4, under load the others shrink** (built here): by their names, a plain tab to `--tab-min-w`
  96 px, the open tab and a shown pair keep their width, then the strip scrolls. To look at: a click on
  a shrunk tab makes it the open one, so it widens to its whole name and the tabs to its right shift
  by that much.

## 8. Proposed changes (wait for the human)

- **changes #1 — the terminal's search field takes the 2 px focus ring.** 33.19 kept a composite field
  (the folder and branch pickers, the find bars, the terminal's search) at the prototype's 1 px border
  in the focus colour and proposed the change for this pass (ledger, 33.19). Every other focus in the
  area is now 2 px (the tab, the divider, the buttons), and the search bar is the only floating pane here
  whose focus is thinner. *Recommended: 2 px for every composite field at once, in 36.1 (the pickers
  and the editor's find bar are not this area's), so no two composite fields differ; this pass leaves
  the search's 1 px border as it is.* Moves the prototype's field pattern (D33.4).
- **changes #2 — an exited terminal says so in its pane.** Today only the tab says "exited" (and the exit
  code in its tooltip); the pane keeps the buffer with no word, now without a cursor. *Recommended: a
  last line in the buffer's own colours, "[exited with code N]", written by the app when the service
  sends `terminal_exited`, as Terminal.app and VS Code do.* Adds to what a terminal shows (#18's
  "exited" stays on the tab).

## 9. Left to other passes, and what stays

- Empty states (terminals-1 … 5: the two layouts, the blank body with nothing selected, the Viewer's
  missing word): R's empty screens are 36.2's (§5.6, 33.8's row).
- Menus, toasts, disabled items, the menu's icons (terminals-40 … 51, 89): 36.1 (R's menus without
  icons, Q9 item 7, and the redesigned toast, item 8, are on probation there).
- A mixed pair's two sides start at different heights (a file's pane has a header, a terminal's none):
  the file pane is 35.1's (the editor pass).
- Narrow windows (640 and 700 px: the terminals get no width): the layout's minimums are 35.2's / 36.2's.
- The One themes' ANSI black and white (nearly invisible on their own backgrounds) are the theme
  files' colours (28.16); not Hive Dark's or Hive Light's, which pass.
- The driver's name is shown as the service sends it ("Alice", "bob").
- An inactive tab's × shows only under the pointer, as the prototype draws it; a pinned tab's pin does
  nothing on hover. Kept.
- A plugin's tab view keeps the icon its plugin declares (33.20's question): the plugin's own mark is
  how the user tells one plugin's view from another's, and `docs/plugins.md` gives it the icon.

## 10. 35.5 — The first tab flush with the pane, the "+" centred

Asked by the human on 2026-12-24 from a screenshot of v0.39.1. Pictures: `tab-edges-<state>-before-…` is
`main` at a16f54a5, `-after-…` the branch `task/35.5-tab-bar-edges` (mock transport, headless WebKit,
1x, the tab bar with 24 px around it); Hive Dark unless named.

- **The first tab starts at the pane's left edge.** The bar's 10 px left padding is gone, so the first
  tab's side and the pane's side are one vertical line. While the first tab is the open one, or half of a
  pair, the pane's top-left corner is square (`.terminals:has(… .tab:first-child:is([data-active="true"],
  [data-pair])) > .terminal-body`), so nothing curves between the tab's outline and the pane. A hidden pair
  counts too: it keeps its outline, whose end would hang over a curved corner. Under any other first tab,
  which has no outline, the corner keeps its curve.
- **"+" floats centred on the tabs' height.** Its 24 px square now sits `(--tab-h − --button-ghost-h) / 2`
  = 3 px above the bar's bottom, not 2 px, so its centre is the tabs' centre (the tab's box 38–68, the "+"
  box 41–65 in the measured window; before, 42–66, 1 px low, the pressed square touching the pane's top
  edge). This holds with one tab, many, crowded and scrolling, and with the side panel open or closed.

| State | Before → after |
|---|---|
| One tab | [before](terminals/tab-edges-one-before-dark.webp) → [after](terminals/tab-edges-one-after-dark.webp) |
| The first tab open, Hive Light and One Light | [before](terminals/tab-edges-two-first-open-before-light.webp) → [after](terminals/tab-edges-two-first-open-after-light.webp) · [One Light](terminals/tab-edges-two-first-open-before-one-light.webp) → [after](terminals/tab-edges-two-first-open-after-one-light.webp) |
| Another tab open: the corner keeps its curve | [before](terminals/tab-edges-two-second-open-before-dark.webp) → [after](terminals/tab-edges-two-second-open-after-dark.webp) |
| A shown pair as the first tab, its right half focused | [before](terminals/tab-edges-pair-first-right-before-dark.webp) → [after](terminals/tab-edges-pair-first-right-after-dark.webp) |
| A hidden pair as the first tab, Hive Dark and One Light | [before](terminals/tab-edges-pair-first-hidden-before-dark.webp) → [after](terminals/tab-edges-pair-first-hidden-after-dark.webp) · [One Light](terminals/tab-edges-pair-first-hidden-before-one-light.webp) → [after](terminals/tab-edges-pair-first-hidden-after-one-light.webp) |
| Crowded (12 tabs, a hidden pair first, the last open) | [before](terminals/tab-edges-crowded-before-dark.webp) → [after](terminals/tab-edges-crowded-after-dark.webp) |
| "+" pressed (its menu open) | [before](terminals/tab-edges-plus-pressed-before-dark.webp) → [after](terminals/tab-edges-plus-pressed-after-dark.webp) |

Left as it is, both only while more tabs than fit are scrolled by hand (the corner follows the first tab, not
whatever tab is at the edge; telling them apart would need JS on every scroll): with an open first tab or a
first pair out of view, the corner stays square; and another open tab cut at the strip's left edge shows a
small notch of frame over the curved corner.

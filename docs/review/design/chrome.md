# 34.1 — The sidebar, the title bar and the status bar (design pass)

The pass of `TODO.md` 34.1 (was 33.3) over the area the inventory calls *chrome* (`inventory.md`, chrome-1 to
chrome-172 and its "Seen while capturing" leads): the project and worktree tree, agents and subagents, the
badges and states, the space switcher, hosts, the status bar and its popovers, the title bar and the
connection block. It applies combination R of `identity.md` §5 with §5.6's items for this pass, and the
motion the human approved at 33.23 (`motion.md`).

**Method.** Every state of the area was captured before and after on the mock transport with the inventory
harness (`e2e/inventory/chrome.inv.ts`, `chrome-linux.inv.ts`: 172 states, headless WebKit, 1440 × 900 and
the small and narrow sizes the specs set), in both pairs: Hive Dark / Hive Light (new
`INVENTORY_THEMES=hive`) and One Dark / One Light. Each surface of the frame was checked for contrast with
every text and icon colour drawn on it (4.5:1 text, 3:1 icons). The pictures kept here are lossless WebP,
`chrome/<state>-<hive|one>-<dark|light>-<before|after>.webp`, 22 states named per section below (Hive's pair
unless said); the whole sets (344 pictures each way) are not committed: the inventory's chrome section is
retaken with the other areas', as 33.19's ledger row says.

## 1. What changed

### The frame (R: one surface, no rules)

- **`colors.window` now falls back to `colors.panel`** (was `colors.bar`) and Hive Dark / Hive Light set it
  to their bar colour (`crates/hive/src/theme/keys.rs`, the two theme files, `docs/themes.md`). The
  sidebar and the window behind the panes are on `--window`; the title bar and the status bar stay on
  `--bar`, the same colour in Hive's pair. Under a theme that sets nothing (One Dark, One Light, every user
  theme) the sidebar keeps its panel and the bars their bar, so nothing moves there: on One Dark's bar
  (`#3b414d`) the tree's quiet text would have fallen to 3.8:1.
- The rules between title bar, sidebar and status bar are gone (`border-bottom`, `border-right`,
  `border-top`); the sidebar's header has no rule under it either.
- On the frame, hover and selection are steps of the text's ink over the frame: 4 % (hover), 8 %
  (selected), 12 % (a button over a selected row), R's own values for Hive Dark (`#242425`, `#2c2d2e`,
  `#343536`), in every theme (Q1). They are the frame's own tokens (`--frame-hover`, `--frame-selected`,
  `--frame-selected-hover`), used only by its rows and buttons: the bell's list, the hosts popover and the
  space switcher's list, which open from the frame, keep the theme's `--hover` and `--selected` (first built
  by redefining `--hover` on the frame, which made Hive Dark's menus hover darker than the menu itself;
  fixed in review, `e2e/frame.e2e.ts`). A selected row under the pointer keeps its 8 %: in Hive Light the
  quiet text is 4.58:1 there and would be 4.22:1 one step on (`src/contrast.test.ts` guards both
  figures). The selected row's quiet title goes to full ink.
- The tree's rows sit 4 px in from the frame's edges, each a rounded step (`--radius`); the tree never
  scrolls sideways. The indents move 4 px in to match (`--indent-worktree` 16, `--indent-agent` 36,
  `--indent-subagent` 52, R's values), so the text stays where it was.
- The title bar's "Hive" is the body size, 600, in ink.
- The sidebar's resize handle reaches 2 px over the panes, as it did with the sidebar's border: a tab's
  first pixels stay its own.

Pictures: `window-default` (Hive's pair and One's), `tree-agent-selected`.

### The agent row (R, the form approved with the tree, #52)

- Line 1: the title, with "ctx N%" at its right. Line 2: the state's name, what the agent is doing, and the
  time in the state at the right, never cut (the activity gives way first, then the name).
- The name of a state that needs the user (the three requests, waiting for you, error) is in ink, the
  others in the quiet ink; the time of the first ones in `--text-2`. No state colour on the words: the cell
  carries it.
- `.state-meta` is gone (`Meta` in `Sidebar.tsx` became `Since`).

Pictures: `tree-states`.

### Motion (33.23, approved)

- **The call.** A cell arrives once (140 ms, opacity and scale from .6, `--ease-out`; under reduced motion a
  fade) when the service calls about its agent: an `agent_state` with an `alert`. The store counts the
  calls (`callSeq`, app-level for every host) and keeps each agent's last one (`agentCalls`, dropped on
  `agent_removed`); `useArrival(state, call)` in `StateCell.tsx` remounts the cell only when a call newer
  than the one it has seen comes with a change of what it shows. A first render, a snapshot, an interrupt, a
  change without a call or a row that mounts later never arrives. A collapsed node arrives only when the call
  changes the state it shows. The bell's count arrives when a call takes it from none; a pending row that
  comes while the bell's list is open arrives in it.
- **The breath.** `--duration-breathe` is `--duration-breath`, and the breath runs on an HTML box
  (`span.cell-breath`, holding an svg with only the core) instead of the svg path, so it scales from its
  centre in every engine. The cell's root is now a `span.state-icon` (`role="img"`, its label and title)
  around the still drawing (`svg.cell-drawing`).
- Out of focus the breath and the busy bar rest (D19.8); arrivals are not paused.
- New tokens `--duration-arrive` (140ms) and `--ease-out`.

### The bell and its list (R §5.1, §5.3, k2)

- No bubble: the count is the number beside the bell. The bell is amber only while an agent waits; an
  unread mention alone counts in ink (settles 33.20's ledger row).
- The count is ink, not amber: amber as text is 3.99:1 on Hive Light's bar (`--amber-edge`); the amber is
  the bell's, a mark at 3:1. This moves away from R and from `docs/hive.md` decision 4: **changes #4**
  (§3).
- The list is 400 px wide, rows 28 px. Its head says "N pending" (or "Nothing pending") with the next
  pending key; a pending row is in the tree's grammar (its cell, its title, where and the state, and since
  when); an item's text takes the room and its meta gives way first.
- "No notifications" is a note, no longer a disabled item. The head ("N pending", the next key) and the
  note are not items, so the menu names them as its description (`aria-describedby`); with no item to
  take the focus, the menu itself takes it, so an empty list is still read and Esc still closes it.
- "Alert me for every shared agent" says "on" or "off" at its end, so it reads as a choice when off.
- A terminal's failed item is in the theme's error ink, not an agent's red.

Pictures: `titlebar-bell-pending`, `titlebar-bell-mention`, `inbox-items`, `inbox-empty`, `inbox-mention`.

### The status bar

- **Disconnected or a version mismatch** (R k2): the dot is a hollow ring in the error ink and the state's
  words are in ink, 600. Connecting, installing and reconnecting are a hollow ring in the pending ink:
  filled is connected, hollow is not.
- **Hosts:** the summary's dot is the worst link's as its popover row draws it: a host that gave up
  (`disconnected`) over one still reconnecting, which was red in the bar and amber in the popover for the
  same link. "1 host down" is in ink beside its dot.
- "Old folders in use" leads with a warning glyph, its words in ink (the warning colour as text was 3.4:1 on
  One Light's bar).
- The usage ring is not shown beside this Mac's space account marked as never logged in: it has no window
  to show, and the mark already says so (the two dim circles side by side are gone). A remote host's
  account already worked this way (27.11). With no account set up there is no name and no mark, so the
  ring stays.

Pictures: `statusbar-disconnected`, `statusbar-hosts-down`, `statusbar-folder-warning` (One's pair),
`statusbar-account-not-logged-in`.

### The connection block (R k2)

- A small pane on the frame's colour: the title, its facts in rows (Service · "not answering", Since — the
  moment the app first saw it go, kept in the store through every failed Reconnect until it answers,
  Terminals — "back when it answers, if it still runs", Conversations — "kept by Claude Code · `claude
  --resume`"), the advice, then a foot with the system's reason as the plain mono line and Reconnect with
  its key. A version mismatch's versions and protocols keep the mono face; a long fact wraps, never cut.
- The titles say "the Hive service".

Pictures: `connection-block-disconnected`.

### The tree's other rows

- **Worktree names** keep 72 px against their badges; the health marks give way and clip first.
- **Shared terminals** (29.14a) sit at an agent's indent with a terminal glyph, the opener badge off the edge.
- **Ended background commands:** only a stopped one is struck; "done" is no cancelled command. The result is
  in `--text-2`; a failed one stays red (33.20's ledger: it is an agent's).
- **A project that failed** says so in the error ink, whole words, two lines at most, the whole message in
  its tooltip.
- **No project:** "No projects", then "Add a repository with Project" and its key for the owner; before the
  service connects, "Projects show once the service connects" instead of "No projects".
- **A down host's note** leads with a glyph and wraps a long host name instead of pushing Reconnect out.
- **The "+" (new chat) by keyboard:** Tab from a row's last badge fell to the page (also on `main`): the
  "+" shows on the row's keyboard focus, and the browser found it hidden the moment the badge let the
  focus go. The row now keeps it shown while the focus goes to it (`data-plus`).

Pictures: `tree-badges-narrow`, `tree-shared-terminals`, `tree-background-ended`, `tree-long-names-narrow`,
`window-empty`, `sidebar-host-down`.

### The space switcher

- With a host to open or close, every header keeps the caret's room, so "This Mac"'s dot lines up.
- A host with no spaces says its state once: its header's short state, and the hint only when the whole
  sentence says more.
- This Mac alone (no host added) has no heading; its group keeps its name for screen readers.
- Opened or picked with the pointer, the trigger the focus comes back to draws no ring; a key draws it again,
  and so does the focus leaving the switcher: picked with the mouse, left with Tab and come back to with
  Shift+Tab, the ring shows (WCAG 2.4.7; first built without that, fixed in review).

Pictures: `switcher-50-hosts`, `switcher-long-host`, `switcher-one-space`.

### Code (D33.5)

- `Rollup` selected a new object each render; it reads through `useShallow`.
- Styles: new rules keep the cascade's order (`:where()` where a rule must not outrank a later base rule;
  classes on the cell's and the glyphs' svgs), so `biome` warns about nothing new.
- Tests: `StateCell`, `Sidebar`, `TitleBar`, `StatusBar`, `Hosts`, `SpaceSwitcher`, `ConnectionBlock`,
  `reorder`, `App` follow the new structure with no assertion loosened; new ones for the call, the bell's
  count and list, the switcher's heading and pointer, the empty tree, the ring, the kept "+", the kept
  "Since"; reducer tests of `callSeq` / `agentCalls` and of the loss's moment (`store.test.ts`). e2e:
  `states`, `state-cells` (the call, and its fade under reduced motion), `agents`, `groups`, `inbox`,
  `hosts`, `terminal-input`, `spaces`, `connection`, and `frame` (the frame's steps stay its own; Tab
  reaches the "+").
- Themes: `colors.window` joins the contrast checks (text, quiet text, states and the cell's edge on it),
  checked only when it is not the panel's colour, so a theme that leaves it unset gets no repeated
  warning; `docs/themes.md` says what the frame is and that its hover and selection are ink steps.

## 2. How each part was checked

Playwright on the mock transport, headless, Chromium and WebKit; both pairs; 1440 × 900 and the small and
narrow windows the inventory sets; empty, error, many items (50 hosts, 20 agents), long names; reduced motion.

- **Keyboard only.** Tab goes: the bell, the sidebar's resize handle, the space select, Refresh, Add
  project, then each row: its chevron, the row, its badges, its "+" (which fell to the page before this
  pass, §1), then the panes and the status bar's usage ring. In the tree the arrows move between rows and
  Left / Right fold them; the bell opens on Enter with its first item focused, the arrows go through it and
  Esc gives the focus back to the bell; the space select opens on the arrows (with many spaces, into its filter) and gives
  the focus back with its ring; the connection block takes the focus on Reconnect (Enter). WebKit's Tab
  skips buttons unless the system's keyboard navigation is on, as Safari's.
- **Screen readers (names and roles).** The title bar is a banner ("Hive", the button "Notifications", or
  "N pending: notifications"); the bell's list a menu named "Notifications" and described by its head and,
  empty, its note; the tree a navigation "Projects", each row's button named by the row, each chevron
  "Collapse x" / "Expand x", each badge by what it says ("Pull request #12: Open", "CI #101: failure"),
  each "+" "New chat in x", each state cell an image named by its state; the space select a combobox
  "Space" with a listbox, each host a named group; the status bar a contentinfo with the connection ("This
  Mac connected"), the usage ring a button named by its lines, the not-logged-in mark "x is not logged in:
  click to log in", the warnings with their reason as the title; the connection block an alertdialog
  labelled by its title.
- **The menu bar icon** (33.20; checked from `src-tauri/src/tray.rs` and its tests, not on screen, as no
  window is opened here; the human saw it in the app at 33.24). It is the Anel, drawn as a template (the
  menu bar's own colour, so it follows the system's appearance, not Hive's theme) while agents only work,
  are idle or ended, or wait for you once seen; amber (`#a36a00`) while one asks or waits for you unseen;
  red (`#cc323e`) on error. It changes at once, colour only (motion.md). Against a light menu bar
  (`#f6f6f6`) the amber is 4.2:1 and the red 4.8:1; against a dark one (`#1e1e1e`) 3.7:1 and 3.3:1; on a
  darker grey (`#2a2a2a`) the red falls to 2.8:1, under the 3:1 a mark needs. Not changed here: one red
  serves both appearances (Q5).

## 3. Kept as they are, and why

- **The worktree row's "+" still takes its place on hover** (the badges move left by its width). Put over
  the row's end it covered the pull request's and the run's badges, which are buttons (the Actions specs
  could not click them); kept in the row for every row, it would cost every name 26 px. The health marks now
  give way to it first.
- **Refresh and "+ Project" stay while there is no service**: they work again as soon as it answers.
- **The inset panes** (R's terminals and right panel as rounded panes on the frame) are the terminal
  area's (34.2) and the right panel's pass; the frame around them is in place (`.main` on `--window`).
- **One Dark and One Light's own contrast** on their bars and selection (`--text-3` 3.8:1 on One Dark's bar,
  the warning and error inks under 4.5:1 as text) is as before; the frame's ink steps raise it slightly.
- **`--text-4` icons** (disabled chevrons) on a selected row are under 3:1 in Hive Dark (2.96), as before.
- The probation components (Q9: 3, 4, 6, 7, 8, 10, 11) are not in this area: tabs are 34.2's; menus
  without icons, the toast, Settings as a view, the tooltip and the field error are 36.x's.

- **One Dark and One Light's state names in the tree** are no longer in their state's colour: the cell
  carries it (Q4).

## 4. For the human

### changes #4 — the bell's count in ink

`docs/hive.md` decision 4 (and the table row of 8.5) says "um só selo laranja", and R
(`identity/src/dir/r/00-base.css:77`) keeps the count amber. Built: the count is a number beside the bell
in ink (`--text`, 600), the bell amber while an agent waits. Why: amber as text is 3.99:1 on Hive Light's
bar, under AA's 4.5:1; as the bell (a mark) it needs 3:1 and passes. WCAG AA wins over the look; kept as
built until the human decides.

The other `docs/hive.md` lines this pass moves were approved with the identity (33.2 Q10, 33.23), for the
human's update: #32 (the frame), #52 (the agent row).

### Questions (each taken by default, each a pending ledger row)

- **Q1.** The frame's ink steps are the identity's structure (§5.5) and apply to every theme: a theme's
  `colors.hover` / `colors.selected` no longer colour the frame's rows, only everything else. Taken.
- **Q3.** A user theme that extends Hive Dark or Hive Light and sets `colors.bar` or `colors.panel` but not
  `colors.window` keeps Hive's frame colour; `docs/themes.md` says to set `colors.window` with them. Taken.
- **Q4.** One Dark and One Light lose the coloured state names in the tree, the cell carrying the colour;
  kept, as the identity's structure.
- **Q5.** The menu bar icon's red is 2.8:1 on a darker dark menu bar. Kept as approved at 33.24; a lighter
  red for a dark menu bar is the human's to ask for.

Ledger rows (pending): the frame and its tokens, the bell's count (changes #4), the call, the hover "+",
the ring and the account mark, the struck stopped command, the connection block, the switcher, the inset
panes, Q1, Q3, Q4, Q5.

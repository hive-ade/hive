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
  `#343536`). A selected row under the pointer keeps its 8 %: a further step takes Hive Light's quiet text
  to 4.22:1. The selected row's quiet title goes to full ink.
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
  the bell's, a mark at 3:1 (ledger row).
- The list is 400 px wide, rows 28 px. Its head says "N pending" (or "Nothing pending") with the next
  pending key; a pending row is in the tree's grammar (its cell, its title, where and the state, and since
  when); an item's text takes the room and its meta gives way first.
- "No notifications" is a note, no longer a disabled item.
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
- The usage ring is not shown for this Mac's space account that never logged in: it has no window to show,
  and its mark already says so (the two dim circles side by side are gone). A remote host's account already
  worked this way (27.11).

Pictures: `statusbar-disconnected`, `statusbar-hosts-down`, `statusbar-folder-warning` (One's pair),
`statusbar-account-not-logged-in`.

### The connection block (R k2)

- A small pane on the frame's colour: the title, its facts in rows (Service · "not answering", Since — the
  moment the app saw it go, Terminals — "back when it answers, if it still runs", Conversations — "kept by
  Claude Code · `claude --resume`"), the advice, then a foot with the system's reason as the plain mono line
  and Reconnect with its key.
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

Pictures: `tree-badges-narrow`, `tree-shared-terminals`, `tree-background-ended`, `tree-long-names-narrow`,
`window-empty`, `sidebar-host-down`.

### The space switcher

- With a host to open or close, every header keeps the caret's room, so "This Mac"'s dot lines up.
- A host with no spaces says its state once: its header's short state, and the hint only when the whole
  sentence says more.
- This Mac alone (no host added) has no heading; its group keeps its name for screen readers.
- Opened or picked with the pointer, the trigger the focus comes back to draws no ring; a key draws it again.

Pictures: `switcher-50-hosts`, `switcher-long-host`, `switcher-one-space`.

### Code (D33.5)

- `Rollup` selected a new object each render; it reads through `useShallow`.
- Styles: new rules keep the cascade's order (`:where()` where a rule must not outrank a later base rule;
  classes on the cell's and the glyphs' svgs), so `biome` warns about nothing new.
- Tests: `StateCell`, `Sidebar`, `TitleBar`, `StatusBar`, `Hosts`, `SpaceSwitcher`, `ConnectionBlock`,
  `reorder`, `App` follow the new structure with no assertion loosened; new ones for the call, the bell's
  count and list, the switcher's heading and pointer, the empty tree, the ring. e2e: `states`, `state-cells`
  (the call), `agents`, `groups`, `inbox`, `hosts`, `terminal-input`, `spaces`, `connection`.

## 2. Kept as they are, and why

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

## 3. For the human

- **No new changes #N.** What this pass applies was approved with the identity (33.2 Q10, 33.23); the
  `docs/hive.md` lines it moves, for the human's update: #32 (the frame), #52 (the agent row), and the
  table row "Um só selo laranja com os pendentes ainda não vistos" (8.5): the count is now a number beside
  the bell, amber only for agents.
- Ledger rows (pending): the bell's count in ink, the frame's fallback for themes without `colors.window`,
  the hover "+", the ring hidden for a never-logged-in account, the struck stopped command, the connection
  block's "Since" and "Terminals" words.

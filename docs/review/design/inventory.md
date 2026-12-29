# The design inventory (33.1)

Every screen, dialog, menu, panel, state and flow of Hive that the mock transport reaches, each with a picture in One Dark and One Light, grouped by the area pass that will review it (D33.3: every state, not a sample). Each area pass (33.3–33.8) uses its section as a checklist; 33.2 starts from [What looks generic](#what-looks-generic-332-starts-here). The design tokens, what the code uses and what 33.1 fixed are in [design-system.md](design-system.md).

## How the pictures are made

- Specs: `e2e/inventory/<area>.inv.ts` (and `<area>-linux.inv.ts` for what differs off a Mac), on the harness `e2e/inventory/shots.ts`: each state is reached on the mock transport (`src/transport/mock*.ts`), in both themes, and kept as `docs/review/design/inventory/<area>/<state>-<dark|light>.webp`. A state the mock never produces is reached by sending the service's message (`onMessage` of `src/connect.ts`) or by setting the store through a dev-server import, as `e2e/theme.ts` does; each row says how.
- Headless WebKit with the Mac's layout (the app's WKWebView on its main platform), a 1440×900 window at scale 1 unless a row names another size (640×500 is the smallest macOS window), a fixed clock, animations ended, the text caret hidden. Whole-window pictures only where the state is the window's layout; otherwise the element with a little of what surrounds it.
- Lossless WebP (written by `cwebp`, `brew install webp`): the same pixels give the same bytes, so a later run compares with these byte for byte. 2,520 pictures, 16.7 MB (the browser's PNGs were 57 MB).
- The pictures show the app after 33.1's token fixes ([design-system.md](design-system.md)); the notes were written while capturing, just before them, and give `src/styles.css` line numbers of then (the file is about 50 lines longer now). Two runs of the same code give the same bytes for all but 22 pictures (a caret, a drag's position, a scroll offset, the remove-merged dates): `dialogs/menu-tab-pinned`, `menu-tab-terminal`, `new-worktree-name-invalid`, `space-identity-warning`; `editor/find-empty`, `table-as-text`, `text-window`; `flows/edit-file-05-changed-on-disk`, `uninstall-01-what-goes`, `worktree-03-name-refused`; `panel/diff-statuses`, `files-drag-over-folder`, `files-drag-over-root`, `files-tree-closed`, `frame-folder-project`, `frame-project-selected`, `narrow-window`.
- Run them again, headless, from the repository's root: `E2E_PORT=<port> bunx playwright test -c e2e/inventory.config.ts [inventory/<area>.inv.ts]` (688 tests, about 10 minutes with 6 workers); `INVENTORY_OUT=<folder>` writes them elsewhere, to compare a change with the pictures kept. They are not part of `bun run e2e` or CI: pictures, not checks.

## Counts

| Area | Pass | States (rows) | Pictures | Size | Not reachable | Looks generic | Seen while capturing |
|---|---|---|---|---|---|---|---|
| [Sidebar, title bar, status bar](#the-sidebar-title-bar-and-status-bar-333) `chrome` | 33.3 | 172 | 344 | 1.8 MB | 13 | 14 | 26 |
| [Tabs, terminals, splits](#tabs-terminals-and-splits-334) `terminals` | 33.4 | 109 | 218 | 0.8 MB | 8 | 10 | 19 |
| [Editor, diff, reviews](#the-editor-the-diff-and-reviews-335) `editor` | 33.5 | 160 | 320 | 2.5 MB | 5 | 12 | 22 |
| [Right panel's views](#the-right-panels-views-336) `panel` | 33.6 | 220 | 440 | 2.8 MB | 14 | 18 | 39 |
| [Dialogs, palette, menus, toasts](#dialogs-the-palette-menus-and-toasts-337) `dialogs` | 33.7 | 199 | 398 | 2.9 MB | 19 | 11 | 19 |
| [Settings](#settings-337) `settings` | 33.7 | 215 | 430 | 2.6 MB | 6 | 12 | 18 |
| [Flows](#the-flows-338) `flows` | 33.8 | 185 | 370 | 3.4 MB | 10 | 14 | 35 |
| **All** | | **1260** | **2520** | **16.7 MB** | 75 | 91 | 178 |

Each area's rows are numbered (`chrome-1`, …) so a pass can tick them off. Each area also lists what the mock cannot reach ("Not reachable on the mock"), what looks generic, and what the capture noticed ("Seen while capturing"): the latter are leads for the area's pass, not fixed here (33.1 fixed the design tokens only, [design-system.md](design-system.md)).

### Not reachable on the mock, in short

- **Native, outside the page:** the macOS menu bar icon and its menu, the app menu, system notifications and permission prompts, native `title` tooltips, the pointer's shapes, an input method's composition text, the window's own buttons on macOS. No picture can hold them; 33.3 and 33.9 check them in the app.
- **What the mock answers too fast or never:** "Committing…", "Pushing…", "Searching files…", a file still loading, a service that refuses a setting's value, an update's download, "Move Hive to Applications" (translocation), uninstall failures, a terminal that cannot open, xterm's DOM renderer after a lost WebGL context. Where the app draws them from a service message, the spec sends that message instead and says so in the row; the rest is listed in each area.
- **Not states of this build:** three panes or a split in rows, tab groups, a "no hooks" badge, Settings → Updates.

## The sidebar, title bar and status bar (33.3)

Covers `src/shell/Sidebar.tsx`, `SpaceSwitcher.tsx`, `Hosts.tsx` (the status bar's host item and popover, the host-down note and overlay), `TitleBar.tsx` (the bell and its inbox, the update button, the window buttons), `StatusBar.tsx`, `Presence.tsx`, and what they draw from `icons.tsx`, `SearchField.tsx`, `resize.tsx`, `PullsView` / `RunsView` (the tree's badges), `PluginView` (a plugin's status item) and `ConnectionBlock` (as the bars show it).
Specs: `e2e/inventory/chrome.inv.ts` (macOS layout) and `chrome-linux.inv.ts` (a Linux user agent: window buttons, WSL's words). The tree is clipped to its rows, menus and popovers with 40 px around them, title bar items with 12 px, status bar slots with 6 px, the connection block with 24 px. The clock is fixed at 2026-12-19 15:00 (-03), so times read "0s" or the same minutes in every run. States on `?mock=remote` / `?mock=guest` are opened without waiting for "connected" (one item sums up every link there) and themed once the links are in.

### The whole window

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-1 | The window as it starts: two projects, nothing selected | `/` | [dark](inventory/chrome/window-default-dark.webp) · [light](inventory/chrome/window-default-light.webp) |
| chrome-2 | No projects: the sidebar's hint, the centre's empty state | `/?mock=empty` | [dark](inventory/chrome/window-empty-dark.webp) · [light](inventory/chrome/window-empty-light.webp) |
| chrome-3 | Seven agents in every state the mock has, the bell's count | `/?mock=states` | [dark](inventory/chrome/window-states-dark.webp) · [light](inventory/chrome/window-states-light.webp) |
| chrome-4 | The sidebar at its narrowest (200 px) | `/?mock=states`, store patch `sidebarWidth: 200` | [dark](inventory/chrome/window-sidebar-narrowest-dark.webp) · [light](inventory/chrome/window-sidebar-narrowest-light.webp) |
| chrome-5 | The sidebar at its widest (440 px) | `/?mock=states`, store patch `sidebarWidth: 440` | [dark](inventory/chrome/window-sidebar-widest-dark.webp) · [light](inventory/chrome/window-sidebar-widest-light.webp) |
| chrome-6 | A remote space shown: the trigger names its host, the tree and the account are the host's | `/?mock=remote`, the switcher's "Default · gpu-box" | [dark](inventory/chrome/window-remote-space-dark.webp) · [light](inventory/chrome/window-remote-space-light.webp) |
| chrome-7 | The shown host's link down: the note over the dimmed tree, the overlay over the terminal, "1 host down" | `/?mock=remote`, gpu-box's space, a terminal in `main`, type `echo up` then `drop-link` | [dark](inventory/chrome/window-host-down-dark.webp) · [light](inventory/chrome/window-host-down-light.webp) |
| chrome-8 | Alice's Hive joined as a Viewer: her chip, shared terminals, "Viewer on alice's Hive" | `/?mock=guest`, the switcher's "Default · alice@gpu-box" | [dark](inventory/chrome/window-guest-viewer-dark.webp) · [light](inventory/chrome/window-guest-viewer-light.webp) |
| chrome-9 | The service lost: the connection block over the window | `/?mock=disconnected` | [dark](inventory/chrome/window-disconnected-dark.webp) · [light](inventory/chrome/window-disconnected-light.webp) |
| chrome-10 | The smallest window on macOS (640 × 500), with the update button | `/?mock=update`, viewport 640 × 500 | [dark](inventory/chrome/window-smallest-dark.webp) · [light](inventory/chrome/window-smallest-light.webp) |
| chrome-11 | The smallest window on a joined Hive while following Alice | `/?mock=guest`, alice's space, click her chip, viewport 640 × 500 | [dark](inventory/chrome/window-smallest-guest-dark.webp) · [light](inventory/chrome/window-smallest-guest-light.webp) |

### The sidebar's header and edge

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-12 | The whole sidebar as it starts | `/` | [dark](inventory/chrome/sidebar-default-dark.webp) · [light](inventory/chrome/sidebar-default-light.webp) |
| chrome-13 | The header: space switcher, Refresh, "+ Project" | `/` | [dark](inventory/chrome/sidebar-header-dark.webp) · [light](inventory/chrome/sidebar-header-light.webp) |
| chrome-14 | Refresh under the pointer | hover "Refresh worktrees" | [dark](inventory/chrome/sidebar-header-refresh-hover-dark.webp) · [light](inventory/chrome/sidebar-header-refresh-hover-light.webp) |
| chrome-15 | "+ Project" under the pointer | hover "Add project" | [dark](inventory/chrome/sidebar-header-add-hover-dark.webp) · [light](inventory/chrome/sidebar-header-add-hover-light.webp) |
| chrome-16 | The switcher's trigger under the pointer | hover the "Space" combobox | [dark](inventory/chrome/sidebar-header-space-hover-dark.webp) · [light](inventory/chrome/sidebar-header-space-hover-light.webp) |
| chrome-17 | Keyboard focus ring on the switcher's trigger | Shift, then focus the trigger | [dark](inventory/chrome/sidebar-header-space-focus-dark.webp) · [light](inventory/chrome/sidebar-header-space-focus-light.webp) |
| chrome-18 | Keyboard focus ring on Refresh | Shift, then focus | [dark](inventory/chrome/sidebar-header-refresh-focus-dark.webp) · [light](inventory/chrome/sidebar-header-refresh-focus-light.webp) |
| chrome-19 | Keyboard focus ring on "+ Project" | Shift, then focus | [dark](inventory/chrome/sidebar-header-add-focus-dark.webp) · [light](inventory/chrome/sidebar-header-add-focus-light.webp) |
| chrome-20 | The resize handle under the pointer (the header's edge) | `/?mock=states`, hover the "Resize the sidebar" separator | [dark](inventory/chrome/sidebar-resize-hover-dark.webp) · [light](inventory/chrome/sidebar-resize-hover-light.webp) |
| chrome-21 | Keyboard focus on the resize handle | Shift, then focus the separator | [dark](inventory/chrome/sidebar-resize-focus-dark.webp) · [light](inventory/chrome/sidebar-resize-focus-light.webp) |

### The project tree

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-22 | A project selected | `/`, click `shop` | [dark](inventory/chrome/tree-project-selected-dark.webp) · [light](inventory/chrome/tree-project-selected-light.webp) |
| chrome-23 | A worktree selected | click `fix-login` | [dark](inventory/chrome/tree-worktree-selected-dark.webp) · [light](inventory/chrome/tree-worktree-selected-light.webp) |
| chrome-24 | A worktree under the pointer: its tint and its "new chat" + | hover `feat-checkout` | [dark](inventory/chrome/tree-worktree-hover-dark.webp) · [light](inventory/chrome/tree-worktree-hover-light.webp) |
| chrome-25 | The "new chat" + under the pointer | hover its + | [dark](inventory/chrome/tree-new-chat-hover-dark.webp) · [light](inventory/chrome/tree-new-chat-hover-light.webp) |
| chrome-26 | A project row under the pointer | hover `api` | [dark](inventory/chrome/tree-project-hover-dark.webp) · [light](inventory/chrome/tree-project-hover-light.webp) |
| chrome-27 | A project's chevron under the pointer | hover `api`'s chevron | [dark](inventory/chrome/tree-chevron-hover-dark.webp) · [light](inventory/chrome/tree-chevron-hover-light.webp) |
| chrome-28 | Keyboard focus ring on a worktree row | focus `fix-login`, ↓ | [dark](inventory/chrome/tree-worktree-focus-dark.webp) · [light](inventory/chrome/tree-worktree-focus-light.webp) |
| chrome-29 | Keyboard focus ring on a project row | ↓ again, to `api` | [dark](inventory/chrome/tree-project-focus-dark.webp) · [light](inventory/chrome/tree-project-focus-light.webp) |
| chrome-30 | Keyboard focus ring on a chevron | focus "Collapse api" | [dark](inventory/chrome/tree-chevron-focus-dark.webp) · [light](inventory/chrome/tree-chevron-focus-light.webp) |
| chrome-31 | Keyboard focus on a row's +, which shows while the keyboard is in the row | focus `refactor-auth`, then its + | [dark](inventory/chrome/tree-new-chat-focus-dark.webp) · [light](inventory/chrome/tree-new-chat-focus-light.webp) |
| chrome-32 | One project collapsed | click "Collapse shop" | [dark](inventory/chrome/tree-project-collapsed-dark.webp) · [light](inventory/chrome/tree-project-collapsed-light.webp) |
| chrome-33 | Every project collapsed | also "Collapse api" | [dark](inventory/chrome/tree-all-collapsed-dark.webp) · [light](inventory/chrome/tree-all-collapsed-light.webp) |
| chrome-34 | No projects: "No projects" (the whole sidebar) | `/?mock=empty` | [dark](inventory/chrome/tree-empty-dark.webp) · [light](inventory/chrome/tree-empty-light.webp) |
| chrome-35 | A new space with no projects (the whole sidebar) | `/`, "New space…" twice ("Work", then a long name) | [dark](inventory/chrome/tree-empty-space-dark.webp) · [light](inventory/chrome/tree-empty-space-light.webp) |
| chrome-36 | Long project and branch names, one-letter names, Japanese names, a project whose worktrees could not be listed | `/`, `projects` and `spaces` messages sent | [dark](inventory/chrome/tree-long-names-dark.webp) · [light](inventory/chrome/tree-long-names-light.webp) |
| chrome-37 | The same at 200 px | store patch `sidebarWidth: 200` | [dark](inventory/chrome/tree-long-names-narrow-dark.webp) · [light](inventory/chrome/tree-long-names-narrow-light.webp) |
| chrome-38 | 30 projects (the whole sidebar) | `/`, `projects` sent with 30 repositories | [dark](inventory/chrome/tree-many-projects-dark.webp) · [light](inventory/chrome/tree-many-projects-light.webp) |
| chrome-39 | 30 projects scrolled: the header stays, the scrollbar shows | scroll the tree to 600 px, hover it | [dark](inventory/chrome/tree-many-projects-scrolled-dark.webp) · [light](inventory/chrome/tree-many-projects-scrolled-light.webp) |
| chrome-40 | A group with two repositories, a plain-folder project and a review worktree under `main` | `/`, Add project `/home/user/work` and `/home/user/projects/notes`; `main`'s menu → "Review in a new worktree…" → Create review | [dark](inventory/chrome/tree-group-folder-review-dark.webp) · [light](inventory/chrome/tree-group-folder-review-light.webp) |
| chrome-41 | The group's row under the pointer: its own + | hover `work` | [dark](inventory/chrome/tree-group-hover-dark.webp) · [light](inventory/chrome/tree-group-hover-light.webp) |

### Worktree badges

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-42 | Every health mark (ahead, behind, lines, files only, merged, none, huge counts), every pull request state (open, draft, merged, closed), every run state (passing, running, skipped, failing), a review badge | `/`, `projects`, `pulls` and `runs` sent for a project `badges` | [dark](inventory/chrome/tree-badges-dark.webp) · [light](inventory/chrome/tree-badges-light.webp) |
| chrome-43 | A pull request badge under the pointer (its row) | hover `#12` | [dark](inventory/chrome/tree-badge-pull-hover-dark.webp) · [light](inventory/chrome/tree-badge-pull-hover-light.webp) |
| chrome-44 | Every badge at 200 px | store patch `sidebarWidth: 200` | [dark](inventory/chrome/tree-badges-narrow-dark.webp) · [light](inventory/chrome/tree-badges-narrow-light.webp) |
| chrome-45 | Every badge at 440 px | store patch `sidebarWidth: 440` | [dark](inventory/chrome/tree-badges-wide-dark.webp) · [light](inventory/chrome/tree-badges-wide-light.webp) |

### The tree's context menus

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-46 | A project's menu | `/`, right-click `shop` | [dark](inventory/chrome/tree-menu-project-dark.webp) · [light](inventory/chrome/tree-menu-project-light.webp) |
| chrome-47 | A linked worktree's menu (with the project's scripts) | right-click `fix-login` | [dark](inventory/chrome/tree-menu-worktree-dark.webp) · [light](inventory/chrome/tree-menu-worktree-light.webp) |
| chrome-48 | The main worktree's menu | right-click `shop`'s `main` | [dark](inventory/chrome/tree-menu-main-worktree-dark.webp) · [light](inventory/chrome/tree-menu-main-worktree-light.webp) |

### Agents, subagents and background commands

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-49 | Agents running subagents, waiting for permission, waiting for you, error, ended, working, idle, with their subagent lines, times and context share | `/?mock=states` | [dark](inventory/chrome/tree-states-dark.webp) · [light](inventory/chrome/tree-states-light.webp) |
| chrome-50 | The same at 200 px | store patch `sidebarWidth: 200` | [dark](inventory/chrome/tree-states-narrow-dark.webp) · [light](inventory/chrome/tree-states-narrow-light.webp) |
| chrome-51 | The same at 440 px | store patch `sidebarWidth: 440` | [dark](inventory/chrome/tree-states-wide-dark.webp) · [light](inventory/chrome/tree-states-wide-light.webp) |
| chrome-52 | Two worktrees collapsed: each shows its most urgent state at the right | collapse `fix-login` and `refactor-auth` | [dark](inventory/chrome/tree-states-worktrees-collapsed-dark.webp) · [light](inventory/chrome/tree-states-worktrees-collapsed-light.webp) |
| chrome-53 | Both projects collapsed: their most urgent state | collapse `shop` and `api` | [dark](inventory/chrome/tree-states-projects-collapsed-dark.webp) · [light](inventory/chrome/tree-states-projects-collapsed-light.webp) |
| chrome-54 | The states the mock's agents lack: waiting for plan approval, for your answer, an unseen and a seen (muted) "waiting for you" | `/?mock=states`, four `agent_state` messages sent (`api` only) | [dark](inventory/chrome/tree-states-more-dark.webp) · [light](inventory/chrome/tree-states-more-light.webp) |
| chrome-55 | An agent row with a title and a `hive badge`, its neighbour selected (its terminal shown) | `/`, two fake `claude` in `fix-login` terminals; `title …`, `hive badge api`, `state waiting_permission` typed | [dark](inventory/chrome/tree-agent-selected-dark.webp) · [light](inventory/chrome/tree-agent-selected-light.webp) |
| chrome-56 | An agent row under the pointer | hover the first agent | [dark](inventory/chrome/tree-agent-hover-dark.webp) · [light](inventory/chrome/tree-agent-hover-light.webp) |
| chrome-57 | Keyboard focus ring on an agent row | Shift, then focus it | [dark](inventory/chrome/tree-agent-focus-dark.webp) · [light](inventory/chrome/tree-agent-focus-light.webp) |
| chrome-58 | Dragged over its neighbour's lower half: the drop line after it | `dragstart` / `dragover` dispatched from `page.evaluate` | [dark](inventory/chrome/tree-agent-drop-after-dark.webp) · [light](inventory/chrome/tree-agent-drop-after-light.webp) |
| chrome-59 | Dragged over its neighbour's upper half: the drop line before it | same, upper half | [dark](inventory/chrome/tree-agent-drop-before-dark.webp) · [light](inventory/chrome/tree-agent-drop-before-light.webp) |
| chrome-60 | A working agent's subagent and five background commands running (described, plain, started by a subagent, a monitor of a subagent that left, a nameless monitor) | `/?mock=states`, an `agent_state` with `background` sent for `refactor-auth`'s agent | [dark](inventory/chrome/tree-background-running-dark.webp) · [light](inventory/chrome/tree-background-running-light.webp) |
| chrome-61 | The same commands ended: done, exit 3, failed, stopped, ended | the same message with `ended` on each | [dark](inventory/chrome/tree-background-ended-dark.webp) · [light](inventory/chrome/tree-background-ended-light.webp) |

### The space switcher

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-62 | Open with one space on this Mac | `/`, click the "Space" combobox | [dark](inventory/chrome/switcher-one-space-dark.webp) · [light](inventory/chrome/switcher-one-space-light.webp) |
| chrome-63 | The keyboard on "New space…" | ↓ | [dark](inventory/chrome/switcher-action-active-dark.webp) · [light](inventory/chrome/switcher-action-active-light.webp) |
| chrome-64 | The trigger with a long space name (the header) | "New space…" → `Work`, then `Client: a space with a very long name that does not fit` | [dark](inventory/chrome/switcher-trigger-long-name-dark.webp) · [light](inventory/chrome/switcher-trigger-long-name-light.webp) |
| chrome-65 | Open with three spaces, the long one current | click the trigger | [dark](inventory/chrome/switcher-spaces-dark.webp) · [light](inventory/chrome/switcher-spaces-light.webp) |
| chrome-66 | A space under the pointer | hover `Work` | [dark](inventory/chrome/switcher-space-hover-dark.webp) · [light](inventory/chrome/switcher-space-hover-light.webp) |
| chrome-67 | Open with a remote host: a section per host, each with its dot | `/?mock=remote`, click the trigger | [dark](inventory/chrome/switcher-remote-dark.webp) · [light](inventory/chrome/switcher-remote-light.webp) |
| chrome-68 | The whole sidebar in the remote space | pick "Default · gpu-box" | [dark](inventory/chrome/sidebar-remote-space-dark.webp) · [light](inventory/chrome/sidebar-remote-space-light.webp) |
| chrome-69 | Open again, the remote space ticked | click the trigger | [dark](inventory/chrome/switcher-remote-shown-dark.webp) · [light](inventory/chrome/switcher-remote-shown-light.webp) |
| chrome-70 | Three hosts, one down (dimmed, its state named) | `/?mock=remote&hosts=3`, click the trigger | [dark](inventory/chrome/switcher-3-hosts-dark.webp) · [light](inventory/chrome/switcher-3-hosts-light.webp) |
| chrome-71 | 50 hosts: a filter on top, the shown host open, the others collapsed | `/?mock=remote&hosts=50`, click the trigger | [dark](inventory/chrome/switcher-50-hosts-dark.webp) · [light](inventory/chrome/switcher-50-hosts-light.webp) |
| chrome-72 | 50 hosts, three sections opened (one reconnecting, one disconnected with its reason) | click `build-06`, `build-03`, `build-05` | [dark](inventory/chrome/switcher-50-hosts-opened-dark.webp) · [light](inventory/chrome/switcher-50-hosts-opened-light.webp) |
| chrome-73 | The filter narrowing to "work" | type `work` in "Filter spaces" | [dark](inventory/chrome/switcher-50-hosts-filter-dark.webp) · [light](inventory/chrome/switcher-50-hosts-filter-light.webp) |
| chrome-74 | The filter with no match | type `nothing-like-this` | [dark](inventory/chrome/switcher-50-hosts-no-match-dark.webp) · [light](inventory/chrome/switcher-50-hosts-no-match-light.webp) |
| chrome-75 | Hosts with a long name and a long reason, installing, connecting, at 200 px | `/?mock=remote`, three `host_link` messages sent, store patch `sidebarWidth: 200` | [dark](inventory/chrome/switcher-long-host-dark.webp) · [light](inventory/chrome/switcher-long-host-light.webp) |
| chrome-76 | The shown host down: its space dimmed, not pickable | the host-down path (chrome-7), then the trigger | [dark](inventory/chrome/switcher-host-down-dark.webp) · [light](inventory/chrome/switcher-host-down-light.webp) |
| chrome-77 | On a joined Hive: no "Edit space…" | `/?mock=guest`, alice's space, the trigger | [dark](inventory/chrome/switcher-guest-dark.webp) · [light](inventory/chrome/switcher-guest-light.webp) |

### Remote hosts: the status bar's item, its popover, a host down

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-78 | The hosts item: "1 host" (the whole status bar) | `/?mock=remote` | [dark](inventory/chrome/statusbar-hosts-1-dark.webp) · [light](inventory/chrome/statusbar-hosts-1-light.webp) |
| chrome-79 | The hosts item under the pointer (the left slot) | hover it | [dark](inventory/chrome/statusbar-hosts-hover-dark.webp) · [light](inventory/chrome/statusbar-hosts-hover-light.webp) |
| chrome-80 | The popover with one host: this Mac "shown", gpu-box | click the item | [dark](inventory/chrome/hosts-popover-1-dark.webp) · [light](inventory/chrome/hosts-popover-1-light.webp) |
| chrome-81 | "Hosts settings…" under the pointer | hover it | [dark](inventory/chrome/hosts-popover-settings-hover-dark.webp) · [light](inventory/chrome/hosts-popover-settings-hover-light.webp) |
| chrome-82 | The whole sidebar with its host down: "Reconnecting to gpu-box…", Reconnect, the tree dimmed | the host-down path (chrome-7) | [dark](inventory/chrome/sidebar-host-down-dark.webp) · [light](inventory/chrome/sidebar-host-down-light.webp) |
| chrome-83 | "1 host down" in the warning colour (the whole status bar) | same | [dark](inventory/chrome/statusbar-hosts-down-dark.webp) · [light](inventory/chrome/statusbar-hosts-down-light.webp) |
| chrome-84 | The note's Reconnect under the pointer | hover it | [dark](inventory/chrome/sidebar-host-down-hover-dark.webp) · [light](inventory/chrome/sidebar-host-down-hover-light.webp) |
| chrome-85 | The popover with the host reconnecting: first, with Reconnect | click the hosts item | [dark](inventory/chrome/hosts-popover-down-dark.webp) · [light](inventory/chrome/hosts-popover-down-light.webp) |
| chrome-86 | The popover's Reconnect under the pointer | hover "Reconnect gpu-box" | [dark](inventory/chrome/hosts-popover-reconnect-hover-dark.webp) · [light](inventory/chrome/hosts-popover-reconnect-hover-light.webp) |
| chrome-87 | A host stopped by a network failure: "disconnected: …" | `/?mock=remote`, a terminal in `main`, type `stop-link`, click the item | [dark](inventory/chrome/hosts-popover-disconnected-dark.webp) · [light](inventory/chrome/hosts-popover-disconnected-light.webp) |
| chrome-88 | "1 of 3 hosts down" (the whole status bar) | `/?mock=remote&hosts=3` | [dark](inventory/chrome/statusbar-hosts-3-dark.webp) · [light](inventory/chrome/statusbar-hosts-3-light.webp) |
| chrome-89 | The popover with 3 hosts, the down one first | click the item | [dark](inventory/chrome/hosts-popover-3-dark.webp) · [light](inventory/chrome/hosts-popover-3-light.webp) |
| chrome-90 | "15 of 50 hosts down" (the whole status bar) | `/?mock=remote&hosts=50` | [dark](inventory/chrome/statusbar-hosts-50-dark.webp) · [light](inventory/chrome/statusbar-hosts-50-light.webp) |
| chrome-91 | The popover with 50 hosts: a filter, the down ones first, Reconnect and "Restart the remote service" | click the item | [dark](inventory/chrome/hosts-popover-50-dark.webp) · [light](inventory/chrome/hosts-popover-50-light.webp) |
| chrome-92 | The popover's filter narrowing to `build-1` | type in "Filter hosts" | [dark](inventory/chrome/hosts-popover-50-filter-dark.webp) · [light](inventory/chrome/hosts-popover-50-filter-light.webp) |
| chrome-93 | The popover's filter with no match | type `nothing-like-this` | [dark](inventory/chrome/hosts-popover-50-no-match-dark.webp) · [light](inventory/chrome/hosts-popover-50-no-match-light.webp) |
| chrome-94 | "2 of 4 hosts connecting" (the whole status bar) | `/?mock=remote`, `host_link` connecting, installing and connected-shared sent | [dark](inventory/chrome/statusbar-hosts-connecting-dark.webp) · [light](inventory/chrome/statusbar-hosts-connecting-light.webp) |
| chrome-95 | The popover with links coming up: connecting, installing Hive (aarch64), connected, shared | click the item | [dark](inventory/chrome/hosts-popover-coming-up-dark.webp) · [light](inventory/chrome/hosts-popover-coming-up-light.webp) |
| chrome-96 | The popover on a joined Hive: "connected as Dev (Viewer)" | `/?mock=guest`, alice's space, click the item | [dark](inventory/chrome/hosts-popover-guest-dark.webp) · [light](inventory/chrome/hosts-popover-guest-light.webp) |
| chrome-97 | A joined Hive that dropped this app past a cap: "dropped, reconnecting since …" | `/?mock=guest`, a terminal in `fix-login`, type `limit-link`, click the item | [dark](inventory/chrome/hosts-popover-dropped-dark.webp) · [light](inventory/chrome/hosts-popover-dropped-light.webp) |

### A joined Hive: presence, roles, shared terminals

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-98 | The whole sidebar as a Viewer: no "+ Project", no "new chat", shared terminals under their worktrees, Alice's chip on `main` | `/?mock=guest`, alice's space | [dark](inventory/chrome/sidebar-guest-viewer-dark.webp) · [light](inventory/chrome/sidebar-guest-viewer-light.webp) |
| chrome-99 | The title bar with Alice's chip and the bell's mention count | same | [dark](inventory/chrome/titlebar-presence-dark.webp) · [light](inventory/chrome/titlebar-presence-light.webp) |
| chrome-100 | The status bar: "Dev · Viewer on alice's Hive" | same | [dark](inventory/chrome/statusbar-guest-viewer-dark.webp) · [light](inventory/chrome/statusbar-guest-viewer-light.webp) |
| chrome-101 | Alice's chip under the pointer | hover "Follow Alice Liddell" | [dark](inventory/chrome/titlebar-presence-hover-dark.webp) · [light](inventory/chrome/titlebar-presence-hover-light.webp) |
| chrome-102 | Keyboard focus ring on her chip | Shift, then focus it | [dark](inventory/chrome/titlebar-presence-focus-dark.webp) · [light](inventory/chrome/titlebar-presence-focus-light.webp) |
| chrome-103 | Following her: "Following Alice Liddell · Stop" (the title bar) | click her chip | [dark](inventory/chrome/titlebar-following-dark.webp) · [light](inventory/chrome/titlebar-following-light.webp) |
| chrome-104 | Stop under the pointer | hover Stop | [dark](inventory/chrome/titlebar-following-stop-hover-dark.webp) · [light](inventory/chrome/titlebar-following-stop-hover-light.webp) |
| chrome-105 | Eight people, one away and one reconnecting (dimmed chips) in the title bar | `/?mock=guest`, alice's space, a `presence` message with eight people sent | [dark](inventory/chrome/titlebar-presence-many-dark.webp) · [light](inventory/chrome/titlebar-presence-many-light.webp) |
| chrome-106 | The same people as marks on the worktree rows | same | [dark](inventory/chrome/tree-presence-marks-dark.webp) · [light](inventory/chrome/tree-presence-marks-light.webp) |
| chrome-107 | The whole sidebar as a Collaborator: the "new chat" + back | `/?mock=guest&role=collaborator`, alice's space | [dark](inventory/chrome/sidebar-guest-collaborator-dark.webp) · [light](inventory/chrome/sidebar-guest-collaborator-light.webp) |
| chrome-108 | The status bar: "Dev · Collaborator on alice's Hive" | same | [dark](inventory/chrome/statusbar-guest-collaborator-dark.webp) · [light](inventory/chrome/statusbar-guest-collaborator-light.webp) |
| chrome-109 | A shared service's terminals under their worktrees, tagged with their opener | `/?mock=shared` | [dark](inventory/chrome/tree-shared-terminals-dark.webp) · [light](inventory/chrome/tree-shared-terminals-light.webp) |
| chrome-110 | A shared terminal's row under the pointer | hover `Terminal 101` | [dark](inventory/chrome/tree-shared-terminal-hover-dark.webp) · [light](inventory/chrome/tree-shared-terminal-hover-light.webp) |
| chrome-111 | A teammate's chip on an agent's row (she has its terminal open) | `/?mock=guest&role=collaborator`, alice's space, a fake `claude` in `main`; store patch giving its terminal a shared id, a `presence` message with her on it | [dark](inventory/chrome/tree-agent-presence-dark.webp) · [light](inventory/chrome/tree-agent-presence-light.webp) |

### The title bar: the bell and its inbox

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-112 | The title bar with nothing pending | `/` | [dark](inventory/chrome/titlebar-default-dark.webp) · [light](inventory/chrome/titlebar-default-light.webp) |
| chrome-113 | The bell under the pointer | hover it | [dark](inventory/chrome/titlebar-bell-hover-dark.webp) · [light](inventory/chrome/titlebar-bell-hover-light.webp) |
| chrome-114 | Keyboard focus ring on the bell | Shift, then focus it | [dark](inventory/chrome/titlebar-bell-focus-dark.webp) · [light](inventory/chrome/titlebar-bell-focus-light.webp) |
| chrome-115 | The inbox empty: "No notifications" | click the bell | [dark](inventory/chrome/inbox-empty-dark.webp) · [light](inventory/chrome/inbox-empty-light.webp) |
| chrome-116 | Three agents pending: the filled bell and its count | `/`, fake `claude` in `fix-login`, `feat-checkout`, `refactor-auth`, moved to waiting for permission, waiting for you, error | [dark](inventory/chrome/titlebar-bell-pending-dark.webp) · [light](inventory/chrome/titlebar-bell-pending-light.webp) |
| chrome-117 | The inbox with every kind of item: pending agents, a host's summary, an ended agent's and a closed terminal's (disabled), a merged and a closed pull request's offers, a usage alert, a program's notification, commands finished and failed | `command_finished`, `terminal_notification`, `usage_alert`, `pull_ended` sent; store items added with `addToInbox`; click the bell | [dark](inventory/chrome/inbox-items-dark.webp) · [light](inventory/chrome/inbox-items-light.webp) |
| chrome-118 | An inbox item under the pointer | hover the second item | [dark](inventory/chrome/inbox-item-hover-dark.webp) · [light](inventory/chrome/inbox-item-hover-light.webp) |
| chrome-119 | After opening once: the bell without its count | Esc | [dark](inventory/chrome/titlebar-bell-seen-dark.webp) · [light](inventory/chrome/titlebar-bell-seen-light.webp) |
| chrome-120 | Opened from the keyboard: the focus on its first item | focus the bell, Enter | [dark](inventory/chrome/inbox-item-focus-dark.webp) · [light](inventory/chrome/inbox-item-focus-light.webp) |
| chrome-121 | 40 more alerts: the list scrolls, items name their space | 40 items added with `addToInbox`, click the bell | [dark](inventory/chrome/inbox-many-dark.webp) · [light](inventory/chrome/inbox-many-light.webp) |
| chrome-122 | The bell with an unread mention (the bell only) | `/?mock=guest`, alice's space | [dark](inventory/chrome/titlebar-bell-mention-dark.webp) · [light](inventory/chrome/titlebar-bell-mention-light.webp) |
| chrome-123 | The inbox with her mention and the shared Hive's "Alert me for every shared agent", off | click the bell | [dark](inventory/chrome/inbox-mention-dark.webp) · [light](inventory/chrome/inbox-mention-light.webp) |
| chrome-124 | The same choice on | click it | [dark](inventory/chrome/inbox-alert-every-on-dark.webp) · [light](inventory/chrome/inbox-alert-every-on-light.webp) |

### The title bar: update, layout, full screen

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-125 | An update ready: "Restart to update to v9.9.9" | `/?mock=update` | [dark](inventory/chrome/titlebar-update-dark.webp) · [light](inventory/chrome/titlebar-update-light.webp) |
| chrome-126 | The update button under the pointer | hover it | [dark](inventory/chrome/titlebar-update-hover-dark.webp) · [light](inventory/chrome/titlebar-update-hover-light.webp) |
| chrome-127 | Keyboard focus ring on the update button | Shift, then focus it | [dark](inventory/chrome/titlebar-update-focus-dark.webp) · [light](inventory/chrome/titlebar-update-focus-light.webp) |
| chrome-128 | Restarting: the button disabled, "Restarting…" | store patch `update: { installing: true }` | [dark](inventory/chrome/titlebar-update-restarting-dark.webp) · [light](inventory/chrome/titlebar-update-restarting-light.webp) |
| chrome-129 | A plugin's layout: no bell, the update at the right | `/?mock=update&layout=tidy` | [dark](inventory/chrome/titlebar-layout-tidy-dark.webp) · [light](inventory/chrome/titlebar-layout-tidy-light.webp) |
| chrome-130 | The same layout's status bar: the version first | same | [dark](inventory/chrome/statusbar-layout-tidy-dark.webp) · [light](inventory/chrome/statusbar-layout-tidy-light.webp) |
| chrome-131 | Full screen: no room kept for the traffic lights | `/`, `data-fullscreen` set on the bar from `page.evaluate` | [dark](inventory/chrome/titlebar-fullscreen-dark.webp) · [light](inventory/chrome/titlebar-fullscreen-light.webp) |

### The status bar: session usage

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-132 | The status bar as it starts: place, usage ring at 42%, version | `/` | [dark](inventory/chrome/statusbar-default-dark.webp) · [light](inventory/chrome/statusbar-default-light.webp) |
| chrome-133 | The ring's tooltip: session and week, their resets | hover the ring | [dark](inventory/chrome/statusbar-usage-tip-dark.webp) · [light](inventory/chrome/statusbar-usage-tip-light.webp) |
| chrome-134 | The tooltip from keyboard focus | Shift, then focus the ring | [dark](inventory/chrome/statusbar-usage-focus-dark.webp) · [light](inventory/chrome/statusbar-usage-focus-light.webp) |
| chrome-135 | 86%: the warning colour (the right slot) | `session_usage` with 86% and 97% and forecast limits sent | [dark](inventory/chrome/statusbar-usage-warning-dark.webp) · [light](inventory/chrome/statusbar-usage-warning-light.webp) |
| chrome-136 | The warning tooltip with "At this pace: limit at …" lines | hover the ring | [dark](inventory/chrome/statusbar-usage-warning-tip-dark.webp) · [light](inventory/chrome/statusbar-usage-warning-tip-light.webp) |
| chrome-137 | A full window (100%), no week (the right slot) | `session_usage` 100%, `week: null` sent | [dark](inventory/chrome/statusbar-usage-full-dark.webp) · [light](inventory/chrome/statusbar-usage-full-light.webp) |
| chrome-138 | The week alone: its tooltip | `session_usage` with `usage: null`, week 12% sent; hover | [dark](inventory/chrome/statusbar-usage-week-only-tip-dark.webp) · [light](inventory/chrome/statusbar-usage-week-only-tip-light.webp) |
| chrome-139 | No usage yet: the dim empty ring (the right slot) | `session_usage` with both null sent | [dark](inventory/chrome/statusbar-usage-empty-dark.webp) · [light](inventory/chrome/statusbar-usage-empty-light.webp) |
| chrome-140 | The empty ring's tooltip: "No usage yet…" | hover | [dark](inventory/chrome/statusbar-usage-empty-tip-dark.webp) · [light](inventory/chrome/statusbar-usage-empty-tip-light.webp) |

### The status bar: the space's Claude account

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-141 | The account's name, shown once there are two accounts (the whole status bar) | `/`, ⌘, → Accounts → New account `Work` (an existing folder) → Add, Esc | [dark](inventory/chrome/statusbar-account-dark.webp) · [light](inventory/chrome/statusbar-account-light.webp) |
| chrome-142 | The account's name under the pointer (the right slot) | hover it | [dark](inventory/chrome/statusbar-account-hover-dark.webp) · [light](inventory/chrome/statusbar-account-hover-light.webp) |
| chrome-143 | Keyboard focus ring on it | Shift, then focus it | [dark](inventory/chrome/statusbar-account-focus-dark.webp) · [light](inventory/chrome/statusbar-account-focus-light.webp) |
| chrome-144 | An account that never logged in: its mark, disabled with no worktree selected, and no usage | click the name → Edit space → Claude account `Work` → Save | [dark](inventory/chrome/statusbar-account-not-logged-in-dark.webp) · [light](inventory/chrome/statusbar-account-not-logged-in-light.webp) |
| chrome-145 | The mark enabled, under the pointer | select `fix-login`, hover the mark | [dark](inventory/chrome/statusbar-account-mark-hover-dark.webp) · [light](inventory/chrome/statusbar-account-mark-hover-light.webp) |
| chrome-146 | A remote space's account: the host's own (the whole status bar) | `/?mock=remote`, gpu-box's space | [dark](inventory/chrome/statusbar-remote-account-dark.webp) · [light](inventory/chrome/statusbar-remote-account-light.webp) |
| chrome-147 | No Claude on the host: "No Claude on gpu-box", no ring | a terminal in `main`, type `no-claude` | [dark](inventory/chrome/statusbar-remote-no-claude-dark.webp) · [light](inventory/chrome/statusbar-remote-no-claude-light.webp) |
| chrome-148 | No account logged in on the host: "No Claude account on gpu-box" and its mark | gpu-box's space, a `claude_logins` message with its one login logged out sent | [dark](inventory/chrome/statusbar-remote-no-account-dark.webp) · [light](inventory/chrome/statusbar-remote-no-account-light.webp) |

### The status bar: other items and the connection

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-149 | A plugin's status item ("2 up") after the version | `/?views=on` | [dark](inventory/chrome/statusbar-plugin-item-dark.webp) · [light](inventory/chrome/statusbar-plugin-item-light.webp) |
| chrome-150 | The plugin's item under the pointer | hover it | [dark](inventory/chrome/statusbar-plugin-item-hover-dark.webp) · [light](inventory/chrome/statusbar-plugin-item-hover-light.webp) |
| chrome-151 | The service's folder warning: "Old folders in use" | `/`, a `welcome` with a `warning` sent | [dark](inventory/chrome/statusbar-folder-warning-dark.webp) · [light](inventory/chrome/statusbar-folder-warning-light.webp) |
| chrome-152 | Connected on a Mac: "This Mac connected" | `/`, a `welcome` with no distribution sent | [dark](inventory/chrome/statusbar-connected-mac-dark.webp) · [light](inventory/chrome/statusbar-connected-mac-light.webp) |
| chrome-153 | Connecting, before the service's welcome | `/`, store patch `connection: { status: "connecting" }` | [dark](inventory/chrome/statusbar-connecting-dark.webp) · [light](inventory/chrome/statusbar-connecting-light.webp) |

### The connection block

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-154 | "This Mac disconnected" (the status bar) | `/?mock=disconnected` | [dark](inventory/chrome/statusbar-disconnected-dark.webp) · [light](inventory/chrome/statusbar-disconnected-light.webp) |
| chrome-155 | The block: "Lost the connection…", the reason, Reconnect | same | [dark](inventory/chrome/connection-block-disconnected-dark.webp) · [light](inventory/chrome/connection-block-disconnected-light.webp) |
| chrome-156 | "This Mac version mismatch" (the status bar) | `/?mock=mismatch` | [dark](inventory/chrome/statusbar-mismatch-dark.webp) · [light](inventory/chrome/statusbar-mismatch-light.webp) |
| chrome-157 | The block: the two versions, the command to stop the old service | same | [dark](inventory/chrome/connection-block-mismatch-dark.webp) · [light](inventory/chrome/connection-block-mismatch-light.webp) |

### Off a Mac (`chrome-linux.inv.ts`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| chrome-158 | The window with Hive's own window buttons and no room for traffic lights | `/?mock=update`, Linux user agent | [dark](inventory/chrome/linux-window-dark.webp) · [light](inventory/chrome/linux-window-light.webp) |
| chrome-159 | The title bar: update, bell, Minimize, Maximize, Close | same | [dark](inventory/chrome/linux-titlebar-dark.webp) · [light](inventory/chrome/linux-titlebar-light.webp) |
| chrome-160 | The status bar: "WSL: Ubuntu connected" | same | [dark](inventory/chrome/linux-statusbar-dark.webp) · [light](inventory/chrome/linux-statusbar-light.webp) |
| chrome-161 | Minimize under the pointer | hover it | [dark](inventory/chrome/linux-window-minimize-hover-dark.webp) · [light](inventory/chrome/linux-window-minimize-hover-light.webp) |
| chrome-162 | Maximize under the pointer | hover it | [dark](inventory/chrome/linux-window-maximize-hover-dark.webp) · [light](inventory/chrome/linux-window-maximize-hover-light.webp) |
| chrome-163 | Close under the pointer: red | hover it | [dark](inventory/chrome/linux-window-close-hover-dark.webp) · [light](inventory/chrome/linux-window-close-hover-light.webp) |
| chrome-164 | Keyboard focus ring on Close | Shift, then focus it | [dark](inventory/chrome/linux-window-close-focus-dark.webp) · [light](inventory/chrome/linux-window-close-focus-light.webp) |
| chrome-165 | The smallest window off a Mac (800 × 500) | viewport 800 × 500 | [dark](inventory/chrome/linux-window-smallest-dark.webp) · [light](inventory/chrome/linux-window-smallest-light.webp) |
| chrome-166 | The first run on Windows with WSL: "Where should Hive run?" over the window | `/?mock=choose` | [dark](inventory/chrome/linux-window-choose-dark.webp) · [light](inventory/chrome/linux-window-choose-light.webp) |
| chrome-167 | The choice itself: Windows or WSL | same | [dark](inventory/chrome/connection-block-choose-dark.webp) · [light](inventory/chrome/connection-block-choose-light.webp) |
| chrome-168 | The status bar before any welcome: "WSL connecting" | same | [dark](inventory/chrome/linux-statusbar-before-welcome-dark.webp) · [light](inventory/chrome/linux-statusbar-before-welcome-light.webp) |
| chrome-169 | "Windows" under the pointer | hover it | [dark](inventory/chrome/connection-block-choose-hover-dark.webp) · [light](inventory/chrome/connection-block-choose-hover-light.webp) |
| chrome-170 | The service on Windows itself: "Windows connected" | click "Windows" | [dark](inventory/chrome/linux-statusbar-windows-dark.webp) · [light](inventory/chrome/linux-statusbar-windows-light.webp) |
| chrome-171 | The version mismatch block off a Mac | `/?mock=mismatch`, Linux user agent | [dark](inventory/chrome/linux-connection-block-mismatch-dark.webp) · [light](inventory/chrome/linux-connection-block-mismatch-light.webp) |
| chrome-172 | "WSL version mismatch" (the status bar) | same | [dark](inventory/chrome/linux-statusbar-mismatch-dark.webp) · [light](inventory/chrome/linux-statusbar-mismatch-light.webp) |

### Not reachable on the mock

Reached only by a message sent as the service sends it (`onMessage` of `/src/connect.ts`), an item put in the inbox (`addToInbox`) or a value put in the store (`/src/store.ts`), as each row above says; the rest is drawn outside the WebView or never produced by the mock:

- The macOS menu bar icon and its menu (17.22): the UI sends the states, pending agents and usage, and the app side draws the icon, tints it and builds the menu natively (`src/tray.ts:65`, `src-tauri/src/tray.rs:196`, `src-tauri/src/tray.rs:277`, its tooltip `src-tauri/src/tray.rs:296`).
- The native app menu (Hive, Edit, View, Window, Help) and its shortcuts (`src-tauri/src/menu.rs:232`).
- The traffic lights: macOS draws them over the bar; the pictures show only the room kept for them (`src/shell/TitleBar.tsx:50`). Real full screen comes from Tauri (`watchFullscreen`, `src/window.ts:132`); `titlebar-fullscreen` sets the bar's attribute by hand.
- The Dock badge and bounce (`src/window.ts:76`, `src/window.ts:84`, `src/dock.ts:34`).
- System notifications (`transport.showNotification`, `src/notify.ts:162`, `src/notify.ts:289`): only their inbox items are pictured.
- The update button of an app run from a translocated folder: the mock never sends `translocated`, and only its native tooltip changes (`src/shell/TitleBar.tsx:131`).
- The hosts item and popover while this Mac's own service is down or mismatched ("This Mac disconnected" with hosts added): no mock mode has remote hosts and a local failure at once (`src/shell/Hosts.tsx:108`, `src/shell/Hosts.tsx:207`).
- A link in the `removed` state: shown only for the instant before the host leaves the list (`src/shell/Hosts.tsx:63`, `src/transport/mockHosts.ts:263`).
- A remote space whose host has several Claude accounts (its account named even when logged out): the mock's hosts have one login (`src/shell/StatusBar.tsx:52`).

Not pictured at all:

- Tooltips: all native `title`s (a worktree's path, each health mark's sentence, a subagent's worktree, an agent's cwd and account, the presence chips' place, the hosts item, the switcher's down hosts, the account mark's), drawn by the WebView outside the page. The usage ring's tooltip is the app's own and is pictured.
- The title bar's double click (`src/shell/TitleBar.tsx:98`) and its drag region: behaviour with no look.
- A collapsed group or review rolling up its agents' state (`src/shell/Sidebar.tsx:212`): only collapsed projects and worktrees are pictured.
- Settings → Hosts and the New space host picker (`src/shell/Hosts.tsx:333`, `src/shell/Hosts.tsx:445`) are the `settings` and `dialogs` areas'.

### Looks generic (for 33.2)

- The project tree (`src/shell/Sidebar.tsx`): chevron, outline folder and branch icons, text rows, a flat grey fill for the selection: the file explorer of any IDE. Pictures `sidebar-default`, `tree-worktree-selected`.
- The health marks (`Health`, `src/shell/Sidebar.tsx:278`): grey arrows and numbers, green/red line counts, "merged" as grey text: an IDE's git status. Picture `tree-badges`.
- Pull request and run badges (`PullBadge`, `RunBadge`): a coloured `#12` and a ✓ / × / ● glyph. Picture `tree-badges`.
- The agent state icons (`StateIcon`, `src/shell/icons.tsx`): stock 16 px line icons tinted per state; agent rows are two text lines. Picture `tree-states`.
- The space switcher (`src/shell/SpaceSwitcher.tsx`): the app's select (borderless trigger with a chevron, a floating list with a tick and grey section headings, two actions under a rule). Picture `switcher-spaces`.
- The hosts popover (`HostsPopover`, `src/shell/Hosts.tsx:167`): a card listing dot, name, grey state, a text button. Picture `hosts-popover-3`.
- The connection item (`src/shell/StatusBar.tsx:180`): a 6 px green / amber / red dot and two words, the stock status bar indicator. Picture `statusbar-default`.
- The usage ring and its tooltip: a thin progress ring and a dark tooltip card. Picture `statusbar-usage-tip`.
- The bell with an orange count bubble (`src/styles.css:514`) and its inbox, the stock context menu. Pictures `titlebar-bell-pending`, `inbox-items`.
- The title bar (`src/shell/TitleBar.tsx:66`): a small logo and "Hive" on an empty bar. Picture `titlebar-default`.
- Presence chips (`src/shell/Presence.tsx:23`): coloured circles with initials, as in any shared editor. Picture `titlebar-presence-many`.
- The window buttons off a Mac (`src/shell/TitleBar.tsx:105`): Windows' minimize / maximize / close with a red close on hover. Picture `linux-window-close-hover`.
- The sidebar header's "+ Project" ghost button and refresh icon. Picture `sidebar-header`.
- The host-down note (`HostDown`, `src/shell/Hosts.tsx:406`): plain grey text and a text button, nothing to say it is a warning. Picture `sidebar-host-down`.

### Seen while capturing (for the area's pass)

- Worktree names lose to their badges: `.health` and the badges are `flex: none` (`src/styles.css:2203`), so only the name shrinks. At the default 264 px `fix-login` reads "fi…" (`window-default`); collapsed with its state icon added, its name is gone entirely (`tree-states-worktrees-collapsed`); at 200 px several names vanish, badges spill past the edge ("−9310", "ctx 1", the run × clipped) and the sidebar gets a horizontal scrollbar (`tree-badges-narrow`, `tree-states-narrow`, `window-sidebar-narrowest`). An agent's label badge is cut at the right edge too (`tree-agent-selected`).
- Hovering a worktree row inserts its "+" (`display: none` → `flex`, `src/styles.css:2810`): the name is cut shorter and the badges shift left under the pointer ("feat-check…" → "feat-c…"). Pictures `tree-worktree-hover`, `tree-new-chat-hover` against `tree-worktree-selected`.
- Shared terminal rows ("Terminal 101") start flush at the sidebar's left edge instead of under their worktree, have no icon, and their opener badge touches the right edge: `.tree-row` has no padding of its own, only worktrees and agents set one (`src/styles.css:2117`, `src/styles.css:2507`). Pictures `tree-shared-terminals`, `tree-agent-presence`, `window-guest-viewer`.
- The selection fill is close to the hover fill and has no accent: in `tree-agent-selected` it is hard to tell which agent row is the selected one (`src/styles.css:2128`).
- State labels are coloured for waiting for permission, plan approval, your answer and error, but "waiting for you" stays grey although its icon is orange. Pictures `tree-states`, `tree-states-more`.
- Every ended background command is struck through, the successful "done" one too, so a finished command reads like a cancelled one (`src/styles.css:2323`). Picture `tree-background-ended`.
- The bell's count bubble (15 px, at 1 px from the top and right of a 16 px glyph) covers most of the bell (`src/styles.css:514`). Pictures `titlebar-bell-mention`, `titlebar-bell-pending`, `window-states`.
- The empty inbox's "No notifications" is a disabled menu item, barely readable (`src/shell/TitleBar.tsx:333`). Picture `inbox-empty`.
- The inbox's fixed width cuts the text that matters ("alice mentioned you in RE…", "Command finished in fix-login after 1m 3…") while the meta column keeps its room. Pictures `inbox-mention`, `inbox-items`.
- "Alert me for every shared agent" when off shows nothing where the tick goes, so it reads as a plain item, not a choice (`src/shell/TitleBar.tsx:340`). Pictures `inbox-mention` against `inbox-alert-every-on`.
- A reconnecting host's dot is red on the status bar's item ("1 host down") and amber in the popover's row for the same link (`src/shell/Hosts.tsx:116` against `src/shell/Hosts.tsx:277`). Pictures `statusbar-hosts-down`, `hosts-popover-down`.
- The filter field grows about 8 px taller once it has text (its clear button), so the list under it jumps (`src/shell/SearchField.tsx:33`, `src/styles.css:4237`). Pictures `switcher-50-hosts` against `switcher-50-hosts-no-match`, `hosts-popover-50` against `hosts-popover-50-no-match`.
- With many hosts, "This Mac" has no caret, so its dot sits left of every other host's dot (`src/shell/SpaceSwitcher.tsx:302`). Picture `switcher-50-hosts`.
- A host with no spaces says its state twice: the header's "installing Hive (x86_64)" / "connecting", then a hint line with the same words (`src/shell/SpaceSwitcher.tsx:256`). Picture `switcher-long-host`.
- The switcher shows a "This Mac" heading even with one host and one space. Picture `switcher-one-space`.
- After a space is picked with the pointer, the trigger keeps a focus ring (the list gives the focus back, `src/shell/SpaceSwitcher.tsx:168`). Pictures `window-remote-space`, `window-guest-viewer`.
- The host-down note is cut ("Reconnecting to gpu-box…" at 264 px), says the same as the overlay in the terminals, and the Files panel next to it is not dimmed. Picture `window-host-down`.
- Disconnected, the switcher is gone (no current space, `src/shell/SpaceSwitcher.tsx:243`), so Refresh and "+ Project" float right of an empty gap, and the tree says "No projects" rather than that there is no service. Picture `window-disconnected`.
- The never-logged-in mark sits beside the empty usage ring: two small dim circles side by side, the mark greyed (disabled) until a worktree is selected. Picture `statusbar-account-not-logged-in`.
- "1 host down" and "Old folders in use" in the warning colour are weak on One Light's grey bar; so is the disabled "Restarting…". Pictures `statusbar-hosts-down` (light), `statusbar-folder-warning` (light), `titlebar-update-restarting` (light).
- The tree's error for a project that failed breaks inside words ("broke / n") and runs four red lines. Picture `tree-long-names-narrow`.
- The sidebar's empty state is a bare grey "No projects" while the centre has a full empty state with a button. Picture `window-empty`.
- At the smallest window (640 × 500) the terminals' area has no width at all: the sidebar and the Files panel take the whole window; off a Mac at 800 px it is about 150 px. Pictures `window-smallest`, `window-smallest-guest`, `linux-window-smallest`.
- The connection block's titles say "the hive service" in lower case. Pictures `connection-block-disconnected`, `connection-block-mismatch`.
- On the mock the service names a WSL distribution, so the Mac layout's status bar says "WSL: Ubuntu" where the Mac app says "This Mac". Picture `window-default` against `statusbar-connected-mac`.
- Pictures that do not show their state: `sidebar-resize-hover` and `sidebar-resize-focus` show no line at the sidebar's edge (the 2 px line at 0.7 opacity, `src/styles.css:4772`, is too faint at that clip or not drawn); `tree-agent-drop-after` shows no drop line (it falls on the clip's bottom edge, padding 0; `tree-agent-drop-before` shows its line); `linux-window-smallest` still carries Close's focus ring from the step before.

## Tabs, terminals and splits (33.4)

`src/shell/TerminalArea.tsx` (the tab bar, the tabs' and the terminal's menus, the empty states, the panes), `src/terminals.ts` (what xterm.js draws and the bars inside a pane), `src/tabs.ts`, `src/shell/TerminalSearch.tsx`, `src/shell/resize.tsx` (the split's divider), `src/shell/LayoutSlot.tsx` (the order of the bar's items; nothing of its own to see) and, at the edges, `src/shell/Presence.tsx` and `src/shell/Hosts.tsx` (`HostOverlay`). Pictures: `e2e/inventory/terminals.inv.ts`.

### The empty area

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| terminals-1 | No project: the empty state ("No project open", Add project with its key, the example path); the tab bar's "+" is off | `/?mock=empty` | [dark](inventory/terminals/empty-no-project-dark.webp) · [light](inventory/terminals/empty-no-project-light.webp) |
| terminals-2 | The empty state's primary button with the keyboard's focus | `/?mock=empty`, the button focused | [dark](inventory/terminals/empty-no-project-focus-dark.webp) · [light](inventory/terminals/empty-no-project-focus-light.webp) |
| terminals-3 | Projects but nothing selected: an empty bar, "+" disabled, a blank body (no text at all) | `/` | [dark](inventory/terminals/empty-no-selection-dark.webp) · [light](inventory/terminals/empty-no-selection-light.webp) |
| terminals-4 | A worktree without terminals: "No terminal in fix-login" and New terminal, centred | `/`, fix-login selected | [dark](inventory/terminals/empty-no-terminal-dark.webp) · [light](inventory/terminals/empty-no-terminal-light.webp) |
| terminals-5 | The same for a Viewer of a teammate's Hive: no button, no "+" | `/?mock=guest`, space "Default · alice@gpu-box", redesign selected | [dark](inventory/terminals/empty-no-terminal-viewer-dark.webp) · [light](inventory/terminals/empty-no-terminal-viewer-light.webp) |

### The tab bar

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| terminals-6 | "+" disabled (nothing selected) | `/` | [dark](inventory/terminals/tabbar-plus-disabled-dark.webp) · [light](inventory/terminals/tabbar-plus-disabled-light.webp) |
| terminals-7 | "+" under the pointer | `/`, fix-login selected, pointer on "+" | [dark](inventory/terminals/tabbar-plus-hover-dark.webp) · [light](inventory/terminals/tabbar-plus-hover-light.webp) |
| terminals-8 | "+" with the keyboard's focus | the same, "+" focused | [dark](inventory/terminals/tabbar-plus-focus-dark.webp) · [light](inventory/terminals/tabbar-plus-focus-light.webp) |
| terminals-9 | The "+" menu (Terminal, New file…), opened with ↓: its first item focused | "+" focused, ArrowDown | [dark](inventory/terminals/tabbar-new-tab-menu-dark.webp) · [light](inventory/terminals/tabbar-new-tab-menu-light.webp) |
| terminals-10 | The "+" menu with an item under the pointer | the same, pointer on New file… | [dark](inventory/terminals/tabbar-new-tab-menu-hover-dark.webp) · [light](inventory/terminals/tabbar-new-tab-menu-hover-light.webp) |
| terminals-11 | One terminal tab, active (its × always shows) | fix-login selected, a terminal from "+" → Terminal | [dark](inventory/terminals/tabbar-one-terminal-dark.webp) · [light](inventory/terminals/tabbar-one-terminal-light.webp) |
| terminals-12 | Two tabs: inactive and active | a second terminal | [dark](inventory/terminals/tabbar-active-inactive-dark.webp) · [light](inventory/terminals/tabbar-active-inactive-light.webp) |
| terminals-13 | An inactive tab under the pointer: its hover and its × | pointer on the first tab's label | [dark](inventory/terminals/tabbar-tab-hover-dark.webp) · [light](inventory/terminals/tabbar-tab-hover-light.webp) |
| terminals-14 | A tab's × under the pointer | pointer on the first tab's × | [dark](inventory/terminals/tabbar-close-hover-dark.webp) · [light](inventory/terminals/tabbar-close-hover-light.webp) |
| terminals-15 | A tab's label with the keyboard's focus | the first tab's label focused | [dark](inventory/terminals/tabbar-tab-focus-dark.webp) · [light](inventory/terminals/tabbar-tab-focus-light.webp) |
| terminals-16 | A tab's × with the keyboard's focus | the first tab's × focused | [dark](inventory/terminals/tabbar-close-focus-dark.webp) · [light](inventory/terminals/tabbar-close-focus-light.webp) |
| terminals-17 | An agent's state on its tab, every state: waiting for permission, plan approval, your answer, error, waiting for you, working, running subagents, idle, ended, and a "waiting for you" already seen (muted) | ten terminals in a 2400 px window; `agent_detected` + `agent_state` dispatched into the store for each (as `e2e/pane-outline.e2e.ts`) | [dark](inventory/terminals/tabbar-agent-states-dark.webp) · [light](inventory/terminals/tabbar-agent-states-light.webp) |
| terminals-18 | A chat's tab: the state icon and the session's title in the sans face, a short one and one cut at 220 px; a plain terminal beside them | `claude`, then `title <name>` typed in two terminals | [dark](inventory/terminals/tabbar-chat-titles-dark.webp) · [light](inventory/terminals/tabbar-chat-titles-light.webp) |
| terminals-19 | A `hive badge` label, a program's progress (normal 40 %, error 70 %, paused 55 %, indeterminate) and "exited" | six terminals in a 1900 px window: `hive badge deploy`, `progress <state> <n>`, `exit` | [dark](inventory/terminals/tabbar-badges-dark.webp) · [light](inventory/terminals/tabbar-badges-light.webp) |
| terminals-20 | More tabs than fit (12), scrolled to the start: the last one is cut, no scrollbar, no fade | twelve terminals, `scrollLeft = 0` | [dark](inventory/terminals/tabbar-many-start-dark.webp) · [light](inventory/terminals/tabbar-many-start-light.webp) |
| terminals-21 | The same scrolled to the end: "+" after the last tab | `scrollLeft = scrollWidth` | [dark](inventory/terminals/tabbar-many-end-dark.webp) · [light](inventory/terminals/tabbar-many-end-light.webp) |
| terminals-22 | File tabs beside a terminal's: two kept, and a preview (its name in italics), active | `setOpenFile` / `keepFile` on the selected worktree's files (as `e2e/split.e2e.ts`); the preview without `keepFile` | [dark](inventory/terminals/tabbar-file-tabs-dark.webp) · [light](inventory/terminals/tabbar-file-tabs-light.webp) |
| terminals-23 | A file tab with unsaved edits: a dot in the ×'s place | text typed in README.md | [dark](inventory/terminals/tabbar-file-dirty-dark.webp) · [light](inventory/terminals/tabbar-file-dirty-light.webp) |
| terminals-24 | The dot under the pointer: the × again | pointer on the dot | [dark](inventory/terminals/tabbar-file-dirty-hover-dark.webp) · [light](inventory/terminals/tabbar-file-dirty-hover-light.webp) |
| terminals-25 | The unsaved file's tab while another tab is active: the dot shows without a hover | the terminal's tab clicked | [dark](inventory/terminals/tabbar-file-dirty-inactive-dark.webp) · [light](inventory/terminals/tabbar-file-dirty-inactive-light.webp) |
| terminals-26 | Pinned tabs (a terminal, a file): a pin in the ×'s place | the tab menu's "Pin tab" on two tabs | [dark](inventory/terminals/tabbar-pinned-dark.webp) · [light](inventory/terminals/tabbar-pinned-light.webp) |
| terminals-27 | A pinned file with unsaved edits: the dot in the pin's place | text typed in the pinned README.md | [dark](inventory/terminals/tabbar-pinned-dirty-dark.webp) · [light](inventory/terminals/tabbar-pinned-dirty-light.webp) |
| terminals-28 | The pin (or its dot) under the pointer: nothing changes, it does nothing | pointer on the pin | [dark](inventory/terminals/tabbar-pinned-hover-dark.webp) · [light](inventory/terminals/tabbar-pinned-hover-light.webp) |
| terminals-29 | Split pairs in the bar: a hidden pair (on `--hover`), the pair shown with its right tab focused, a tab alone | five terminals; ⇧⌘D on the first and the third | [dark](inventory/terminals/tabbar-pairs-dark.webp) · [light](inventory/terminals/tabbar-pairs-light.webp) |
| terminals-30 | The pair shown with its left tab focused | the third tab clicked | [dark](inventory/terminals/tabbar-pairs-left-focused-dark.webp) · [light](inventory/terminals/tabbar-pairs-left-focused-light.webp) |
| terminals-31 | Both pairs hidden, the tab alone active | the fifth tab clicked | [dark](inventory/terminals/tabbar-pairs-hidden-dark.webp) · [light](inventory/terminals/tabbar-pairs-hidden-light.webp) |
| terminals-32 | A hidden pair's tab under the pointer | pointer on the first tab | [dark](inventory/terminals/tabbar-pairs-hover-dark.webp) · [light](inventory/terminals/tabbar-pairs-hover-light.webp) |
| terminals-33 | A pair of two files in the bar | see "Splits": the terminal replaced by package.json | [dark](inventory/terminals/tabbar-pair-files-dark.webp) · [light](inventory/terminals/tabbar-pair-files-light.webp) |
| terminals-34 | A tab being dragged (dimmed) and the accent line where it lands, between two tabs | the terminal's tab dragged over package.json's left half (mouse down, moves) | [dark](inventory/terminals/tabbar-drag-before-dark.webp) · [light](inventory/terminals/tabbar-drag-before-light.webp) |
| terminals-35 | The same at the bar's start | dragged on over README.md's left half | [dark](inventory/terminals/tabbar-drag-first-dark.webp) · [light](inventory/terminals/tabbar-drag-first-light.webp) |
| terminals-36 | A plugin's tab view in the bar (its icon, its label), active | `/?views=on`, palette "Docker: Show logs" | [dark](inventory/terminals/tabbar-plugin-tab-dark.webp) · [light](inventory/terminals/tabbar-plugin-tab-light.webp) |
| terminals-37 | The plugin's tab view itself, in the terminals' place | the same | [dark](inventory/terminals/plugin-tab-pane-dark.webp) · [light](inventory/terminals/plugin-tab-pane-light.webp) |
| terminals-38 | A teammate's chip on the tab they have open (a file's preview tab; a Viewer's bar has no "+") | `/?mock=guest`, alice's space, her chip clicked in the title bar (follow) | [dark](inventory/terminals/tabbar-presence-dark.webp) · [light](inventory/terminals/tabbar-presence-light.webp) |
| terminals-39 | A watched terminal's tab: "Alice is typing" | `/?mock=shared`, the sidebar's "Terminal N alice" | [dark](inventory/terminals/tabbar-driving-dark.webp) · [light](inventory/terminals/tabbar-driving-light.webp) |

### Tab and terminal menus

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| terminals-40 | A terminal tab's menu: Split right, Pin tab, Close terminal | right click on the tab | [dark](inventory/terminals/menu-tab-terminal-dark.webp) · [light](inventory/terminals/menu-tab-terminal-light.webp) |
| terminals-41 | The same with an item under the pointer | pointer on Close terminal | [dark](inventory/terminals/menu-tab-terminal-hover-dark.webp) · [light](inventory/terminals/menu-tab-terminal-hover-light.webp) |
| terminals-42 | A paired tab's menu: Unsplit, Replace with ▸, Swap sides, Pin tab, Close terminal | right click on a tab of a pair | [dark](inventory/terminals/menu-tab-paired-dark.webp) · [light](inventory/terminals/menu-tab-paired-light.webp) |
| terminals-43 | "Replace with" open: the worktree's other tabs, same names told apart by "(tab N)" | the item clicked | [dark](inventory/terminals/menu-tab-replace-with-dark.webp) · [light](inventory/terminals/menu-tab-replace-with-light.webp) |
| terminals-44 | A paired tab's menu with no other tab in the worktree: "Replace with" off | one terminal, ⇧⌘D, right click on its tab | [dark](inventory/terminals/menu-tab-replace-disabled-dark.webp) · [light](inventory/terminals/menu-tab-replace-disabled-light.webp) |
| terminals-45 | A pinned tab's menu: Unpin tab, and Close off with "Unpin to close" | right click on a pinned tab | [dark](inventory/terminals/menu-tab-pinned-dark.webp) · [light](inventory/terminals/menu-tab-pinned-light.webp) |
| terminals-46 | The menu's first line "Claude account: Default", with more than one account in use | a second account and a space on it set in the store (`useHive.setState`): the mock's spaces all use the default account | [dark](inventory/terminals/menu-tab-account-note-dark.webp) · [light](inventory/terminals/menu-tab-account-note-light.webp) |
| terminals-47 | A file tab's menu: Split right, Pin tab, Close file | right click on a file's tab | [dark](inventory/terminals/menu-file-tab-dark.webp) · [light](inventory/terminals/menu-file-tab-light.webp) |
| terminals-48 | The terminal's own menu with nothing selected: Copy off, Paste (focused), Clear, Split right, each with its key | right click in the pane | [dark](inventory/terminals/menu-terminal-dark.webp) · [light](inventory/terminals/menu-terminal-light.webp) |
| terminals-49 | The same with a selection, in a pair: Copy on, Unsplit, Replace with (off: no other tab), Swap sides | ⇧⌘D, `term.select(…)`, right click | [dark](inventory/terminals/menu-terminal-selection-pair-dark.webp) · [light](inventory/terminals/menu-terminal-selection-pair-light.webp) |
| terminals-50 | The terminal's menu with "Replace with" open, beside a file: a terminal and a file to pick | a terminal beside README.md, right click in the terminal, the item clicked | [dark](inventory/terminals/menu-terminal-replace-with-dark.webp) · [light](inventory/terminals/menu-terminal-replace-with-light.webp) |
| terminals-51 | ⌘W on a pinned tab: the toast "fix-login is pinned. Unpin it to close it." | ⌘W with the pinned tab active (the toast's fade is taken away for the picture: see the notes) | [dark](inventory/terminals/toast-pinned-close-dark.webp) · [light](inventory/terminals/toast-pinned-close-light.webp) |

### Terminals

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| terminals-52 | The whole window with a terminal: a prompt, a command and its output | fix-login selected, a terminal from "+" → Terminal, `echo one` | [dark](inventory/terminals/terminal-window-dark.webp) · [light](inventory/terminals/terminal-window-light.webp) |
| terminals-53 | Shell marks: each prompt's bar, green after a command that ended well, red after one that failed | `echo one`, `false`, `true` (the mock's shell marks its prompts with OSC 133) | [dark](inventory/terminals/terminal-shell-marks-dark.webp) · [light](inventory/terminals/terminal-shell-marks-light.webp) |
| terminals-54 | The theme's 16 ANSI colours as text and as backgrounds, bold / dim / italic / underline / inverse / strikethrough, ligatures, Nerd Font symbols, box drawing, wide characters | SGR samples written with `terminal(1).write` | [dark](inventory/terminals/terminal-ansi-colours-dark.webp) · [light](inventory/terminals/terminal-ansi-colours-light.webp) |
| terminals-55 | A link a program printed (OSC 8): a dashed underline | an OSC 8 hyperlink written with `terminal(1).write` | [dark](inventory/terminals/terminal-link-dark.webp) · [light](inventory/terminals/terminal-link-light.webp) |
| terminals-56 | The link under the pointer | pointer on it | [dark](inventory/terminals/terminal-link-hover-dark.webp) · [light](inventory/terminals/terminal-link-hover-light.webp) |
| terminals-57 | Claude Code's interface: a diff, the spinner line, the to-do list, the prompt box | the mock's recording (`?mock=load` replays it) written up to its frame 100 | [dark](inventory/terminals/terminal-claude-code-dark.webp) · [light](inventory/terminals/terminal-claude-code-light.webp) |
| terminals-58 | The recording's last frame: an edit's diff, added and removed lines | the rest of the recording written | [dark](inventory/terminals/terminal-claude-code-diff-dark.webp) · [light](inventory/terminals/terminal-claude-code-diff-light.webp) |
| terminals-59 | A selection over three lines, the terminal focused | `term.select(10, 1, 150)` | [dark](inventory/terminals/terminal-selection-dark.webp) · [light](inventory/terminals/terminal-selection-light.webp) |
| terminals-60 | The same with the focus on a tab: the selection keeps its colour, the cursor is hollow | the tab's label focused | [dark](inventory/terminals/terminal-selection-unfocused-dark.webp) · [light](inventory/terminals/terminal-selection-unfocused-light.webp) |
| terminals-61 | The cursor: a block (the default), focused | `echo cursor` typed, not run | [dark](inventory/terminals/terminal-cursor-block-dark.webp) · [light](inventory/terminals/terminal-cursor-block-light.webp) |
| terminals-62 | The cursor without the focus: an outline | the tab's label focused | [dark](inventory/terminals/terminal-cursor-unfocused-dark.webp) · [light](inventory/terminals/terminal-cursor-unfocused-light.webp) |
| terminals-63 | The cursor as a bar (Settings → Terminal → Cursor) | `saveSettings` with `terminal.cursor_style = "bar"` | [dark](inventory/terminals/terminal-cursor-bar-dark.webp) · [light](inventory/terminals/terminal-cursor-bar-light.webp) |
| terminals-64 | The cursor as an underline | `cursor_style = "underline"` | [dark](inventory/terminals/terminal-cursor-underline-dark.webp) · [light](inventory/terminals/terminal-cursor-underline-light.webp) |
| terminals-65 | Scrollback (300 lines), the pointer elsewhere: no scrollbar | 300 lines written, the pane told the pointer left | [dark](inventory/terminals/terminal-scrollback-dark.webp) · [light](inventory/terminals/terminal-scrollback-light.webp) |
| terminals-66 | The pointer over the pane: xterm's scrollbar, at the bottom | pointer in the pane | [dark](inventory/terminals/terminal-scrollbar-dark.webp) · [light](inventory/terminals/terminal-scrollbar-light.webp) |
| terminals-67 | Scrolled up 120 lines | `term.scrollLines(-120)` | [dark](inventory/terminals/terminal-scrollbar-middle-dark.webp) · [light](inventory/terminals/terminal-scrollbar-middle-light.webp) |
| terminals-68 | The pointer over the scrollbar's thumb | pointer on the thumb | [dark](inventory/terminals/terminal-scrollbar-hover-dark.webp) · [light](inventory/terminals/terminal-scrollbar-hover-light.webp) |
| terminals-69 | The terminal's font at the settings' size (13 px) | `echo …` in a small window | [dark](inventory/terminals/terminal-font-default-dark.webp) · [light](inventory/terminals/terminal-font-default-light.webp) |
| terminals-70 | ⌘= four times: 17 px | `zoomTerminals(1)` × 4 (what ⌘= calls) | [dark](inventory/terminals/terminal-font-bigger-dark.webp) · [light](inventory/terminals/terminal-font-bigger-light.webp) |
| terminals-71 | ⌘- down to 10 px | `zoomTerminals(-1)` × 7 | [dark](inventory/terminals/terminal-font-smaller-dark.webp) · [light](inventory/terminals/terminal-font-smaller-light.webp) |
| terminals-72 | An exited terminal: its buffer stays, "exited" on its tab | `exit` typed | [dark](inventory/terminals/terminal-exited-dark.webp) · [light](inventory/terminals/terminal-exited-light.webp) |

### The terminal's search bar

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| terminals-73 | The bar just opened: an empty field with the focus, next / previous off | ⌘F in a terminal with 40 lines of output | [dark](inventory/terminals/search-empty-dark.webp) · [light](inventory/terminals/search-empty-light.webp) |
| terminals-74 | Matches tinted, the current (newest) one outlined, "11 of 11" | "line 3" typed | [dark](inventory/terminals/search-matches-dark.webp) · [light](inventory/terminals/search-matches-light.webp) |
| terminals-75 | Enter: the older match, "10 of 11" | Enter | [dark](inventory/terminals/search-matches-older-dark.webp) · [light](inventory/terminals/search-matches-older-light.webp) |
| terminals-76 | A button of the bar under the pointer | pointer on "Next match" | [dark](inventory/terminals/search-button-hover-dark.webp) · [light](inventory/terminals/search-button-hover-light.webp) |
| terminals-77 | A button of the bar with the keyboard's focus | "Previous match" focused | [dark](inventory/terminals/search-button-focus-dark.webp) · [light](inventory/terminals/search-button-focus-light.webp) |
| terminals-78 | "Match case" on (pressed) | the Aa button clicked | [dark](inventory/terminals/search-match-case-dark.webp) · [light](inventory/terminals/search-match-case-light.webp) |
| terminals-79 | "No results" | "LINE 3" with Match case on | [dark](inventory/terminals/search-no-results-dark.webp) · [light](inventory/terminals/search-no-results-light.webp) |
| terminals-80 | Past the count's limit: "1000+ matches" (the bar grows wider) | 1100 lines, "row" typed | [dark](inventory/terminals/search-limit-dark.webp) · [light](inventory/terminals/search-limit-light.webp) |
| terminals-81 | The bar in a split: at the top right of the pane it searches | ⇧⌘D, the left pane clicked, ⌘F, "row 109" | [dark](inventory/terminals/search-in-split-dark.webp) · [light](inventory/terminals/search-in-split-light.webp) |

### Shared and remote terminals

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| terminals-82 | A teammate's terminal watched read-only: at its driver's size, scaled to the pane, "120×40 · Alice" in the corner | `/?mock=shared`, the sidebar's "Terminal N alice" | [dark](inventory/terminals/shared-watched-dark.webp) · [light](inventory/terminals/shared-watched-light.webp) |
| terminals-83 | A key pressed in it: "Alice is driving · Ask to drive" | a key typed in the pane | [dark](inventory/terminals/shared-drive-note-dark.webp) · [light](inventory/terminals/shared-drive-note-light.webp) |
| terminals-84 | The note's action with the keyboard's focus | "Ask to drive" focused | [dark](inventory/terminals/shared-drive-note-focus-dark.webp) · [light](inventory/terminals/shared-drive-note-focus-light.webp) |
| terminals-85 | Handed over: "You are driving · Give back", and under it "Bob asks to drive · Hand over · Ignore" | "Ask to drive" clicked (the mock hands it over, then Bob asks) | [dark](inventory/terminals/shared-driving-asked-dark.webp) · [light](inventory/terminals/shared-driving-asked-light.webp) |
| terminals-86 | Handed to Bob: read-only again, "bob is typing" on the tab | "Hand over" clicked | [dark](inventory/terminals/shared-handed-over-dark.webp) · [light](inventory/terminals/shared-handed-over-light.webp) |
| terminals-87 | A terminal of one's own that a teammate drives: "bob is driving · Take back" (its screen at the driver's size, tiny with the mock's) | `transport.handOver(1, "bob", …)` called from the page: the mock's service asks to drive only a watched terminal | [dark](inventory/terminals/shared-own-driven-dark.webp) · [light](inventory/terminals/shared-own-driven-light.webp) |
| terminals-88 | A terminal on a remote host (it looks as a local one) | `/?mock=remote`, space "Default · gpu-box", a terminal | [dark](inventory/terminals/remote-terminal-dark.webp) · [light](inventory/terminals/remote-terminal-light.webp) |
| terminals-89 | Files of this Mac dropped on it: an error toast | `dropFiles(…)` called from the page as the app side's `files_dropped` does | [dark](inventory/terminals/toast-remote-drop-dark.webp) · [light](inventory/terminals/toast-remote-drop-light.webp) |
| terminals-90 | Its host down: the buffer dimmed under "Reconnecting to gpu-box…" | `drop-link` typed in it | [dark](inventory/terminals/remote-host-down-dark.webp) · [light](inventory/terminals/remote-host-down-light.webp) |

### Splits

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| terminals-91 | Two terminals side by side, the right one focused (a filled cursor, the active tab); the divider's line | fix-login selected, a terminal from "+" → Terminal, `echo left`, ⇧⌘D, `echo right` | [dark](inventory/terminals/split-terminals-dark.webp) · [light](inventory/terminals/split-terminals-light.webp) |
| terminals-92 | The left pane focused | a click in the left pane | [dark](inventory/terminals/split-terminals-left-focused-dark.webp) · [light](inventory/terminals/split-terminals-left-focused-light.webp) |
| terminals-93 | The whole window with a split | the same | [dark](inventory/terminals/split-window-dark.webp) · [light](inventory/terminals/split-window-light.webp) |
| terminals-94 | The divider under the pointer | pointer on it | [dark](inventory/terminals/split-divider-hover-dark.webp) · [light](inventory/terminals/split-divider-hover-light.webp) |
| terminals-95 | The divider with the keyboard's focus (the same look as the hover) | the separator focused | [dark](inventory/terminals/split-divider-focus-dark.webp) · [light](inventory/terminals/split-divider-focus-light.webp) |
| terminals-96 | The divider being dragged | mouse down on it, moved 140 px left | [dark](inventory/terminals/split-divider-dragging-dark.webp) · [light](inventory/terminals/split-divider-dragging-light.webp) |
| terminals-97 | A split at about a third / two thirds | the mouse released | [dark](inventory/terminals/split-resized-dark.webp) · [light](inventory/terminals/split-resized-light.webp) |
| terminals-98 | The pane whose agent needs you, outlined: waiting for permission (left), error (right) | `agent_state` dispatched into the store (as `e2e/pane-outline.e2e.ts`) | [dark](inventory/terminals/split-attention-dark.webp) · [light](inventory/terminals/split-attention-light.webp) |
| terminals-99 | The same for a plan to approve and a question: the permission's colour | the same | [dark](inventory/terminals/split-attention-plan-answer-dark.webp) · [light](inventory/terminals/split-attention-plan-answer-light.webp) |
| terminals-100 | A tab dragged over a terminal shown alone: its left half lit | README.md's tab dragged over the terminal's left side | [dark](inventory/terminals/split-drop-left-dark.webp) · [light](inventory/terminals/split-drop-left-light.webp) |
| terminals-101 | The right half lit | moved to the right side | [dark](inventory/terminals/split-drop-right-dark.webp) · [light](inventory/terminals/split-drop-right-light.webp) |
| terminals-102 | A terminal beside a file: the file's pane with its own header, the terminal focused | the tab dropped there | [dark](inventory/terminals/split-terminal-file-dark.webp) · [light](inventory/terminals/split-terminal-file-light.webp) |
| terminals-103 | The same with the file's pane focused | a click in the file | [dark](inventory/terminals/split-terminal-file-focused-dark.webp) · [light](inventory/terminals/split-terminal-file-focused-light.webp) |
| terminals-104 | Swapped: the file on the left | the tab menu's "Swap sides" | [dark](inventory/terminals/split-file-terminal-dark.webp) · [light](inventory/terminals/split-file-terminal-light.webp) |
| terminals-105 | Two files side by side | the terminal's menu → Replace with → package.json | [dark](inventory/terminals/split-two-files-dark.webp) · [light](inventory/terminals/split-two-files-light.webp) |

### Narrow windows

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| terminals-106 | Half a 13-inch screen (700 × 800): the terminals are 56 px wide between the sidebar and the side panel | four terminals, the window set to 700 × 800 | [dark](inventory/terminals/narrow-700-dark.webp) · [light](inventory/terminals/narrow-700-light.webp) |
| terminals-107 | The smallest macOS window (640 × 500): the sidebar (264) and the side panel (380) leave the terminals no width at all | the window set to 640 × 500 | [dark](inventory/terminals/narrow-640-dark.webp) · [light](inventory/terminals/narrow-640-light.webp) |
| terminals-108 | The same with the side panel's view closed: the terminals show, the tab bar scrolls | ⇧⌘B | [dark](inventory/terminals/narrow-640-panel-closed-dark.webp) · [light](inventory/terminals/narrow-640-panel-closed-light.webp) |
| terminals-109 | A split at that size | ⇧⌘D | [dark](inventory/terminals/narrow-640-split-dark.webp) · [light](inventory/terminals/narrow-640-split-light.webp) |

### Not reachable on the mock

- The toast "Cannot open a terminal: …": the mock's `openTerminal` never fails (`src/terminals.ts:568`).
- A terminal drawn by xterm's DOM renderer after the WebGL context is lost (sleep and wake, a display change): headless WebKit keeps its context (`src/terminals.ts:1549`). Every picture here is the WebGL renderer's (the spec checks each shown pane has its canvas), so no Chromium file was needed.
- A Viewer's note on a watched terminal, "Alice is driving" without "Ask to drive" (`src/terminals.ts:1342`): `?mock=guest` shares no terminal, and `?mock=shared` has no Viewer.
- Terminals being reattached while the app restores a launch (`reattaching`, `src/store.ts:574`): the mock restores nothing, and the area has no look of its own for it (a terminal's buffer is simply replayed).
- The tooltips (the tab's "Terminal N" / pair / "Pinned" lines, the exit code on "exited", "Set with hive badge", the watched label's "120 columns, 40 rows · …"): native `title` attributes, drawn by the system, not by the page (`src/shell/TerminalArea.tsx:193`, `:259`, `:270`, `:282`).
- The pointer's shape (the divider's `col-resize`, the link's hand) and a dead key's or an input method's composition text in the terminal: the system draws them.
- Not states of this build, so no picture: three panes or a split in rows (a split is a pair, side by side, `src/tabs.ts`); a "no hooks" badge (no such badge in `src/shell/TerminalArea.tsx`); tab groups; the project's name on tabs of the same name (a tab shows its worktree's name only; "(tab N)" tells them apart only in "Replace with"); an overlay for files dropped from the system (the paths are typed into the terminal, or the toast of `toast-remote-drop`); background commands (they show in the sidebar: the chrome area); a header on a terminal's pane (only a file's pane has one).
- Windows / Linux variants were not captured: there the terminal's menu shows `Ctrl+Shift+C` / `Ctrl+Shift+V` and the empty state's key chip and text differ; the layout is the same.

### Looks generic (for 33.2)

- The tab bar: flat rectangles divided by 1 px lines, a stock terminal / file icon, a plain × and "+", the active tab told only by its background and text colour (no accent, no shape of its own) (`tabbar-active-inactive`, `tabbar-file-tabs`).
- The tab's badges ("exited", `hive badge`, "… is typing"): one grey outlined chip for three different meanings (`tabbar-badges`, `tabbar-driving`).
- The empty states: a light outline icon, a line of text, a primary button (`empty-no-project`, `empty-no-terminal`).
- The menus: the stock list of icon + label + key chip, a hairline between groups (`menu-tab-terminal`, `menu-terminal`, `tabbar-new-tab-menu`).
- The search bar: the stock find widget (field, count, two arrows, Aa, ×) in a bordered box (`search-matches`).
- The chips inside a pane (the drive note, the ask, the watched label, "Reconnecting to gpu-box…"): small bordered boxes on `--panel`, each with its own offsets (`shared-driving-asked`, `shared-watched`, `remote-host-down`).
- The scrollbar: xterm's default, a 14 px square grey slab (`terminal-scrollbar`).
- The split's divider and the pane's drop zone: a 1 px line that turns accent, and an accent-tinted rounded rectangle (`split-divider-hover`, `split-drop-left`).
- The toasts: a panel-coloured box with a 2 px accent edge (3 px before 33.1) and a × (`toast-pinned-close`, `toast-remote-drop`).
- The tab's progress bar: a 16 px track with a coloured fill, close to a stock progress element (`tabbar-badges`).

### Seen while capturing (for the area's pass)

- A window narrower than about 900 px gives the terminals almost no room: at 700 px they are 56 px wide (the prompt wraps at two columns), and at the macOS minimum of 640 px (`src-tauri/tauri.macos.conf.json:19`) the sidebar (264) and the side panel (380) take the whole width, so no terminal shows until a side is closed (`narrow-700`, `narrow-640`).
- On WebKit a terminal sometimes keeps the cells it measured before Hive Mono applied: 18 px rows instead of 20 px at 13 px, so one more row and thinner glyphs than its neighbours (about 3 % of the states here, before the spec's guard); `src/terminals.ts:155` loads the faces and measures again, yet a terminal opened later can still miss it. Not in a picture: the spec measures again before each one.
- The terminal's scrollbar is xterm's own: 14 px wide and square where the app's scrollbars are 10 px and round, inset from the pane's right edge by the pane's padding, and it stays shown after any output until the pointer has entered and left the pane (`terminal-scrollbar`, `terminal-scrollbar-hover`). The drive note, the ask and the watched label (`right: 6px`, `src/styles.css:6344`, `:6383`) sit over its track (`shared-driving-asked`).
- The search bar's width follows its count: "1000+ matches" makes it wider than "11 of 11" (`src/styles.css:997`), and in a split's pane it covers the pane's first line nearly from edge to edge (`search-limit`, `search-in-split`).
- A shell mark's bar (`src/styles.css:631`) touches the first glyph of the prompt, and in a split the pane's first column starts at the divider with no gap (`terminal-shell-marks`, `split-terminals`).
- The theme's ANSI black (0 and 8) is nearly invisible on One Dark's terminal background, and white (7 and 15) on One Light's; "dim" text is hard to read in both (`terminal-ansi-colours`).
- A chat's title is set in the sans face at the body size, a terminal's name in the mono face, side by side in one bar (`src/styles.css:872`, `tabbar-chat-titles`).
- With more tabs than fit, the bar scrolls with no scrollbar, no fade and no arrow: the last visible tab is simply cut (`scrollbar-width: none`, `src/styles.css:818`; `tabbar-many-start`).
- An inactive tab hides its × until hovered, so tabs change what they show under the pointer; a pinned tab's pin looks like a button but is not one, and does not react (`src/styles.css:907`, `:931`; `tabbar-tab-hover`, `tabbar-pinned-hover`).
- The focus rings differ inside one tab: the label's is a rectangle inside the tab that leaves the × out, the ×'s is rounded and outside it (`tabbar-tab-focus`, `tabbar-close-focus`). The divider's keyboard focus looks exactly like its hover: no ring (`src/styles.css:4773`, `split-divider-focus`).
- "+" shows nothing while its menu is open (no pressed look), and with nothing selected the whole body is blank: no text says to pick a worktree (`tabbar-new-tab-menu`, `empty-no-selection`).
- The two empty states are laid out differently: "No project open" is a left-aligned 400 px column, "No terminal in fix-login" is centred (`src/styles.css:2528`, `:2538`; `empty-no-project`, `empty-no-terminal`).
- Disabled menu items are very faint, most of all "Close terminal · Unpin to close", whose hint is the point of the row (`menu-tab-pinned`, `menu-tab-replace-disabled`, `menu-terminal`).
- In a pair, only the cursor (filled or hollow) and the active tab tell which pane has the focus; the panes themselves look the same (`split-terminals`, `split-terminals-left-focused`). A file's pane has a header and a terminal's has none, so the two sides of a mixed pair start at different heights (`split-terminal-file`).
- The attention outline uses one colour for three states (permission, plan approval, a question) and is drawn inside the pane's padding, over the shell mark's column (`split-attention`, `split-attention-plan-answer`).
- The driver's name is cased as the service sends it: "Alice is typing" on one tab, "bob is typing" on another (`tabbar-driving`, `shared-handed-over`). A terminal of one's own driven by a teammate is redrawn at the driver's size, tiny in a large pane, with nothing saying why (`shared-own-driven`).
- An exited terminal says so only on its tab: nothing in the pane itself, which keeps a filled cursor (`terminal-exited`).
- A Viewer's worktree without terminals shows an empty tab bar strip above "No terminal in redesign", and no word that a Viewer cannot open one (`empty-no-terminal-viewer`).
- A confirmation toast fades out by itself after 4 s (`src/styles.css:4137`); a screenshot ends every animation, so the spec takes that fade away to show the toast (`toast-pinned-close`).

## The editor, the diff and reviews (33.5)

Everything under `src/viewer/` (the editor, the diff, the find bar, code intelligence, Markdown, tables, media, review comments, the Send button) and `src/shell/Markdown.tsx`, `LineAuthor.tsx`, `CommitBox.tsx`, `CommitPicker.tsx`, `PushDialog.tsx`, `ReviewDialogs.tsx`, `ReferencesView.tsx`, with the file view's header (`FileView` in `src/shell/RightPanel.tsx`).
Spec: `e2e/inventory/editor.inv.ts`. “same” means the path of the row above, continued.

### The editor: a file as text

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-1 | The whole window with a changed file open as editable text | `/` → fix-login → panel Files → `src/auth/session.ts` | [dark](inventory/editor/text-window-dark.webp) · [light](inventory/editor/text-window-light.webp) |
| editor-2 | File header of a changed file: status letter, path, counts, Save (disabled), Diff, Comment, external editor, Send to agent, Seen | same | [dark](inventory/editor/text-header-changed-dark.webp) · [light](inventory/editor/text-header-changed-light.webp) |
| editor-3 | Header button under the pointer (Diff) | same → hover Diff | [dark](inventory/editor/text-header-hover-dark.webp) · [light](inventory/editor/text-header-hover-light.webp) |
| editor-4 | Header button with the keyboard focus ring (Diff) | same → ⌥Tab from the file's tab until Diff has the focus | [dark](inventory/editor/text-header-focus-dark.webp) · [light](inventory/editor/text-header-focus-light.webp) |
| editor-5 | File header of an unchanged file (no letter, no counts, no Seen) | `/` → fix-login → panel Files → `src/auth/login.ts` → text replaced by a TypeScript sample → ⌘S | [dark](inventory/editor/text-header-unchanged-dark.webp) · [light](inventory/editor/text-header-unchanged-light.webp) |
| editor-6 | TypeScript text: syntax colours, line numbers, active line, cursor | same → click line 12 | [dark](inventory/editor/text-typescript-dark.webp) · [light](inventory/editor/text-typescript-light.webp) |
| editor-7 | Three lines selected; Comment enabled, Send to agent disabled (no agent) | same → click line 10 → ⇧↓ ×3 | [dark](inventory/editor/text-selection-dark.webp) · [light](inventory/editor/text-selection-light.webp) |
| editor-8 | Unsaved edits: the dot on the file's tab, Save enabled, the gutter's modified mark | `/` → fix-login → panel Files → `src/auth/login.ts` → type on line 1 | [dark](inventory/editor/text-unsaved-dark.webp) · [light](inventory/editor/text-unsaved-light.webp) |
| editor-9 | Change gutter: added, modified and removed marks beside the line numbers | `/` → fix-login → panel Files → `src/auth/session.ts` → add a line at the top, delete line 9 | [dark](inventory/editor/text-gutter-markers-dark.webp) · [light](inventory/editor/text-gutter-markers-light.webp) |
| editor-10 | The same marks close up, with the text | same | [dark](inventory/editor/text-gutter-markers-top-dark.webp) · [light](inventory/editor/text-gutter-markers-top-light.webp) |
| editor-11 | A line wider than the view (no wrapping) | `/` → fix-login → panel Files → `src/auth/login.ts` → text replaced by one 380-character line | [dark](inventory/editor/text-long-line-dark.webp) · [light](inventory/editor/text-long-line-light.webp) |
| editor-12 | The horizontal scrollbar of a long line, at the bottom of the view | same | [dark](inventory/editor/text-long-line-scrollbar-dark.webp) · [light](inventory/editor/text-long-line-scrollbar-light.webp) |
| editor-13 | An empty buffer | same → select all, delete | [dark](inventory/editor/text-empty-dark.webp) · [light](inventory/editor/text-empty-light.webp) |
| editor-14 | A 400-line file scrolled, the vertical scrollbar under the pointer | `/` → fix-login → panel Files → `src/server.ts` → scroller set to 900 px, pointer over it | [dark](inventory/editor/text-scrolled-dark.webp) · [light](inventory/editor/text-scrolled-light.webp) |

### Notices and the conflict banner

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-15 | “Open in external editor” in a browser: the error line under the header | `/` → fix-login → panel Files → `src/auth/login.ts` → Open in external editor | [dark](inventory/editor/notice-external-editor-dark.webp) · [light](inventory/editor/notice-external-editor-light.webp) |
| editor-16 | A save the service refused | `/` → fix-login → panel Files → `src/auth/login.ts` → type → a `save_failed` message injected through `src/connect.ts` (`onMessage`) | [dark](inventory/editor/notice-save-failed-dark.webp) · [light](inventory/editor/notice-save-failed-light.webp) |
| editor-17 | “Binary file not shown.” | `transport.openFile` wrapped in the page so that the first answer for `src/auth/login.ts` is `binary: true` → open it from Files | [dark](inventory/editor/notice-binary-dark.webp) · [light](inventory/editor/notice-binary-light.webp) |
| editor-18 | “File too large to show.” | same, with `too_large: true` | [dark](inventory/editor/notice-too-large-dark.webp) · [light](inventory/editor/notice-too-large-light.webp) |
| editor-19 | A file the service could not open: its error | same, with `error: "cannot open …"` | [dark](inventory/editor/notice-error-dark.webp) · [light](inventory/editor/notice-error-light.webp) |
| editor-20 | “Changed on disk.” banner with Reload / Keep mine / View diff | `/` → fix-login → panel Files → `README.md` → type → terminal `write README.md the agent's text` → back to the file's tab | [dark](inventory/editor/conflict-changed-dark.webp) · [light](inventory/editor/conflict-changed-light.webp) |
| editor-21 | A banner button under the pointer (Keep mine) | same → hover Keep mine | [dark](inventory/editor/conflict-choice-hover-dark.webp) · [light](inventory/editor/conflict-choice-hover-light.webp) |
| editor-22 | View diff pressed: the disk's text against the buffer | same → View diff | [dark](inventory/editor/conflict-view-diff-dark.webp) · [light](inventory/editor/conflict-view-diff-light.webp) |
| editor-23 | “Deleted on disk.” banner | same → a `file` message with no content injected through `onMessage` | [dark](inventory/editor/conflict-deleted-dark.webp) · [light](inventory/editor/conflict-deleted-light.webp) |

### Code intelligence

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-24 | Status line asking: “TypeScript's server can run this project's code and any program, as you. Allow it in shop?” with Allow / Don't allow | `/` → fix-login → panel Files → `src/server.ts` | [dark](inventory/editor/code-status-ask-dark.webp) · [light](inventory/editor/code-status-ask-light.webp) |
| editor-25 | “Not allowed for this project” with Allow, on a remote host (on this Mac there is no line) | same → injected `code_status` (`not_trusted`) | [dark](inventory/editor/code-status-not-allowed-dark.webp) · [light](inventory/editor/code-status-not-allowed-light.webp) |
| editor-26 | Server ready: “1 error, 1 warning” | same → Allow | [dark](inventory/editor/code-status-ready-diagnostics-dark.webp) · [light](inventory/editor/code-status-ready-diagnostics-light.webp) |
| editor-27 | Server starting | same → a `code_status` message (`starting`) injected through `onMessage` | [dark](inventory/editor/code-status-starting-dark.webp) · [light](inventory/editor/code-status-starting-light.webp) |
| editor-28 | Server indexing, with its progress “3/12” | same → injected `code_status` (`indexing`) | [dark](inventory/editor/code-status-indexing-dark.webp) · [light](inventory/editor/code-status-indexing-light.webp) |
| editor-29 | Language off in Settings | same → injected `code_status` (`off`) | [dark](inventory/editor/code-status-off-dark.webp) · [light](inventory/editor/code-status-off-light.webp) |
| editor-30 | Server stopped: Restart / Show log | same → injected `code_status` (`stopped`) | [dark](inventory/editor/code-status-stopped-dark.webp) · [light](inventory/editor/code-status-stopped-light.webp) |
| editor-31 | Server crashed: “the server stopped 3 times”, Restart / Show log | same → injected `code_status` (`crashed`) | [dark](inventory/editor/code-status-crashed-dark.webp) · [light](inventory/editor/code-status-crashed-light.webp) |
| editor-32 | “Server log” dialog | same → Show log | [dark](inventory/editor/code-status-log-dark.webp) · [light](inventory/editor/code-status-log-light.webp) |
| editor-33 | The offer of Rust's server answered: no line; Rust colours | `/` → fix-login → Files → New File… `main.rs` → Not now → type a function | [dark](inventory/editor/code-status-missing-dark.webp) · [light](inventory/editor/code-status-missing-light.webp) |
| editor-34 | Diagnostics: gutter dots, squiggles under the text | `/` → fix-login → panel Files → `src/server.ts` → Allow | [dark](inventory/editor/diagnostics-marks-dark.webp) · [light](inventory/editor/diagnostics-marks-light.webp) |
| editor-35 | An error's message under the pointer | same → hover the underlined text of line 1 | [dark](inventory/editor/diagnostics-hover-error-dark.webp) · [light](inventory/editor/diagnostics-hover-error-light.webp) |
| editor-36 | A warning's message at the cursor, by keyboard | same → ⌘↑ → ⌥F8 | [dark](inventory/editor/diagnostics-keyboard-warning-dark.webp) · [light](inventory/editor/diagnostics-keyboard-warning-light.webp) |
| editor-37 | Occurrences of the word under the cursor without a server: “400 text matches” | `/` → fix-login → panel Files → `src/server.ts` → cursor inside `server` on line 3 | [dark](inventory/editor/occurrences-text-dark.webp) · [light](inventory/editor/occurrences-text-light.webp) |
| editor-38 | Occurrences from the server: “400 occurrences” | same → Allow → cursor inside `server` | [dark](inventory/editor/occurrences-server-dark.webp) · [light](inventory/editor/occurrences-server-light.webp) |
| editor-39 | Hover card: signature and documentation | `/` → fix-login → panel Files → `src/server.ts` → Allow → pointer over a word of line 5 | [dark](inventory/editor/hover-info-dark.webp) · [light](inventory/editor/hover-info-light.webp) |
| editor-40 | Completion list while typing, first item selected (no documentation box) | `/` → fix-login → panel Files → `src/server.ts` → Allow → new first line → type `cons` | [dark](inventory/editor/completion-list-dark.webp) · [light](inventory/editor/completion-list-light.webp) |
| editor-41 | Completion with the selected item's documentation beside it | same → ↓ | [dark](inventory/editor/completion-docs-dark.webp) · [light](inventory/editor/completion-docs-light.webp) |
| editor-42 | A label wider than the list, long documentation | same → text replaced → type `drawE` | [dark](inventory/editor/completion-long-label-dark.webp) · [light](inventory/editor/completion-long-label-light.webp) |
| editor-161 | Hive's server offered: Install, 14.6 MB / Not now | `/` → fix-login → panel Files → `src/server.ts` → injected `code_status` (`offer`) | [dark](inventory/editor/code-status-offer-dark.webp) · [light](inventory/editor/code-status-offer-light.webp) |
| editor-162 | Its download on the way: Cancel | `/` → fix-login → panel Files → `src/server.ts` → injected `code_status` (`installing`) | [dark](inventory/editor/code-status-installing-dark.webp) · [light](inventory/editor/code-status-installing-light.webp) |
| editor-163 | A download refused: Try again / Report it / Open Plugins | `/` → fix-login → panel Files → `src/server.ts` → injected `code_status` (`failed`) | [dark](inventory/editor/code-status-failed-dark.webp) · [light](inventory/editor/code-status-failed-light.webp) |
| editor-164 | Its files damaged | `/` → fix-login → panel Files → `src/server.ts` → injected `code_status` (`damaged`) | [dark](inventory/editor/code-status-damaged-dark.webp) · [light](inventory/editor/code-status-damaged-light.webp) |
| editor-165 | The program it needs is not on the `PATH`: how to install it / Check again | `/` → fix-login → panel Files → `src/server.ts` → injected `code_status` (`needs_tool`) | [dark](inventory/editor/code-status-needs-tool-dark.webp) · [light](inventory/editor/code-status-needs-tool-light.webp) |
| editor-166 | A server Hive does not download: its command, Copy / Check again | `/` → fix-login → panel Files → `src/server.ts` → injected `code_status` (`command`) | [dark](inventory/editor/code-status-command-dark.webp) · [light](inventory/editor/code-status-command-light.webp) |
| editor-167 | Errors hidden, the project's TypeScript being older than Hive's: why, Show errors | `/` → fix-login → panel Files → `src/server.ts` → Allow → injected `code_diagnostics` (`hidden`) | [dark](inventory/editor/code-status-errors-hidden-dark.webp) · [light](inventory/editor/code-status-errors-hidden-light.webp) |

### Find and replace

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-43 | Find bar just opened: Find and Replace fields, the three options, next / previous, Replace / Replace all, close | `/` → fix-login → panel Files → `README.md` → text replaced by four short lines → ⌘F | [dark](inventory/editor/find-empty-dark.webp) · [light](inventory/editor/find-empty-light.webp) |
| editor-44 | Matches highlighted, the current one stronger | same → type `foo` → Enter | [dark](inventory/editor/find-matches-dark.webp) · [light](inventory/editor/find-matches-light.webp) |
| editor-45 | “Match case” and “Match whole word” pressed; “Next match” under the pointer | same → press both options → hover Next match | [dark](inventory/editor/find-toggles-pressed-dark.webp) · [light](inventory/editor/find-toggles-pressed-light.webp) |
| editor-46 | A search with no match (the bar says nothing) | same → Find “nothing like it” | [dark](inventory/editor/find-no-results-dark.webp) · [light](inventory/editor/find-no-results-light.webp) |
| editor-47 | “Invalid regular expression”, the field in the error colour | same → Use regular expression → Find `fo(` | [dark](inventory/editor/find-invalid-regexp-dark.webp) · [light](inventory/editor/find-invalid-regexp-light.webp) |
| editor-48 | Replace filled in, “Replace all” with the focus ring | same → Find `foo`, Replace `bar` → ⌥Tab to Replace all | [dark](inventory/editor/find-replace-dark.webp) · [light](inventory/editor/find-replace-light.webp) |

### References, definition, outline

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-49 | References view without a server: “Text matches for “value””, files and lines | `/` → fix-login → panel Files → `src/auth/login.ts` → cursor in `value` → ⇧F12 | [dark](inventory/editor/references-text-matches-dark.webp) · [light](inventory/editor/references-text-matches-light.webp) |
| editor-50 | References from the server: “References to “value””, a line under the pointer | same → Allow → ⇧F12 → hover a line | [dark](inventory/editor/references-server-row-hover-dark.webp) · [light](inventory/editor/references-server-row-hover-light.webp) |
| editor-51 | A reference opened: the file at its line | same → click `src/components/Button.tsx:2` | [dark](inventory/editor/references-opened-line-dark.webp) · [light](inventory/editor/references-opened-line-light.webp) |
| editor-52 | References view with nothing asked yet | `/` → fix-login → panel Files → `src/auth/login.ts` → panel References | [dark](inventory/editor/references-hint-dark.webp) · [light](inventory/editor/references-hint-light.webp) |
| editor-53 | “Searching…” | same → `useHive.setState({ references })` with `files: null` (the mock answers at once) | [dark](inventory/editor/references-searching-dark.webp) · [light](inventory/editor/references-searching-light.webp) |
| editor-54 | A search with no reference | same → store set with `files: []` | [dark](inventory/editor/references-none-dark.webp) · [light](inventory/editor/references-none-light.webp) |
| editor-55 | A long path and a long line cut, “Too many: only the first 2 show.”, an error line | same → store set with one long file, `truncated: true` and an `error` | [dark](inventory/editor/references-long-truncated-error-dark.webp) · [light](inventory/editor/references-long-truncated-error-light.webp) |
| editor-56 | Go to definition into a library file: read-only, “Read-only: outside the worktree.”, its tab | `/` → fix-login → panel Files → `src/auth/login.ts` → Allow → cursor in `value` → F12 | [dark](inventory/editor/definition-external-file-dark.webp) · [light](inventory/editor/definition-external-file-light.webp) |
| editor-57 | The References view listing the definition | same (side panel) | [dark](inventory/editor/definition-list-dark.webp) · [light](inventory/editor/definition-list-light.webp) |
| editor-58 | Outline in the palette without a server: “No language server for this file” | `/` → fix-login → panel Files → `src/server.ts` → ⇧⌘P → `@` | [dark](inventory/editor/outline-no-server-dark.webp) · [light](inventory/editor/outline-no-server-light.webp) |
| editor-59 | Outline: the file's symbols with their kinds and lines | same → Allow → ⇧⌘P → `@` | [dark](inventory/editor/outline-symbols-dark.webp) · [light](inventory/editor/outline-symbols-light.webp) |
| editor-60 | Outline filtered to one symbol | same → `@tot` | [dark](inventory/editor/outline-filtered-dark.webp) · [light](inventory/editor/outline-filtered-light.webp) |

### Who wrote this line?

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-61 | A line number's menu: “Who wrote this line?” | `/` → fix-login → panel Files → `src/auth/session.ts` → right-click line number 6 | [dark](inventory/editor/line-menu-dark.webp) · [light](inventory/editor/line-menu-light.webp) |
| editor-62 | Answer with no session: the explanation and the commit line | same → Who wrote this line? | [dark](inventory/editor/line-author-commit-only-dark.webp) · [light](inventory/editor/line-author-commit-only-light.webp) |
| editor-63 | “You, in Hive's editor” | same → the menu on line 2 | [dark](inventory/editor/line-author-editor-dark.webp) · [light](inventory/editor/line-author-editor-light.webp) |
| editor-64 | “Probably … subagent of …” with “Show session” | same → the menu on line 1 | [dark](inventory/editor/line-author-probably-dark.webp) · [light](inventory/editor/line-author-probably-light.webp) |
| editor-65 | The answer's “Show session” with the focus ring | same → ⌥Tab to Show session | [dark](inventory/editor/line-author-probably-focus-dark.webp) · [light](inventory/editor/line-author-probably-focus-light.webp) |
| editor-66 | A session's edit: the Sessions view opens on its row, the edit under it | same → the menu on line 40 | [dark](inventory/editor/line-author-session-row-dark.webp) · [light](inventory/editor/line-author-session-row-light.webp) |
| editor-67 | A file with no record at all | `/` → fix-login → panel Files → `src/auth/login.ts` → the menu on line 2 | [dark](inventory/editor/line-author-unknown-dark.webp) · [light](inventory/editor/line-author-unknown-light.webp) |

### Markdown

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-68 | A Markdown file as text: headings, emphasis, lists, a table, a fenced block coloured in its language | `/` → fix-login → panel Files → `README.md` → text replaced by a sample document | [dark](inventory/editor/markdown-text-dark.webp) · [light](inventory/editor/markdown-text-light.webp) |
| editor-69 | Header with the eye (“Show rendered Markdown”) under the pointer | same → hover the eye | [dark](inventory/editor/markdown-eye-hover-dark.webp) · [light](inventory/editor/markdown-eye-hover-light.webp) |
| editor-70 | Rendered: headings, emphasis, inline code, link, task list, lists, quote, table, code block, an image's alt text, rule | same → the eye | [dark](inventory/editor/markdown-preview-dark.webp) · [light](inventory/editor/markdown-preview-light.webp) |
| editor-71 | Header with the eye pressed | same | [dark](inventory/editor/markdown-eye-pressed-dark.webp) · [light](inventory/editor/markdown-eye-pressed-light.webp) |
| editor-72 | A code block under the pointer: its “Copy code” button | same → hover the code block | [dark](inventory/editor/markdown-code-hover-dark.webp) · [light](inventory/editor/markdown-code-hover-light.webp) |
| editor-73 | A link under the pointer, inline code and a path in a paragraph | same → hover the link | [dark](inventory/editor/markdown-link-hover-dark.webp) · [light](inventory/editor/markdown-link-hover-light.webp) |
| editor-74 | A paragraph being edited in the preview (its source in a field) | same → click the first paragraph | [dark](inventory/editor/markdown-block-edit-dark.webp) · [light](inventory/editor/markdown-block-edit-light.webp) |
| editor-75 | A table being edited in the preview | same → Esc → click the table | [dark](inventory/editor/markdown-block-edit-table-dark.webp) · [light](inventory/editor/markdown-block-edit-table-light.webp) |
| editor-76 | A rendered table wider than the view, a long path | `/` → fix-login → panel Files → `docs/api.md` → the eye | [dark](inventory/editor/markdown-preview-wide-dark.webp) · [light](inventory/editor/markdown-preview-wide-light.webp) |
| editor-77 | “Changed on disk.” over the rendered file (no View diff there) | `/` → fix-login → panel Files → `README.md` → text replaced by a sample document → terminal `write README.md …` → back to the tab → the eye | [dark](inventory/editor/markdown-preview-conflict-dark.webp) · [light](inventory/editor/markdown-preview-conflict-light.webp) |

### HTML page and media

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-78 | An HTML file as text, with “Preview the page” in the header | `/` → fix-login → Files → New File… `page.html` → text replaced by a small page | [dark](inventory/editor/page-text-dark.webp) · [light](inventory/editor/page-text-light.webp) |
| editor-79 | The page's preview in its frame | same → Preview the page (the spec answers `http://hive-file.localhost/mock/**` with the page, which nothing serves in a browser) | [dark](inventory/editor/page-preview-dark.webp) · [light](inventory/editor/page-preview-light.webp) |
| editor-80 | A changed image: header with M and Seen, the picture centred | `/` → refactor-auth → panel Diff → `assets/logo.png` | [dark](inventory/editor/media-image-changed-dark.webp) · [light](inventory/editor/media-image-changed-light.webp) |
| editor-81 | A PDF in the browser's own viewer, under “No changes in this file.” | `/` → fix-login → Files → New File… `guide.pdf` | [dark](inventory/editor/media-pdf-header-dark.webp) · [light](inventory/editor/media-pdf-header-light.webp) |

### Tables

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-82 | A CSV file as a table: header row, row numbers, “Show as a table” pressed | `/` → fix-login → panel Files → `data/orders.csv` | [dark](inventory/editor/table-default-dark.webp) · [light](inventory/editor/table-default-light.webp) |
| editor-83 | The table button under the pointer | same → hover Show as a table | [dark](inventory/editor/table-toggle-hover-dark.webp) · [light](inventory/editor/table-toggle-hover-light.webp) |
| editor-84 | A cell selected | same → click “Customer 2” | [dark](inventory/editor/table-cell-selected-dark.webp) · [light](inventory/editor/table-cell-selected-light.webp) |
| editor-85 | A cell being edited (“Cell value”) | same → double-click it | [dark](inventory/editor/table-cell-editing-dark.webp) · [light](inventory/editor/table-cell-editing-light.webp) |
| editor-86 | A cell edited: the tab's unsaved dot, Save enabled | same → type `Ann` → Enter | [dark](inventory/editor/table-cell-edited-unsaved-dark.webp) · [light](inventory/editor/table-cell-edited-unsaved-light.webp) |
| editor-87 | The table's menu: insert and delete rows and columns, a danger item under the pointer | same → right-click “Customer 4” → hover Delete Row | [dark](inventory/editor/table-menu-dark.webp) · [light](inventory/editor/table-menu-light.webp) |
| editor-88 | The end of the table: a short last row padded with empty cells | same → scrolled to the end | [dark](inventory/editor/table-end-dark.webp) · [light](inventory/editor/table-end-light.webp) |
| editor-89 | Find in the table: “1 of 11”, the matching cells marked | `/` → fix-login → panel Files → `data/orders.csv` → click a cell → ⌘F → `customer 1` → Enter | [dark](inventory/editor/table-find-dark.webp) · [light](inventory/editor/table-find-light.webp) |
| editor-90 | Find in the table: “No results” | same → Find “nothing like it” | [dark](inventory/editor/table-find-no-results-dark.webp) · [light](inventory/editor/table-find-no-results-light.webp) |
| editor-91 | The CSV as text (the table button not pressed) | same → Esc → Show as a table | [dark](inventory/editor/table-as-text-dark.webp) · [light](inventory/editor/table-as-text-light.webp) |
| editor-92 | “No rows.” with “Add a row” | `/` → fix-login → panel Files → `data/orders.csv` → a `table` message with one empty sheet injected through `onMessage` | [dark](inventory/editor/table-no-rows-dark.webp) · [light](inventory/editor/table-no-rows-light.webp) |
| editor-93 | A workbook: sheet tabs, a long cell cut, the notes “Showing 3 of more than 12,000 rows” and “Read-only: not all of the file was read.” | same → injected `table` with two sheets, the first `partial` | [dark](inventory/editor/table-sheets-partial-dark.webp) · [light](inventory/editor/table-sheets-partial-light.webp) |
| editor-94 | A table the service could not read: its error | same → injected `table` with an `error` | [dark](inventory/editor/table-error-dark.webp) · [light](inventory/editor/table-error-light.webp) |

### The diff

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-95 | The whole window with a file's diff open and the Diff view beside it | `/` → fix-login → panel Diff → `src/auth/session.ts` | [dark](inventory/editor/diff-window-dark.webp) · [light](inventory/editor/diff-window-light.webp) |
| editor-96 | File header in diff mode: Edit instead of Save/Diff | same | [dark](inventory/editor/diff-header-dark.webp) · [light](inventory/editor/diff-header-light.webp) |
| editor-97 | Unified diff: removed and added lines, the changed part of a line stronger, a collapsed stretch | same | [dark](inventory/editor/diff-modified-dark.webp) · [light](inventory/editor/diff-modified-light.webp) |
| editor-98 | “30 unchanged lines” under the pointer | same → hover the collapsed row | [dark](inventory/editor/diff-collapsed-hover-dark.webp) · [light](inventory/editor/diff-collapsed-hover-light.webp) |
| editor-99 | The stretch opened | same → click it | [dark](inventory/editor/diff-expanded-dark.webp) · [light](inventory/editor/diff-expanded-light.webp) |
| editor-100 | Added lines selected in the diff; Comment enabled | `/` → fix-login → panel Diff → `src/auth/session.ts` → click line 39 → ⇧click line 41 | [dark](inventory/editor/diff-selection-dark.webp) · [light](inventory/editor/diff-selection-light.webp) |
| editor-101 | The colour-blind palette (blue and orange) | `/` → fix-login → panel Diff → `src/auth/session.ts` → ⌘, → Appearance → Diff colors → Color-blind (blue and orange) | [dark](inventory/editor/diff-color-blind-dark.webp) · [light](inventory/editor/diff-color-blind-light.webp) |
| editor-102 | A new (untracked) file: every line added; a teammate's seen chip (B) before Seen | `/` → feat-checkout → panel Diff → `src/checkout/shipping.ts` | [dark](inventory/editor/diff-added-file-dark.webp) · [light](inventory/editor/diff-added-file-light.webp) |
| editor-103 | Seen checked | same → Seen | [dark](inventory/editor/diff-seen-checked-dark.webp) · [light](inventory/editor/diff-seen-checked-light.webp) |
| editor-104 | Seen with the focus ring | same → ⌥Tab to Seen | [dark](inventory/editor/diff-seen-focus-dark.webp) · [light](inventory/editor/diff-seen-focus-light.webp) |
| editor-105 | A deleted file: every line removed, Edit disabled | `/` → refactor-auth → panel Diff → `src/legacy/jwt.ts` | [dark](inventory/editor/diff-deleted-file-dark.webp) · [light](inventory/editor/diff-deleted-file-light.webp) |
| editor-106 | A renamed file (R) with a changed line | same → `src/auth/token.ts` | [dark](inventory/editor/diff-renamed-file-dark.webp) · [light](inventory/editor/diff-renamed-file-light.webp) |
| editor-107 | “No changes in this file.” over the file's text | same → `package.json` → Compare with → Since fix login redirect's last turn | [dark](inventory/editor/diff-no-changes-dark.webp) · [light](inventory/editor/diff-no-changes-light.webp) |

### The diff's base and the commit picker

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-108 | The Diff view's summary with “Compare with” under the pointer | `/` → refactor-auth → panel Diff → hover the select | [dark](inventory/editor/diff-base-closed-hover-dark.webp) · [light](inventory/editor/diff-base-closed-hover-light.webp) |
| editor-109 | “Compare with” open: HEAD, main (chosen), two agents' last turns, A commit… | same → click it → hover an option | [dark](inventory/editor/diff-base-menu-dark.webp) · [light](inventory/editor/diff-base-menu-light.webp) |
| editor-110 | HEAD chosen | same → HEAD | [dark](inventory/editor/diff-base-head-dark.webp) · [light](inventory/editor/diff-base-head-light.webp) |
| editor-111 | The menu in a main worktree: no branch option | same → main (shop) → Compare with | [dark](inventory/editor/diff-base-menu-main-dark.webp) · [light](inventory/editor/diff-base-menu-main-light.webp) |
| editor-112 | “Compare with a commit”: This branch / Older commits, hash, subject, author, date | `/` → refactor-auth → panel Diff → Compare with → A commit… | [dark](inventory/editor/commit-picker-dark.webp) · [light](inventory/editor/commit-picker-light.webp) |
| editor-113 | A commit under the pointer | same → hover the third row | [dark](inventory/editor/commit-picker-row-hover-dark.webp) · [light](inventory/editor/commit-picker-row-hover-light.webp) |
| editor-114 | The list filtered | same → type `depend` | [dark](inventory/editor/commit-picker-filtered-dark.webp) · [light](inventory/editor/commit-picker-filtered-light.webp) |
| editor-115 | “No commits found” | same → type “nothing like it” | [dark](inventory/editor/commit-picker-none-dark.webp) · [light](inventory/editor/commit-picker-none-light.webp) |
| editor-116 | “Loading commits…” | same → the worktree's entry removed from the store's `commits` (the mock answers at once) | [dark](inventory/editor/commit-picker-loading-dark.webp) · [light](inventory/editor/commit-picker-loading-light.webp) |
| editor-117 | The list's error | same → store's `commits` set with an `error` | [dark](inventory/editor/commit-picker-error-dark.webp) · [light](inventory/editor/commit-picker-error-light.webp) |
| editor-118 | A commit chosen: its short hash in the select | same → reopen → click `c3d4e5f` | [dark](inventory/editor/diff-base-commit-dark.webp) · [light](inventory/editor/diff-base-commit-light.webp) |

### Review comments

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-119 | Comment under the pointer, lines selected | `/` → fix-login → panel Diff → `src/auth/session.ts` → select lines 39–41 → hover Comment | [dark](inventory/editor/comment-button-hover-dark.webp) · [light](inventory/editor/comment-button-hover-light.webp) |
| editor-120 | The comment field: “Lines 39–41”, its placeholder | same → Comment | [dark](inventory/editor/comment-input-empty-dark.webp) · [light](inventory/editor/comment-input-empty-light.webp) |
| editor-121 | A comment typed, wrapping to a second line | same → type | [dark](inventory/editor/comment-input-typed-dark.webp) · [light](inventory/editor/comment-input-typed-light.webp) |
| editor-122 | Commented lines marked in the diff | same → Enter | [dark](inventory/editor/comment-marked-lines-dark.webp) · [light](inventory/editor/comment-marked-lines-light.webp) |
| editor-123 | Comments view, empty: the hint | `/` → fix-login → panel Comments | [dark](inventory/editor/comments-none-dark.webp) · [light](inventory/editor/comments-none-light.webp) |
| editor-124 | Open, Outdated and Resolved groups: path, author and time, the code, the text, Send / Resolve or Reopen / Edit / Delete | same → four comments through `transport.addComment` → Resolve one → terminal `write src/auth/session.ts …` | [dark](inventory/editor/comments-groups-dark.webp) · [light](inventory/editor/comments-groups-light.webp) |
| editor-125 | A comment being edited in place | same → Edit → type | [dark](inventory/editor/comments-editing-dark.webp) · [light](inventory/editor/comments-editing-light.webp) |
| editor-126 | An edited comment (“edited”), Delete under the pointer | same → Enter → hover Delete | [dark](inventory/editor/comments-edited-delete-hover-dark.webp) · [light](inventory/editor/comments-edited-delete-hover-light.webp) |
| editor-127 | One open comment, no agent: Send and “Send all open (1)” disabled | `/` → fix-login → `transport.addComment` → panel Comments | [dark](inventory/editor/comments-send-disabled-dark.webp) · [light](inventory/editor/comments-send-disabled-light.webp) |
| editor-128 | Agents running: “Send all open (1)” under the pointer, Send enabled | same → two terminals running `claude` + `title …` | [dark](inventory/editor/comments-send-enabled-hover-dark.webp) · [light](inventory/editor/comments-send-enabled-hover-light.webp) |
| editor-129 | “Send to agent” menu with two agents and their states | same → Send all open (1) | [dark](inventory/editor/comments-send-menu-dark.webp) · [light](inventory/editor/comments-send-menu-light.webp) |
| editor-130 | Header's Send to agent enabled (an agent, lines selected), under the pointer | `/` → fix-login → terminal `claude` → Diff → `src/auth/session.ts` → select lines 39–41 → hover Send to agent | [dark](inventory/editor/send-reference-enabled-hover-dark.webp) · [light](inventory/editor/send-reference-enabled-hover-light.webp) |

### A teammate's Hive

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-131 | A file as a Viewer: read-only text, no Save | `/?mock=guest` → Space “Default · alice@gpu-box” → web → main → Files → `README.md` | [dark](inventory/editor/guest-viewer-file-dark.webp) · [light](inventory/editor/guest-viewer-file-light.webp) |
| editor-132 | A table as a Viewer: “Read-only: a Viewer of this Hive edits nothing.” | same → `data/orders.csv` → scrolled to the end | [dark](inventory/editor/guest-viewer-table-note-dark.webp) · [light](inventory/editor/guest-viewer-table-note-light.webp) |
| editor-133 | The owner's comment as a Viewer sees it (no Edit, no Delete) | same → panel Comments | [dark](inventory/editor/guest-owner-comment-dark.webp) · [light](inventory/editor/guest-owner-comment-light.webp) |
| editor-134 | A file edited as a Collaborator: unsaved dot, Save | `/?mock=guest&role=collaborator` → Space “Default · alice@gpu-box” → web → main → Files → `README.md` → text replaced | [dark](inventory/editor/guest-collaborator-file-dark.webp) · [light](inventory/editor/guest-collaborator-file-light.webp) |
| editor-135 | A Collaborator's commit box: no “Push…” | same → panel Diff | [dark](inventory/editor/guest-collaborator-commit-box-dark.webp) · [light](inventory/editor/guest-collaborator-commit-box-light.webp) |

### Review worktrees

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-136 | “Review in a new worktree” dialog | `/` → right-click main (shop) → Review in a new worktree… | [dark](inventory/editor/review-create-dark.webp) · [light](inventory/editor/review-create-light.webp) |
| editor-137 | The review worktree in the tree, under its origin, marked “review” | same → Create review | [dark](inventory/editor/review-in-tree-dark.webp) · [light](inventory/editor/review-in-tree-light.webp) |
| editor-138 | “Bring changes back”: the commits, how they go in (merge commit) | same → right-click review-main → Bring changes back… | [dark](inventory/editor/review-bring-back-dark.webp) · [light](inventory/editor/review-bring-back-light.webp) |
| editor-139 | “Discard review” dialog (danger button) | same → Esc → right-click review-main → Discard review… | [dark](inventory/editor/review-discard-dark.webp) · [light](inventory/editor/review-discard-light.webp) |
| editor-140 | Bring back refused: “fix-login has uncommitted changes…” | `/` → right-click fix-login → Review in a new worktree… → Create review → Bring changes back… → Bring back | [dark](inventory/editor/review-bring-back-refused-dark.webp) · [light](inventory/editor/review-bring-back-refused-light.webp) |
| editor-141 | “Looking at the review's commits…”, Bring back disabled | same → the dialog's `plan` cleared in the store (`worktreeDialog`; the mock answers at once) | [dark](inventory/editor/review-bring-back-looking-dark.webp) · [light](inventory/editor/review-bring-back-looking-light.webp) |
| editor-142 | “Nothing to bring back” | same → reopened → the store's plan set to no commits | [dark](inventory/editor/review-bring-back-nothing-dark.webp) · [light](inventory/editor/review-bring-back-nothing-light.webp) |

### Commit and push

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-143 | Commit box: “0 of 2 staged”, empty message, Commit disabled, Push… | `/` → fix-login → panel Diff | [dark](inventory/editor/commit-box-empty-dark.webp) · [light](inventory/editor/commit-box-empty-light.webp) |
| editor-144 | One of two files staged (the box half-checked), a message of three lines, Commit enabled | same → stage `src/auth/session.ts` → type the message | [dark](inventory/editor/commit-box-ready-dark.webp) · [light](inventory/editor/commit-box-ready-light.webp) |
| editor-145 | Commit under the pointer | same → hover Commit | [dark](inventory/editor/commit-box-commit-hover-dark.webp) · [light](inventory/editor/commit-box-commit-hover-light.webp) |
| editor-146 | “Push…” with the focus ring | same → ⌥Tab from the message to Push… | [dark](inventory/editor/commit-box-push-focus-dark.webp) · [light](inventory/editor/commit-box-push-focus-light.webp) |
| editor-147 | Everything staged (the box checked) | same → the “staged” checkbox | [dark](inventory/editor/commit-box-all-staged-dark.webp) · [light](inventory/editor/commit-box-all-staged-light.webp) |
| editor-148 | “Commit?” dialog | same → Commit | [dark](inventory/editor/commit-confirm-dark.webp) · [light](inventory/editor/commit-confirm-light.webp) |
| editor-149 | After the commit: “0 of 0 staged” | same → Commit | [dark](inventory/editor/commit-box-nothing-left-dark.webp) · [light](inventory/editor/commit-box-nothing-left-light.webp) |
| editor-150 | git's refusal under the buttons | `/` → fix-login → panel Diff → `transport.commit(worktree, message)` with nothing staged (the button is disabled then) | [dark](inventory/editor/commit-box-error-dark.webp) · [light](inventory/editor/commit-box-error-light.webp) |
| editor-151 | The note of a jj repository's main worktree | same → the api project marked `jj: true` in the store → main (api) | [dark](inventory/editor/commit-box-jj-dark.webp) · [light](inventory/editor/commit-box-jj-light.webp) |
| editor-152 | “Push” dialog for a branch with no upstream: “…and make it its upstream?” | `/` → fix-login → panel Diff → Push… | [dark](inventory/editor/push-new-branch-dark.webp) · [light](inventory/editor/push-new-branch-light.webp) |
| editor-153 | “Looking for where … goes…”, Push disabled | same → the worktree's entry removed from the store's `pushTargets` (the mock answers at once) | [dark](inventory/editor/push-looking-dark.webp) · [light](inventory/editor/push-looking-light.webp) |
| editor-154 | A worktree on no branch: the error, Push disabled | same → the store's push target set with an `error` | [dark](inventory/editor/push-no-branch-dark.webp) · [light](inventory/editor/push-no-branch-light.webp) |
| editor-155 | “It has no commit to send.” | same → the store's push target set with `ahead: 0` | [dark](inventory/editor/push-nothing-to-send-dark.webp) · [light](inventory/editor/push-nothing-to-send-light.webp) |
| editor-156 | “1 commit to send.” | `/` → right-click main (shop) → Push… | [dark](inventory/editor/push-ahead-dark.webp) · [light](inventory/editor/push-ahead-light.webp) |
| editor-157 | A push the remote refused: git's output in the dialog | `/` → right-click refactor-auth → Push… → Push | [dark](inventory/editor/push-rejected-dark.webp) · [light](inventory/editor/push-rejected-light.webp) |

### Syntax colours

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| editor-158 | Fenced blocks of eight languages coloured inside the Markdown text (tsx, json, css, python, rust, bash, yaml, sql) | `/` → fix-login → panel Files → `README.md` → text replaced by the sample | [dark](inventory/editor/syntax-fences-text-dark.webp) · [light](inventory/editor/syntax-fences-text-light.webp) |
| editor-159 | The same blocks rendered | same → the eye | [dark](inventory/editor/syntax-fences-rendered-dark.webp) · [light](inventory/editor/syntax-fences-rendered-light.webp) |
| editor-160 | A file coloured by a plugin's grammar (`.dusk`) | `/` → fix-login → Files → New File… `schema.dusk` → type the sample | [dark](inventory/editor/syntax-plugin-grammar-dark.webp) · [light](inventory/editor/syntax-plugin-grammar-light.webp) |

### Not reachable on the mock

- A file still loading (the view's body empty until the service answers): the mock answers in the same tick, and the body draws nothing for it (`src/shell/RightPanel.tsx:1663`)
- “Committing…” and “Pushing…” on the buttons while git runs: the mock answers at once (`src/shell/CommitBox.tsx:77`, `src/shell/PushDialog.tsx:61`)
- The find bar over a diff: the read-only viewer has none (`src/viewer/editor.ts:300`, `createViewer`; the editable one adds `search` at `:458`), so ⌘F does nothing there
- An info toast (“Committed 4f2a9c1”): it is shown, but the harness's `animations: "disabled"` runs its fade-out to the end, so every picture of it is empty (`src/styles.css:4138`, `e2e/inventory/shots.ts`)
- Reached only by injecting the service's message or the store's state, and pictured that way (rows say so): server `starting` / `indexing` / `off` / `stopped` / `crashed`, `save_failed`, binary / too large / unreadable file, “Deleted on disk.”, a table with no rows / with sheets / cut short / unreadable, References searching / none / too many / error, the commit picker loading / error, Bring back looking / nothing, the commit box's git error and jj note, the push dialog looking / no branch / nothing to send

### Looks generic (for 33.2)

- Banner and status-line buttons (`.conflict-choice`: Reload / Keep mine / View diff, Allow / Not now, Restart / Show log, Install a server): small bordered boxes with no relation to the header's ghost buttons beside them (conflict-changed, code-status-ask, code-status-crashed)
- The find bar: two plain inputs, text buttons and ghost icons in a grey strip, as CodeMirror's panel ships (find-empty, find-replace)
- Hover, diagnostic and completion popups: stock CodeMirror tooltip boxes, each with its own padding and shadow (hover-info, diagnostics-hover-error, completion-docs)
- “Who wrote this line?” answer: a plain panel box with a button, and a line menu of a single item (line-author-probably, line-menu)
- “Server log” dialog: a stock dialog around a `pre` (code-status-log)
- Commit box: a default checkbox, a bare textarea with the browser's resize grip, two stock buttons (commit-box-empty, commit-box-ready)
- Push, Commit?, review dialogs: the same title / sentence / hint / two buttons template, told apart only by the words (push-new-branch, commit-confirm, review-create, review-bring-back)
- Comments view: cards of stacked small text with a row of four text buttons each; the comment field is a bare textarea with the resize grip (comments-groups, comment-input-empty, comments-editing)
- Rendered Markdown: GitHub's stylesheet in the app's colours (underlined h1, grey quote bar, bordered code) (markdown-preview)
- The table: a spreadsheet grid with default-looking header cells and a stock context menu (table-default, table-menu); its sheet tabs are plain text buttons (table-sheets-partial)
- Hints and notices (“No changes in this file.”, “Binary file not shown.”, “No rows.”, the table's notes): one small grey line each at the top-left of a blank view (notice-binary, table-no-rows, diff-no-changes)
- The commit picker and the outline: the command palette's list with nothing of their own (commit-picker, outline-symbols)

### Seen while capturing (for the area's pass)

- Disabled ghost buttons in the file header (Save, Comment, Edit, the Send to agent icon) are nearly invisible in both themes (text-header-changed, diff-deleted-file)
- A file with no text, and a PDF, opened from Files show “No changes in this file.” above “Binary file not shown.” / “File too large to show.” / the error / the PDF: two stacked hints, the first one beside the point (notice-binary, notice-too-large, notice-error, media-pdf-header, `src/shell/RightPanel.tsx:1656`)
- The external-editor error and a save error share one line (`.files-error`) that nothing dismisses; “Only the Hive app opens…” is drawn as an error (notice-external-editor, notice-save-failed)
- The editor's find bar gives no count and no “No results” (the table's does: table-find, table-find-no-results), and the diff has no find at all (find-no-results, find-matches)
- The occurrence count chip (“1 text match”, “400 occurrences”) sits over the top-right of the text, also under the conflict banner and beside a completion popup, where occurrences of the old word stay marked (conflict-changed, occurrences-server, completion-docs)
- The path of a file outside the worktree reads `usr/local/…/lib.es5.d.ts/`: the leading slash moves to the end (`direction: rtl` on `.file-view-bar .path`, `src/styles.css:1505`) (definition-external-file)
- References view: the error line is flush with the panel's edge, not with the rows; the definition's row has a line number and no text (references-long-truncated-error, definition-list)
- The “Who wrote this line?” answer covers the line it is about and the ones under it (line-author-editor, line-author-probably)
- Lines selected over added lines of the diff are hard to tell from the added-text highlight in the dark theme (diff-selection); in a new or deleted file every line carries both the line and the changed-text backgrounds (diff-added-file, diff-deleted-file)
- A renamed file's header shows R and the new path only, never the old one (diff-renamed-file)
- The mock's header counts do not match the text shown (`+42` over two lines, `−30` over two) (diff-added-file, diff-deleted-file): the mock's data, not the app's
- Rendered Markdown under “Changed on disk.” offers Reload and Keep mine but no View diff (markdown-preview-conflict against conflict-changed)
- A wide rendered table pushes its last column out of the view, where it wraps one word a line (markdown-preview-wide)
- The table's two notes run together on one line with no separator: “Showing 3 of more than 12,000 rows Read-only: not all of the file was read…” (table-sheets-partial, `src/viewer/TableView.tsx:405`)
- The edited cell's field is wider than its column and covers the next cells (table-cell-editing)
- A Viewer's text file says nowhere that it is read-only (the table does, in its note): only Save is missing (guest-viewer-file, guest-viewer-table-note, `src/shell/RightPanel.tsx:1629`)
- A Viewer sees an enabled Resolve on the owner's comment (guest-owner-comment, `src/viewer/review.tsx:243`)
- Dialogs open with the focus in three different places: the primary button (review-create), Cancel (commit-confirm, review-discard), the close button (push-new-branch, review-bring-back)
- “Commit?” confirms with a danger-coloured button, while the commit box's own Commit is the primary colour (commit-confirm, commit-box-ready)
- Push dialog: the hint line is indented further than the question above it, and “It has no commit to send.” leaves Push enabled (push-new-branch, push-nothing-to-send, `src/shell/PushDialog.tsx:44`)
- Hover on the collapsed “30 unchanged lines” row, on a comment's Delete and on Commit changes very little (diff-collapsed-hover, comments-edited-delete-hover, commit-box-commit-hover)
- In WebKit on a Mac, Tab alone reaches no button (only ⌥Tab does) and Tab inside the editor indents: from the text, the header's buttons are out of the keyboard's reach without the system's “keyboard navigation” setting (text-header-focus; for 33.9)

## The right panel's views (33.6)

Covers, in `src/shell/`, `RightPanel.tsx` (the panel, `PanelRail`, `FilesView`, `FileTree`, `Summary`, `BaseMenu`), `resize.tsx`, `SearchField`, `CommitBox`, `CommitPicker`, `ScriptsView`, `ReferencesView`, `PullsView`, `RunsView`, `SessionsView` (with `SessionMenu`), `PluginView`, `panelPlace.ts`, and `CommentsView` of `src/viewer/review.tsx`.
Spec: `e2e/inventory/panel.inv.ts`. The clock is stopped at 2026-12-19 15:00 UTC before the app loads; the pointer is parked on the title bar unless the row is a hover. A picture is the panel (`aside`) alone unless the row says otherwise; a part is clipped with 4–12 px around it. States the mock's data lacks are reached by a service message applied through `/src/reduce.ts` ("applied"), a value set in `/src/store.ts` ("the store's … set"), or a transport request that never answers ("held").

### The panel's frame and rail (`RightPanel`, `PanelRail`, `resize.tsx`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-1 | The panel with nothing selected: the rail and "Select a project or agent to see its files." (the panel only) | `/`, as it opens | [dark](inventory/panel/frame-nothing-selected-dark.webp) · [light](inventory/panel/frame-nothing-selected-light.webp) |
| panel-2 | The same, the whole window | `/` | [dark](inventory/panel/frame-window-dark.webp) · [light](inventory/panel/frame-window-light.webp) |
| panel-3 | A project selected, not a worktree: the panel shows its main worktree (Diff, "3 files changed") | `/`, click the project `api`, the rail's Diff | [dark](inventory/panel/frame-project-selected-dark.webp) · [light](inventory/panel/frame-project-selected-light.webp) |
| panel-4 | The rail's icons, Files selected; separators between the worktree, repository and history groups (the icons only) | `/`, select `fix-login`, the rail's Files | [dark](inventory/panel/rail-files-selected-dark.webp) · [light](inventory/panel/rail-files-selected-light.webp) |
| panel-5 | An icon under the pointer (the icons only) | hover Scripts | [dark](inventory/panel/rail-icon-hover-dark.webp) · [light](inventory/panel/rail-icon-hover-light.webp) |
| panel-6 | Keyboard focus ring on an icon, moved with ↓, which selects Diff as it goes (the icons only) | focus Files, ↓ | [dark](inventory/panel/rail-icon-focus-dark.webp) · [light](inventory/panel/rail-icon-focus-light.webp) |
| panel-7 | The view's bar: its title and × (the bar only) | Files of `fix-login` | [dark](inventory/panel/bar-default-dark.webp) · [light](inventory/panel/bar-default-light.webp) |
| panel-8 | The × under the pointer (the bar only) | hover the × | [dark](inventory/panel/bar-close-hover-dark.webp) · [light](inventory/panel/bar-close-hover-light.webp) |
| panel-9 | Keyboard focus ring on the × (the bar only) | ⌥Tab to the × | [dark](inventory/panel/bar-close-focus-dark.webp) · [light](inventory/panel/bar-close-focus-light.webp) |
| panel-10 | The view closed: the rail alone at the window's right edge | Files of `fix-login`, the bar's × | [dark](inventory/panel/frame-closed-window-dark.webp) · [light](inventory/panel/frame-closed-window-light.webp) |
| panel-11 | The rail of a closed view: no icon selected (the icons only) | same | [dark](inventory/panel/rail-closed-dark.webp) · [light](inventory/panel/rail-closed-light.webp) |
| panel-12 | A plugin's view after Hive's, in a group of its own (Containers selected; the icons only) | `/?views=on`, select `fix-login`, the rail's Containers | [dark](inventory/panel/rail-plugin-view-dark.webp) · [light](inventory/panel/rail-plugin-view-light.webp) |
| panel-13 | A folder project (no git): only Files and Sessions on the rail | `/`, Add project `/home/user/projects/notes`, click `notes` | [dark](inventory/panel/frame-folder-project-dark.webp) · [light](inventory/panel/frame-folder-project-light.webp) |
| panel-14 | The resize handle under the pointer (the bar and the handle) | Files of `fix-login`, hover the panel's left edge | [dark](inventory/panel/resize-handle-hover-dark.webp) · [light](inventory/panel/resize-handle-hover-light.webp) |
| panel-15 | Keyboard focus ring on the resize handle (the bar and the handle) | ⌥Tab to the handle | [dark](inventory/panel/resize-handle-focus-dark.webp) · [light](inventory/panel/resize-handle-focus-light.webp) |

### Files (`FilesView`, `FileTree`, `TreeRow`, `NameResults`, `ContentResults`, `SearchField`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-16 | `fix-login`'s tree, folders closed: a changed folder's counts and dot, the ignored entries dimmed | `/`, select `fix-login`, the rail's Files | [dark](inventory/panel/files-tree-closed-dark.webp) · [light](inventory/panel/files-tree-closed-light.webp) |
| panel-17 | `src` and `src/auth` open: the changed files' counts and status letters | click `src`, then `auth` | [dark](inventory/panel/files-tree-open-dark.webp) · [light](inventory/panel/files-tree-open-light.webp) |
| panel-18 | A row under the pointer (the rows only) | hover `README.md` | [dark](inventory/panel/files-row-hover-dark.webp) · [light](inventory/panel/files-row-hover-light.webp) |
| panel-19 | The tree focused from the keyboard, ↓ moving the active row (the rows only) | ⌥Tab into the tree, ↓ | [dark](inventory/panel/files-row-active-dark.webp) · [light](inventory/panel/files-row-active-light.webp) |
| panel-20 | The file open in the middle is the selected row (the rows only) | click `session.ts` | [dark](inventory/panel/files-row-selected-dark.webp) · [light](inventory/panel/files-row-selected-light.webp) |
| panel-21 | An ignored folder opened: `node_modules/react` and its files dimmed (the rows only) | open `node_modules`, then `react` | [dark](inventory/panel/files-ignored-open-dark.webp) · [light](inventory/panel/files-ignored-open-light.webp) |
| panel-22 | Modified, renamed and deleted (struck through) files; each folder in the colour of what it holds | select `refactor-auth`, Files, open `assets`, `src`, `auth`, `legacy`, `middleware` | [dark](inventory/panel/files-statuses-dark.webp) · [light](inventory/panel/files-statuses-light.webp) |
| panel-23 | A long folder (`src/icons`) scrolled, the scrollbar's thumb showing | select `main`, Files, open `src` and `icons`, scroll down, pointer over the list | [dark](inventory/panel/files-many-scrolled-dark.webp) · [light](inventory/panel/files-many-scrolled-light.webp) |
| panel-24 | A long file name and an eight-level path at the default width | `fix-login`, a terminal: `touch` the two paths; Files, open the eight folders | [dark](inventory/panel/files-long-names-dark.webp) · [light](inventory/panel/files-long-names-light.webp) |
| panel-25 | The same at 280 px | the store's `panelWidth` set to 280 | [dark](inventory/panel/files-long-names-narrow-dark.webp) · [light](inventory/panel/files-long-names-narrow-light.webp) |
| panel-26 | "Too many files: the list is cut short." (the view only) | a `files` message with `truncated: true` applied to the store | [dark](inventory/panel/files-truncated-dark.webp) · [light](inventory/panel/files-truncated-light.webp) |
| panel-27 | The search bar: "Find files" and the Names / Contents switch (the bar only) | Files of `fix-login` | [dark](inventory/panel/files-search-empty-dark.webp) · [light](inventory/panel/files-search-empty-light.webp) |
| panel-28 | The field focused (the bar only) | click the field | [dark](inventory/panel/files-search-focus-dark.webp) · [light](inventory/panel/files-search-focus-light.webp) |
| panel-29 | Text typed: the clear button (the bar only) | type `session` | [dark](inventory/panel/files-search-typed-dark.webp) · [light](inventory/panel/files-search-typed-light.webp) |
| panel-30 | The clear button under the pointer (the bar only) | hover it | [dark](inventory/panel/files-search-clear-hover-dark.webp) · [light](inventory/panel/files-search-clear-hover-light.webp) |
| panel-31 | "Contents" under the pointer (the bar only) | hover it | [dark](inventory/panel/files-search-switch-hover-dark.webp) · [light](inventory/panel/files-search-switch-hover-light.webp) |
| panel-32 | Keyboard focus ring on "Contents" (the bar only) | ⌥Tab to it | [dark](inventory/panel/files-search-switch-focus-dark.webp) · [light](inventory/panel/files-search-switch-focus-light.webp) |
| panel-33 | A search by name: each row's name, folder and status letter | type `s` | [dark](inventory/panel/files-names-results-dark.webp) · [light](inventory/panel/files-names-results-light.webp) |
| panel-34 | A result under the pointer (that row) | hover the second result | [dark](inventory/panel/files-names-row-hover-dark.webp) · [light](inventory/panel/files-names-row-hover-light.webp) |
| panel-35 | No match: "No file name holds …" (the view only) | type `nothing-like-this` | [dark](inventory/panel/files-names-none-dark.webp) · [light](inventory/panel/files-names-none-light.webp) |
| panel-36 | Over 500 matches, scrolled to the end: "Showing 500 of 620 files" (the view only) | a `files` message of 620 icons applied; type `icon`, scroll to the end | [dark](inventory/panel/files-names-limit-dark.webp) · [light](inventory/panel/files-names-limit-light.webp) |
| panel-37 | Contents mode, empty: "Search in files" (the bar only) | click Contents | [dark](inventory/panel/files-contents-empty-dark.webp) · [light](inventory/panel/files-contents-empty-light.webp) |
| panel-38 | The lines found, grouped by file, the text marked | type `value` | [dark](inventory/panel/files-contents-results-dark.webp) · [light](inventory/panel/files-contents-results-light.webp) |
| panel-39 | A line under the pointer (its file's group) | hover the first line | [dark](inventory/panel/files-contents-line-hover-dark.webp) · [light](inventory/panel/files-contents-line-hover-light.webp) |
| panel-40 | No match: "No file holds …" (the view only) | type `nothing-like-this` | [dark](inventory/panel/files-contents-none-dark.webp) · [light](inventory/panel/files-contents-none-light.webp) |
| panel-41 | The search tool's refusal (the view only) | a `search_results` message with an `error` applied | [dark](inventory/panel/files-contents-error-dark.webp) · [light](inventory/panel/files-contents-error-light.webp) |
| panel-42 | "Too many matches: only the first 6 show." (the view only) | a `search_results` message with `truncated: true` applied | [dark](inventory/panel/files-contents-truncated-dark.webp) · [light](inventory/panel/files-contents-truncated-light.webp) |
| panel-43 | "Searching…" while the service looks (the view only) | the transport's `searchFiles` held; Contents, type `value` | [dark](inventory/panel/files-contents-searching-dark.webp) · [light](inventory/panel/files-contents-searching-light.webp) |
| panel-44 | A file dragged onto a folder: the folder's row is the drop target (the tree) | press on `README.md`, move onto `docs`, pointer kept there | [dark](inventory/panel/files-drag-over-folder-dark.webp) · [light](inventory/panel/files-drag-over-folder-light.webp) |
| panel-45 | Dragged below the rows: the whole tree is the drop target (the tree) | move below the last row | [dark](inventory/panel/files-drag-over-root-dark.webp) · [light](inventory/panel/files-drag-over-root-light.webp) |

### Diff (`Summary`, `BaseMenu`, `CommitPicker`, `CommitBox`, `FileTree` with `changedOnly`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-46 | `fix-login`'s changes: "2 files changed", the base select, "Unseen only", "0 of 2 seen", the commit box, folders closed with their sums | `/`, select `fix-login`, the rail's Diff | [dark](inventory/panel/diff-closed-dark.webp) · [light](inventory/panel/diff-closed-light.webp) |
| panel-47 | Folders open: each file's staging box, counts, letter and eye | open `src`, then `auth` | [dark](inventory/panel/diff-open-dark.webp) · [light](inventory/panel/diff-open-light.webp) |
| panel-48 | A row under the pointer (the rows only) | hover `constants.ts` | [dark](inventory/panel/diff-row-hover-dark.webp) · [light](inventory/panel/diff-row-hover-light.webp) |
| panel-49 | The row's eye under the pointer (the rows only) | hover `constants.ts`'s eye | [dark](inventory/panel/diff-row-eye-hover-dark.webp) · [light](inventory/panel/diff-row-eye-hover-light.webp) |
| panel-50 | The tree focused from the keyboard, the active row (the rows only) | ⌥Tab into the tree, ↓ | [dark](inventory/panel/diff-row-active-dark.webp) · [light](inventory/panel/diff-row-active-light.webp) |
| panel-51 | One file staged, the other seen: "1 of 2 staged" with a mixed box, "1 of 2 seen" | tick `session.ts`'s box, click `constants.ts`'s eye | [dark](inventory/panel/diff-staged-seen-dark.webp) · [light](inventory/panel/diff-staged-seen-light.webp) |
| panel-52 | "Unseen only" under the pointer (its line only) | hover it | [dark](inventory/panel/diff-unseen-hover-dark.webp) · [light](inventory/panel/diff-unseen-hover-light.webp) |
| panel-53 | "Unseen only" pressed: the seen file hidden | click it | [dark](inventory/panel/diff-unseen-only-dark.webp) · [light](inventory/panel/diff-unseen-only-light.webp) |
| panel-54 | Nothing left unseen: "Every changed file is seen." | click `session.ts`'s eye | [dark](inventory/panel/diff-unseen-none-dark.webp) · [light](inventory/panel/diff-unseen-none-light.webp) |
| panel-55 | A message typed: Commit enabled (the commit box only) | both filters off again; type a message | [dark](inventory/panel/diff-commit-ready-dark.webp) · [light](inventory/panel/diff-commit-ready-light.webp) |
| panel-56 | Commit under the pointer (the commit box only) | hover Commit | [dark](inventory/panel/diff-commit-hover-dark.webp) · [light](inventory/panel/diff-commit-hover-light.webp) |
| panel-57 | Keyboard focus ring on "Push…" (the commit box only) | ⌥Tab to it | [dark](inventory/panel/diff-push-focus-dark.webp) · [light](inventory/panel/diff-push-focus-light.webp) |
| panel-58 | "Committing…" (the commit box only) | the store's `git` entry set to `busy: "commit"` | [dark](inventory/panel/diff-commit-busy-dark.webp) · [light](inventory/panel/diff-commit-busy-light.webp) |
| panel-59 | git's refusal under the box, a pre-commit hook's output (the commit box only) | a `git_failed` message applied | [dark](inventory/panel/diff-commit-error-dark.webp) · [light](inventory/panel/diff-commit-error-light.webp) |
| panel-60 | A file changed since it was seen (the dot before its eye) and one partly staged (an indeterminate box) | mark `session.ts` seen; a terminal: `write src/auth/session.ts edited`; a `changes` message with `constants.ts` partly staged | [dark](inventory/panel/diff-changed-since-seen-dark.webp) · [light](inventory/panel/diff-changed-since-seen-light.webp) |
| panel-61 | Modified, renamed and deleted files in the Diff tree | select `refactor-auth`, Diff, open `assets`, `src`, `auth`, `legacy`, `middleware` | [dark](inventory/panel/diff-statuses-dark.webp) · [light](inventory/panel/diff-statuses-light.webp) |
| panel-62 | An added file | select `feat-checkout`, Diff, open `src`, `checkout` | [dark](inventory/panel/diff-new-file-dark.webp) · [light](inventory/panel/diff-new-file-light.webp) |
| panel-63 | No changes: "No changes in this worktree." | select `main`, Diff | [dark](inventory/panel/diff-none-dark.webp) · [light](inventory/panel/diff-none-light.webp) |
| panel-64 | The "Compare with" select under the pointer (the summary line) | `refactor-auth`, Diff, hover the select | [dark](inventory/panel/diff-base-hover-dark.webp) · [light](inventory/panel/diff-base-hover-light.webp) |
| panel-65 | Keyboard focus ring on the select (the summary line) | ⌥Tab to it | [dark](inventory/panel/diff-base-focus-dark.webp) · [light](inventory/panel/diff-base-focus-light.webp) |
| panel-66 | The base menu open: HEAD, `main`, two agents' last turns, "A commit…" | click the select | [dark](inventory/panel/diff-base-menu-dark.webp) · [light](inventory/panel/diff-base-menu-light.webp) |
| panel-67 | An item under the pointer | hover "Since fix login redirect's last turn" | [dark](inventory/panel/diff-base-menu-hover-dark.webp) · [light](inventory/panel/diff-base-menu-hover-light.webp) |
| panel-68 | The longest label as the base, in the summary (the worktree's block) | pick it | [dark](inventory/panel/diff-base-turn-dark.webp) · [light](inventory/panel/diff-base-turn-light.webp) |
| panel-69 | "Compare with a commit": the filter and the commit list | the menu's "A commit…" | [dark](inventory/panel/diff-commit-picker-dark.webp) · [light](inventory/panel/diff-commit-picker-light.webp) |
| panel-70 | Filtered to one commit | type `depend` | [dark](inventory/panel/diff-commit-picker-filtered-dark.webp) · [light](inventory/panel/diff-commit-picker-filtered-light.webp) |
| panel-71 | No commit matches | type `no such commit` | [dark](inventory/panel/diff-commit-picker-none-dark.webp) · [light](inventory/panel/diff-commit-picker-none-light.webp) |
| panel-72 | A commit as the base: its short id in the select (the worktree's block) | filter `depend`, Enter | [dark](inventory/panel/diff-base-commit-dark.webp) · [light](inventory/panel/diff-base-commit-light.webp) |
| panel-73 | The base menu at 280 px | the store's `panelWidth` set to 280; click the select | [dark](inventory/panel/diff-base-menu-narrow-dark.webp) · [light](inventory/panel/diff-base-menu-narrow-light.webp) |
| panel-74 | A base that fell back to HEAD: the reason under the summary (the worktree's block) | `fix-login`; a `changes` message with `base: "head"` and a `base_error` | [dark](inventory/panel/diff-base-error-dark.webp) · [light](inventory/panel/diff-base-error-light.webp) |
| panel-75 | The branch's item disabled in the menu | click the select | [dark](inventory/panel/diff-base-menu-disabled-dark.webp) · [light](inventory/panel/diff-base-menu-disabled-light.webp) |
| panel-76 | git's refusal to list the changes | a `changes` message with no files and an `error` | [dark](inventory/panel/diff-error-dark.webp) · [light](inventory/panel/diff-error-light.webp) |
| panel-77 | A jj repository's main worktree: the note atop the commit box (the worktree's block) | the store's `shop` set `jj: true`; select `main`, Diff | [dark](inventory/panel/diff-jj-note-dark.webp) · [light](inventory/panel/diff-jj-note-light.webp) |

### Comments (`CommentsView` in `src/viewer/review.tsx`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-78 | No comments: the hint naming the shortcut | `/`, select `fix-login`, the rail's Comments | [dark](inventory/panel/comments-none-dark.webp) · [light](inventory/panel/comments-none-light.webp) |
| panel-79 | Four open comments, no agent to send them to | four comments added through the transport's `addComment`; Comments | [dark](inventory/panel/comments-open-dark.webp) · [light](inventory/panel/comments-open-light.webp) |
| panel-80 | Resolve under the pointer (the first comment) | hover Resolve | [dark](inventory/panel/comments-action-hover-dark.webp) · [light](inventory/panel/comments-action-hover-light.webp) |
| panel-81 | The `file:line` link under the pointer (the first comment) | hover it | [dark](inventory/panel/comments-where-hover-dark.webp) · [light](inventory/panel/comments-where-hover-light.webp) |
| panel-82 | Keyboard focus ring on Resolve (the first comment) | ⌥Tab to it | [dark](inventory/panel/comments-action-focus-dark.webp) · [light](inventory/panel/comments-action-focus-light.webp) |
| panel-83 | A comment being edited, its field focused (that comment) | the second comment's Edit | [dark](inventory/panel/comments-editing-dark.webp) · [light](inventory/panel/comments-editing-light.webp) |
| panel-84 | Open, Outdated and Resolved; one comment edited ("· edited") | Enter; the last one's Resolve; a terminal: `write src/auth/session.ts edited` | [dark](inventory/panel/comments-groups-dark.webp) · [light](inventory/panel/comments-groups-light.webp) |
| panel-85 | An agent in the worktree: "Send all open (1)" enabled (the bar) | a terminal running the fake `claude`, titled; one comment; Comments | [dark](inventory/panel/comments-send-enabled-dark.webp) · [light](inventory/panel/comments-send-enabled-light.webp) |
| panel-86 | "Send all open" under the pointer (the bar) | hover it | [dark](inventory/panel/comments-send-hover-dark.webp) · [light](inventory/panel/comments-send-hover-light.webp) |
| panel-87 | Two agents: a comment's Send opens "Send to agent" (the button and its menu) | a second `claude` terminal; click the comment's Send | [dark](inventory/panel/comments-send-menu-dark.webp) · [light](inventory/panel/comments-send-menu-light.webp) |

### Scripts (`ScriptsView`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-88 | The scripts by source (package.json, Taskfile, Makefile), the port block with Preview, the closing hint with its Settings link | `/`, select `fix-login`, the rail's Scripts | [dark](inventory/panel/scripts-list-dark.webp) · [light](inventory/panel/scripts-list-light.webp) |
| panel-89 | A script under the pointer (its group) | hover `dev` | [dark](inventory/panel/scripts-row-hover-dark.webp) · [light](inventory/panel/scripts-row-hover-light.webp) |
| panel-90 | Keyboard focus ring on a script (its group) | ⌥Tab to `dev` | [dark](inventory/panel/scripts-row-focus-dark.webp) · [light](inventory/panel/scripts-row-focus-light.webp) |
| panel-91 | Preview under the pointer (the ports line) | hover Preview | [dark](inventory/panel/scripts-ports-hover-dark.webp) · [light](inventory/panel/scripts-ports-hover-light.webp) |
| panel-92 | The Settings link under the pointer (the closing hint) | hover it | [dark](inventory/panel/scripts-link-hover-dark.webp) · [light](inventory/panel/scripts-link-hover-light.webp) |
| panel-93 | One started: the Running group on top | click `db:up` | [dark](inventory/panel/scripts-running-dark.webp) · [light](inventory/panel/scripts-running-light.webp) |
| panel-94 | Its Stop under the pointer (the Running group) | hover Stop | [dark](inventory/panel/scripts-running-stop-hover-dark.webp) · [light](inventory/panel/scripts-running-stop-hover-light.webp) |
| panel-95 | The project's own scripts, set in Settings, as their own group | Settings opened through the store's `openModal`; add `greet`; Esc; Scripts | [dark](inventory/panel/scripts-settings-group-dark.webp) · [light](inventory/panel/scripts-settings-group-light.webp) |
| panel-96 | No scripts: the hint and "Open Settings" | select `refactor-auth`, Scripts | [dark](inventory/panel/scripts-none-dark.webp) · [light](inventory/panel/scripts-none-light.webp) |
| panel-97 | "Loading…" | the transport's `listScripts` held; Scripts of `fix-login` | [dark](inventory/panel/scripts-loading-dark.webp) · [light](inventory/panel/scripts-loading-light.webp) |
| panel-98 | The dev server's preview: the port select and reload; the frame empty (nothing listens) | Preview | [dark](inventory/panel/scripts-preview-dark.webp) · [light](inventory/panel/scripts-preview-light.webp) |
| panel-99 | The port select open: the block's ten ports | click the select | [dark](inventory/panel/scripts-preview-ports-dark.webp) · [light](inventory/panel/scripts-preview-ports-light.webp) |

### References (`ReferencesView`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-100 | Nothing asked yet: the hint naming the shortcut | `/`, select `fix-login`, the rail's References | [dark](inventory/panel/references-hint-dark.webp) · [light](inventory/panel/references-hint-light.webp) |
| panel-101 | "Searching…" under the title (the view only) | the store's `references` set with `files: null` | [dark](inventory/panel/references-searching-dark.webp) · [light](inventory/panel/references-searching-light.webp) |
| panel-102 | "None found." (the view only) | set with `files: []` | [dark](inventory/panel/references-none-dark.webp) · [light](inventory/panel/references-none-light.webp) |
| panel-103 | The language server's error (the view only) | set with an `error` | [dark](inventory/panel/references-error-dark.webp) · [light](inventory/panel/references-error-light.webp) |
| panel-104 | Definitions in three files: an external one, a long path, "Too many: only the first 5 show." | set | [dark](inventory/panel/references-definitions-dark.webp) · [light](inventory/panel/references-definitions-light.webp) |
| panel-105 | A line under the pointer (its file's group) | hover the first line | [dark](inventory/panel/references-line-hover-dark.webp) · [light](inventory/panel/references-line-hover-light.webp) |
| panel-106 | Text matches, before a language server is allowed | Files, open `src/auth/login.ts`, caret on `value`, ⇧F12 | [dark](inventory/panel/references-text-dark.webp) · [light](inventory/panel/references-text-light.webp) |
| panel-107 | A language server's references: the title and the first files | the file's "Allow", ⇧F12 again | [dark](inventory/panel/references-server-dark.webp) · [light](inventory/panel/references-server-light.webp) |

### Pull requests (`PullsView`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-108 | The list: the bar (the repository's link, "Updated", Refresh), Yours and Review requested, `fix-login`'s own marked | `/`, select `fix-login`, the rail's PRs | [dark](inventory/panel/pulls-list-dark.webp) · [light](inventory/panel/pulls-list-light.webp) |
| panel-109 | A row under the pointer (Yours) | hover the second row | [dark](inventory/panel/pulls-row-hover-dark.webp) · [light](inventory/panel/pulls-row-hover-light.webp) |
| panel-110 | Keyboard focus ring on a row (Yours) | ⌥Tab to it | [dark](inventory/panel/pulls-row-focus-dark.webp) · [light](inventory/panel/pulls-row-focus-light.webp) |
| panel-111 | The repository's link under the pointer (the bar) | hover `user/shop` | [dark](inventory/panel/pulls-bar-link-hover-dark.webp) · [light](inventory/panel/pulls-bar-link-hover-light.webp) |
| panel-112 | Refresh under the pointer (the bar) | hover it | [dark](inventory/panel/pulls-bar-refresh-hover-dark.webp) · [light](inventory/panel/pulls-bar-refresh-hover-light.webp) |
| panel-113 | A worktree with no pull request: "Create pull request from feat-checkout" | select `feat-checkout` | [dark](inventory/panel/pulls-list-create-dark.webp) · [light](inventory/panel/pulls-list-create-light.webp) |
| panel-114 | That button under the pointer | hover it | [dark](inventory/panel/pulls-create-hover-dark.webp) · [light](inventory/panel/pulls-create-hover-light.webp) |
| panel-115 | Every state and mark: open, draft, merged, closed; checks passing, failing, running, skipped; reviews; a long title cut to one line | a `pulls` message of six made-up pull requests applied | [dark](inventory/panel/pulls-states-dark.webp) · [light](inventory/panel/pulls-states-light.webp) |
| panel-116 | "None" in both groups | a `pulls` message with both lists empty | [dark](inventory/panel/pulls-none-dark.webp) · [light](inventory/panel/pulls-none-light.webp) |
| panel-117 | GitHub's rate limit, said over the list (the view only) | a `pulls` message with an `error` | [dark](inventory/panel/pulls-list-error-dark.webp) · [light](inventory/panel/pulls-list-error-light.webp) |
| panel-118 | A repository that is not on GitHub | select `refactor-auth`, PRs | [dark](inventory/panel/pulls-no-repository-dark.webp) · [light](inventory/panel/pulls-no-repository-light.webp) |
| panel-119 | "Loading…" | the transport's `listPulls` held, the store's `pulls` emptied; PRs of `fix-login` | [dark](inventory/panel/pulls-loading-dark.webp) · [light](inventory/panel/pulls-loading-light.webp) |
| panel-120 | One's details: title, meta, actions (Open on GitHub, Show its worktree, merge method and Merge, Close), description, Checks, Files, Reviews and comments | click "Fix the login redirect" (pictures from outside the page blocked) | [dark](inventory/panel/pull-open-dark.webp) · [light](inventory/panel/pull-open-light.webp) |
| panel-121 | "← Pull requests" under the pointer (the bar) | hover it | [dark](inventory/panel/pull-back-hover-dark.webp) · [light](inventory/panel/pull-back-hover-light.webp) |
| panel-122 | Merge under the pointer (the actions) | hover it | [dark](inventory/panel/pull-merge-hover-dark.webp) · [light](inventory/panel/pull-merge-hover-light.webp) |
| panel-123 | Close (danger) under the pointer (the actions) | hover it | [dark](inventory/panel/pull-close-hover-dark.webp) · [light](inventory/panel/pull-close-hover-light.webp) |
| panel-124 | Keyboard focus ring on Close (the actions) | ⌥Tab to it | [dark](inventory/panel/pull-close-focus-dark.webp) · [light](inventory/panel/pull-close-focus-light.webp) |
| panel-125 | The merge method select open (the actions and the list) | click it | [dark](inventory/panel/pull-merge-methods-dark.webp) · [light](inventory/panel/pull-merge-methods-light.webp) |
| panel-126 | A check's link under the pointer (Checks) | hover `test` | [dark](inventory/panel/pull-check-hover-dark.webp) · [light](inventory/panel/pull-check-hover-light.webp) |
| panel-127 | A draft: "Check out in a new worktree" and "Ready for review" | back, "New checkout flow" | [dark](inventory/panel/pull-draft-dark.webp) · [light](inventory/panel/pull-draft-light.webp) |
| panel-128 | Merged: Open on GitHub only | back, "Bump dependencies" | [dark](inventory/panel/pull-merged-dark.webp) · [light](inventory/panel/pull-merged-light.webp) |
| panel-129 | One asking for this account's review, GitHub's refusal of its merge under the actions | back, "Rate limit the API", Merge, confirm | [dark](inventory/panel/pull-review-refused-dark.webp) · [light](inventory/panel/pull-review-refused-light.webp) |
| panel-130 | The same scrolled to its end, the scrollbar showing | scroll down, pointer over it | [dark](inventory/panel/pull-scrolled-dark.webp) · [light](inventory/panel/pull-scrolled-light.webp) |
| panel-131 | Conflicts with the base, changes requested, no description, and "None" under Checks, Files and Reviews | "New checkout flow"; a `pull` message with those applied | [dark](inventory/panel/pull-conflicts-empty-dark.webp) · [light](inventory/panel/pull-conflicts-empty-light.webp) |
| panel-132 | Closed: its state label, no Merge or Close | a `pull` message with `state: "closed"` | [dark](inventory/panel/pull-closed-dark.webp) · [light](inventory/panel/pull-closed-light.webp) |
| panel-133 | An action sent and not answered: the buttons and the merge select disabled (the actions) | the store's `pullBusy` set | [dark](inventory/panel/pull-busy-dark.webp) · [light](inventory/panel/pull-busy-light.webp) |
| panel-134 | "Loading #5…" (the view only) | the transport's `openPull` held; back, "Bump dependencies" | [dark](inventory/panel/pull-loading-dark.webp) · [light](inventory/panel/pull-loading-light.webp) |
| panel-135 | Not found (the view only) | a `pull` message with an `error` | [dark](inventory/panel/pull-error-dark.webp) · [light](inventory/panel/pull-error-light.webp) |

### Actions (`RunsView`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-136 | The runs of `fix-login`'s branch: the bar (branch select, "Updated", Refresh, Run workflow), one failing run | `/`, select `fix-login`, the rail's Actions | [dark](inventory/panel/runs-branch-dark.webp) · [light](inventory/panel/runs-branch-light.webp) |
| panel-137 | The branch select open: the worktrees' branches, "All branches" | click it | [dark](inventory/panel/runs-branch-menu-dark.webp) · [light](inventory/panel/runs-branch-menu-light.webp) |
| panel-138 | All branches: every mark (running, failing, passing, skipped) and each run's branch | pick "All branches" | [dark](inventory/panel/runs-all-dark.webp) · [light](inventory/panel/runs-all-light.webp) |
| panel-139 | A run under the pointer (the list) | hover the second run | [dark](inventory/panel/runs-row-hover-dark.webp) · [light](inventory/panel/runs-row-hover-light.webp) |
| panel-140 | Run workflow under the pointer (the bar) | hover it | [dark](inventory/panel/runs-bar-run-hover-dark.webp) · [light](inventory/panel/runs-bar-run-hover-light.webp) |
| panel-141 | Keyboard focus ring on Run workflow (the bar) | ⌥Tab to it | [dark](inventory/panel/runs-bar-run-focus-dark.webp) · [light](inventory/panel/runs-bar-run-focus-light.webp) |
| panel-142 | "No runs" | a `runs` message with none applied | [dark](inventory/panel/runs-none-dark.webp) · [light](inventory/panel/runs-none-light.webp) |
| panel-143 | `gh`'s refusal (the view only) | a `runs` message with an `error` | [dark](inventory/panel/runs-error-dark.webp) · [light](inventory/panel/runs-error-light.webp) |
| panel-144 | "Loading…" | the transport's `listRuns` held, the store's `runs` emptied; select `refactor-auth` | [dark](inventory/panel/runs-loading-dark.webp) · [light](inventory/panel/runs-loading-light.webp) |
| panel-145 | A repository that is not on GitHub | select `refactor-auth`, Actions | [dark](inventory/panel/runs-no-repository-dark.webp) · [light](inventory/panel/runs-no-repository-light.webp) |
| panel-146 | A failed run: title, meta, Open on GitHub, Re-run failed jobs, Re-run all jobs, Jobs (2) with the failed one open | click the run | [dark](inventory/panel/run-failed-dark.webp) · [light](inventory/panel/run-failed-light.webp) |
| panel-147 | A job's summary under the pointer (the jobs) | hover the first job | [dark](inventory/panel/run-job-hover-dark.webp) · [light](inventory/panel/run-job-hover-light.webp) |
| panel-148 | Keyboard focus ring on a job's summary (the jobs) | ⌥Tab to it | [dark](inventory/panel/run-job-focus-dark.webp) · [light](inventory/panel/run-job-focus-light.webp) |
| panel-149 | The passed job opened by hand: its steps (the jobs) | click it | [dark](inventory/panel/run-job-opened-dark.webp) · [light](inventory/panel/run-job-opened-light.webp) |
| panel-150 | "Show the end of its log" under the pointer | hover it | [dark](inventory/panel/run-log-button-hover-dark.webp) · [light](inventory/panel/run-log-button-hover-light.webp) |
| panel-151 | The log's tail, scrolled to its end, with Hide and Copy | click it | [dark](inventory/panel/run-log-dark.webp) · [light](inventory/panel/run-log-light.webp) |
| panel-152 | "Loading the log…" (the jobs) | a `job_log` message with `log: null` | [dark](inventory/panel/run-log-loading-dark.webp) · [light](inventory/panel/run-log-loading-light.webp) |
| panel-153 | The log refused (the jobs) | a `job_log` message with an `error` | [dark](inventory/panel/run-log-error-dark.webp) · [light](inventory/panel/run-log-error-light.webp) |
| panel-154 | A re-run refused, said under the actions (the view only) | a `run_failed` message applied | [dark](inventory/panel/run-action-error-dark.webp) · [light](inventory/panel/run-action-error-light.webp) |
| panel-155 | A run in progress: Cancel, the running job open | All branches, "New checkout flow" | [dark](inventory/panel/run-running-dark.webp) · [light](inventory/panel/run-running-light.webp) |
| panel-156 | A passed run | back, "Bump dependencies" | [dark](inventory/panel/run-passed-dark.webp) · [light](inventory/panel/run-passed-light.webp) |
| panel-157 | A cancelled run | back, "v0.3.0" | [dark](inventory/panel/run-cancelled-dark.webp) · [light](inventory/panel/run-cancelled-light.webp) |
| panel-158 | Its action sent and not answered: the buttons disabled (the actions) | the store's `runBusy` set | [dark](inventory/panel/run-busy-dark.webp) · [light](inventory/panel/run-busy-light.webp) |
| panel-159 | "Loading the run…" (the view only) | the transport's `openRun` held; back, "Bump dependencies" | [dark](inventory/panel/run-loading-dark.webp) · [light](inventory/panel/run-loading-light.webp) |
| panel-160 | Not found (the view only) | a `run` message with an `error` | [dark](inventory/panel/run-error-dark.webp) · [light](inventory/panel/run-error-light.webp) |

### Sessions (`SessionsView`, `SessionMenu`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-161 | `main`'s sessions: the search, "2 shown", Refresh; each row's state, title, last message and numbers | `/`, select `main`, the rail's Sessions | [dark](inventory/panel/sessions-list-dark.webp) · [light](inventory/panel/sessions-list-light.webp) |
| panel-162 | A row under the pointer: its ⋯ shows (the row) | hover the first row | [dark](inventory/panel/sessions-row-hover-dark.webp) · [light](inventory/panel/sessions-row-hover-light.webp) |
| panel-163 | ⋯ under the pointer (the row) | hover ⋯ | [dark](inventory/panel/sessions-more-hover-dark.webp) · [light](inventory/panel/sessions-more-hover-light.webp) |
| panel-164 | Keyboard focus ring on the row (the row) | ⌥Tab to it | [dark](inventory/panel/sessions-row-focus-dark.webp) · [light](inventory/panel/sessions-row-focus-light.webp) |
| panel-165 | Keyboard focus ring on ⋯ (the row) | ⌥Tab to ⋯ | [dark](inventory/panel/sessions-more-focus-dark.webp) · [light](inventory/panel/sessions-more-focus-light.webp) |
| panel-166 | The session's menu (the row and the menu) | click ⋯ | [dark](inventory/panel/sessions-menu-dark.webp) · [light](inventory/panel/sessions-menu-light.webp) |
| panel-167 | A search with one match | type `checkout` | [dark](inventory/panel/sessions-search-dark.webp) · [light](inventory/panel/sessions-search-light.webp) |
| panel-168 | No match: "No Claude sessions in this worktree." | type `nothing-like-this` | [dark](inventory/panel/sessions-search-none-dark.webp) · [light](inventory/panel/sessions-search-none-light.webp) |
| panel-169 | Refresh under the pointer (the bar) | hover it | [dark](inventory/panel/sessions-bar-refresh-hover-dark.webp) · [light](inventory/panel/sessions-bar-refresh-hover-light.webp) |
| panel-170 | None in this worktree | select `feat-checkout`, Sessions | [dark](inventory/panel/sessions-none-dark.webp) · [light](inventory/panel/sessions-none-light.webp) |
| panel-171 | "Loading…" | the transport's `listSessions` held, the store's `sessions` emptied | [dark](inventory/panel/sessions-loading-dark.webp) · [light](inventory/panel/sessions-loading-light.webp) |
| panel-172 | A session running outside Hive, with "5 files" | select `fix-login`, Sessions | [dark](inventory/panel/sessions-running-outside-dark.webp) · [light](inventory/panel/sessions-running-outside-light.webp) |
| panel-173 | "5 files" under the pointer (the row) | hover it | [dark](inventory/panel/sessions-files-toggle-hover-dark.webp) · [light](inventory/panel/sessions-files-toggle-hover-light.webp) |
| panel-174 | Its files changed: name, folder cut in the middle, numbers | click it | [dark](inventory/panel/sessions-files-dark.webp) · [light](inventory/panel/sessions-files-light.webp) |
| panel-175 | A file under the pointer (the list) | hover the second file | [dark](inventory/panel/sessions-file-hover-dark.webp) · [light](inventory/panel/sessions-file-hover-light.webp) |
| panel-176 | The same at 280 px | the store's `panelWidth` set to 280 | [dark](inventory/panel/sessions-files-narrow-dark.webp) · [light](inventory/panel/sessions-files-narrow-light.webp) |
| panel-177 | A session live in a Hive terminal, working (the row) | a terminal in `main`; `agent_detected` and `agent_state` messages applied | [dark](inventory/panel/sessions-live-dark.webp) · [light](inventory/panel/sessions-live-light.webp) |
| panel-178 | Its menu: "Show Its Terminal" (the row and the menu) | click ⋯ | [dark](inventory/panel/sessions-menu-live-dark.webp) · [light](inventory/panel/sessions-menu-live-light.webp) |
| panel-179 | Every state's icon; each row names its Claude account | a second account set in the store's settings; a `sessions` message of eleven made-up rows | [dark](inventory/panel/sessions-states-dark.webp) · [light](inventory/panel/sessions-states-light.webp) |
| panel-180 | The end of that list: the other account's, a long title and last message, an untitled one with 0 messages | scroll to the end | [dark](inventory/panel/sessions-states-end-dark.webp) · [light](inventory/panel/sessions-states-end-light.webp) |
| panel-181 | "Continue in" open with the other account (the menu and its submenu) | the fifth row's ⋯, "Continue in" | [dark](inventory/panel/sessions-menu-accounts-dark.webp) · [light](inventory/panel/sessions-menu-accounts-light.webp) |
| panel-182 | 240 sessions, the service's refusal over them, "240 shown" (the bar and the first rows) | a `sessions` message of 240 with `truncated` and an `error` | [dark](inventory/panel/sessions-many-error-dark.webp) · [light](inventory/panel/sessions-many-error-light.webp) |
| panel-183 | The list's end: "Older sessions are not listed." | scroll to the end | [dark](inventory/panel/sessions-many-end-dark.webp) · [light](inventory/panel/sessions-many-end-light.webp) |
| panel-184 | "Who wrote this line?" names a session: its row marked, the edit's line, its files open | Diff of `fix-login`, `session.ts`, Edit, right click line 40, "Who wrote this line?" | [dark](inventory/panel/sessions-focused-dark.webp) · [light](inventory/panel/sessions-focused-light.webp) |
| panel-185 | The same while another worktree shows: "From fix-login" on top | select `feat-checkout`; the store's `sessionFocus` set again | [dark](inventory/panel/sessions-focused-from-dark.webp) · [light](inventory/panel/sessions-focused-from-light.webp) |
| panel-186 | A deleted session's record: its name only | the focus's edit set `deleted: true` | [dark](inventory/panel/sessions-focused-deleted-dark.webp) · [light](inventory/panel/sessions-focused-deleted-light.webp) |

### A plugin's view (`PluginView`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-187 | Containers: every kind of node (sections, rows with state dots, badges and buttons, a table, text, Markdown, buttons, progress, empty) | `/?views=on`, select `fix-login`, the rail's Containers (the indeterminate bar hidden) | [dark](inventory/panel/plugin-view-dark.webp) · [light](inventory/panel/plugin-view-light.webp) |
| panel-188 | A row's button under the pointer (the list) | hover "Stop" of `web` | [dark](inventory/panel/plugin-row-hover-dark.webp) · [light](inventory/panel/plugin-row-hover-light.webp) |
| panel-189 | Keyboard focus ring on it (the list) | ⌥Tab to it | [dark](inventory/panel/plugin-row-focus-dark.webp) · [light](inventory/panel/plugin-row-focus-light.webp) |
| panel-190 | A danger button under the pointer (the view) | hover "Remove stopped" | [dark](inventory/panel/plugin-buttons-hover-dark.webp) · [light](inventory/panel/plugin-buttons-hover-light.webp) |
| panel-191 | An action's message, then a failed one's error on top | "Pull images"; "Remove stopped", confirm | [dark](inventory/panel/plugin-action-error-dark.webp) · [light](inventory/panel/plugin-action-error-light.webp) |
| panel-192 | The same at 280 px | the store's `panelWidth` set to 280 | [dark](inventory/panel/plugin-view-narrow-dark.webp) · [light](inventory/panel/plugin-view-narrow-light.webp) |
| panel-193 | "Loading…" | the transport's `showPluginViews` held; Containers | [dark](inventory/panel/plugin-loading-dark.webp) · [light](inventory/panel/plugin-loading-light.webp) |
| panel-194 | The plugin's own error: its render took too long | a `plugin_view` message with an `error` applied | [dark](inventory/panel/plugin-error-dark.webp) · [light](inventory/panel/plugin-error-light.webp) |

### On a remote host and in a joined Hive

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-195 | A remote host's worktree: Files | `/?mock=remote`, the space `Default · gpu-box`, select `train-run`, Files | [dark](inventory/panel/remote-files-dark.webp) · [light](inventory/panel/remote-files-light.webp) |
| panel-196 | Its Scripts: no Preview (the dev server is on the host) | the rail's Scripts | [dark](inventory/panel/remote-scripts-dark.webp) · [light](inventory/panel/remote-scripts-light.webp) |
| panel-197 | Its Sessions | the rail's Sessions | [dark](inventory/panel/remote-sessions-dark.webp) · [light](inventory/panel/remote-sessions-light.webp) |
| panel-198 | A Viewer of a joined Hive: Files | `/?mock=guest`, the space `Default · alice@gpu-box`, select `main`, Files | [dark](inventory/panel/viewer-files-dark.webp) · [light](inventory/panel/viewer-files-light.webp) |
| panel-199 | Its Diff: no commit box, no staging boxes | the rail's Diff | [dark](inventory/panel/viewer-diff-dark.webp) · [light](inventory/panel/viewer-diff-light.webp) |
| panel-200 | Its Comments: the owner's comment, read only | the rail's Comments | [dark](inventory/panel/viewer-comments-dark.webp) · [light](inventory/panel/viewer-comments-light.webp) |
| panel-201 | Its Scripts: "A Viewer of this Hive runs no scripts." | the rail's Scripts | [dark](inventory/panel/viewer-scripts-dark.webp) · [light](inventory/panel/viewer-scripts-light.webp) |
| panel-202 | A Collaborator's Diff: the commit box without "Push…" | `/?mock=guest&role=collaborator`, the same space, `main`, Diff | [dark](inventory/panel/collaborator-diff-dark.webp) · [light](inventory/panel/collaborator-diff-light.webp) |

### Every view at 280 px and 640 px

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| panel-203 | The window with the panel at its narrowest, 280 px | `/`, select `fix-login`, one comment added, the store's `panelWidth` set to 280 | [dark](inventory/panel/narrow-window-dark.webp) · [light](inventory/panel/narrow-window-light.webp) |
| panel-204 | Files at 280 px, `src/auth` open | the rail's Files, open `src`, `auth` | [dark](inventory/panel/narrow-files-dark.webp) · [light](inventory/panel/narrow-files-light.webp) |
| panel-205 | A search by name at 280 px | type `s` | [dark](inventory/panel/narrow-files-search-dark.webp) · [light](inventory/panel/narrow-files-search-light.webp) |
| panel-206 | Diff at 280 px | the rail's Diff, open `src`, `auth` | [dark](inventory/panel/narrow-diff-dark.webp) · [light](inventory/panel/narrow-diff-light.webp) |
| panel-207 | Comments at 280 px | the rail's Comments | [dark](inventory/panel/narrow-comments-dark.webp) · [light](inventory/panel/narrow-comments-light.webp) |
| panel-208 | Scripts at 280 px | the rail's Scripts | [dark](inventory/panel/narrow-scripts-dark.webp) · [light](inventory/panel/narrow-scripts-light.webp) |
| panel-209 | References at 280 px, a long symbol and path | the rail's References; the store's `references` set | [dark](inventory/panel/narrow-references-dark.webp) · [light](inventory/panel/narrow-references-light.webp) |
| panel-210 | Pull requests at 280 px | the rail's PRs | [dark](inventory/panel/narrow-pulls-dark.webp) · [light](inventory/panel/narrow-pulls-light.webp) |
| panel-211 | A pull request's details at 280 px | click "Fix the login redirect" | [dark](inventory/panel/narrow-pull-dark.webp) · [light](inventory/panel/narrow-pull-light.webp) |
| panel-212 | Actions at 280 px | the rail's Actions | [dark](inventory/panel/narrow-runs-dark.webp) · [light](inventory/panel/narrow-runs-light.webp) |
| panel-213 | A failed run with its log at 280 px | click the run, "Show the end of its log" | [dark](inventory/panel/narrow-run-dark.webp) · [light](inventory/panel/narrow-run-light.webp) |
| panel-214 | Sessions at 280 px | the rail's Sessions | [dark](inventory/panel/narrow-sessions-dark.webp) · [light](inventory/panel/narrow-sessions-light.webp) |
| panel-215 | The window with the panel at its widest, 640 px | as `narrow-window`, at 640 | [dark](inventory/panel/wide-window-dark.webp) · [light](inventory/panel/wide-window-light.webp) |
| panel-216 | Files at 640 px | as `narrow-files` | [dark](inventory/panel/wide-files-dark.webp) · [light](inventory/panel/wide-files-light.webp) |
| panel-217 | Diff at 640 px | as `narrow-diff` | [dark](inventory/panel/wide-diff-dark.webp) · [light](inventory/panel/wide-diff-light.webp) |
| panel-218 | A pull request's details at 640 px | as `narrow-pull` | [dark](inventory/panel/wide-pull-dark.webp) · [light](inventory/panel/wide-pull-light.webp) |
| panel-219 | A failed run with its log at 640 px | as `narrow-run` | [dark](inventory/panel/wide-run-dark.webp) · [light](inventory/panel/wide-run-light.webp) |
| panel-220 | Sessions at 640 px | as `narrow-sessions` | [dark](inventory/panel/wide-sessions-dark.webp) · [light](inventory/panel/wide-sessions-light.webp) |

### Not reachable on the mock

Each comes from data the mock never sends; a message applied to the store, as the rows above do, would reach most of them.

- A worktree on no branch: "Push…" disabled with "This worktree is on no branch", and no branch item in the base menu: every git worktree of the mock has a branch (`src/shell/CommitBox.tsx:83`, `src/shell/RightPanel.tsx:849`).
- The Files tree before the service's listing arrives, which shows the changed files only: the mock lists at once (`src/shell/RightPanel.tsx:978`).
- A session's "Files changed" while asked ("Loading…") and cut short ("More files are not listed."): the mock answers at once and never truncates (`src/shell/SessionsView.tsx:358`, `src/shell/SessionsView.tsx:401`; `src/transport/mock.ts:2572`).
- A pull request's check that is not an Actions job (a link to elsewhere) or has no link at all: the mock's only check is a linked Actions job (`src/shell/PullsView.tsx:353`, `src/shell/PullsView.tsx:367`; `src/transport/mockPulls.ts:84`).
- An open pull request in a repository that allows no merge method: no select and no Merge (`src/shell/PullsView.tsx:323`); the mock's repository allows two.
- A run with no jobs ("None" under Jobs) and a run with no link to GitHub (`src/shell/RunsView.tsx:266`, `src/shell/RunsView.tsx:226`).
- The dev server's page in the preview: nothing listens on the mock's ports, so the frame stays empty (`src/shell/ScriptsView.tsx:216`).
- A plugin view whose content is a status item's: the service never sends it so (`src/shell/PluginView.tsx:195`).

Not pictured at all:

- A teammate's PRs, Actions and Sessions in a joined Hive: no "Create pull request", no checkout, Ready, Merge or Close, no Run workflow or re-run, and a session menu that only copies (`src/shell/PullsView.tsx:170`, `src/shell/PullsView.tsx:218`, `src/shell/RunsView.tsx:103`, `src/shell/RunsView.tsx:232`, `src/shell/SessionsView.tsx:469`). The spec pictures only Files, Diff, Comments and Scripts of a Viewer, and the Diff of a Collaborator.
- "Continue in" disabled while a session runs (`src/shell/SessionsView.tsx:426`): reachable with a second account and a running session's menu, not taken.
- A view whose rail icon the layout hides, opened by a command, and a rail with every icon hidden (`src/shell/RightPanel.tsx:579`): the layout is the `settings` area's.
- A folder just made from the file menu, empty in the tree (`src/shell/RightPanel.tsx:972`), and the row a rename or move makes active (`src/shell/RightPanel.tsx:1029`): the file menu is the `editor` area's.
- Tooltips (the rail's names, the status letters' and eyes' meanings, a PR's `branch → base`): native `title`s, drawn outside the page.
- A folder opening after 600 ms of a drag over it is pictured only once open (`files-drag-over-folder`); the opening itself is a timer, not a state.

### Looks generic (for 33.2)

- The rail (`src/shell/RightPanel.tsx:456`): a strip of 14 px outline icons, hairline separators and a 2 px accent edge on the selected one: the activity bar of every editor. Picture `rail-files-selected`.
- The view's bar (`src/shell/RightPanel.tsx:515`): a title and a ×, then the worktree's name with a branch icon: a stock panel header, the same for every view. Picture `bar-default`.
- The files tree (`src/shell/RightPanel.tsx:1212`): chevrons, a third-party icon set drawn in one colour, names, counts and a status letter at the right edge, no indent guides: the stock explorer with git decorations. Pictures `files-tree-open`, `files-statuses`.
- The search bar: a field with a magnifier over a Names / Contents segmented control stretched to the panel's width (586 px of two grey tabs at 640 px). Pictures `files-search-empty`, `wide-files`.
- Search results: a grey pill with each file's count and the match on a brown background: the stock find-in-files list. Pictures `files-contents-results`, `references-definitions`.
- Empty and loading states: one line of small grey text at the top left ("No changes in this worktree.", "None", "No runs", "Loading…"), no mark and, except for Scripts, no way on. Pictures `diff-none`, `pulls-none`, `runs-none`, `sessions-none`, `scripts-loading`, `plugin-loading`.
- The commit box (`src/shell/CommitBox.tsx`): a checkbox with a count, a plain textarea with the WebView's resize grip, a filled and a grey button: a stock form. Picture `diff-open`.
- The staging boxes and the eye buttons of the Diff rows: plain checkboxes and outline eyes at the row's ends. Picture `diff-staged-seen`.
- Group headings: small grey uppercase labels with a count ("OPEN (4)", "PACKAGE.JSON", "YOURS", "JOBS (2)"). Pictures `comments-open`, `scripts-list`, `pulls-list`, `run-failed`.
- Comments: a link, a grey code box, the text and a row of text buttons ("Send Resolve Edit ×") at the right. Picture `comments-open`.
- PR and run rows: a coloured state pill or a mark, a bold title, a grey meta line joined by "·", hairlines between: GitHub's own list. Pictures `pulls-list`, `runs-all`.
- The marks of checks, runs, jobs and steps are text glyphs (✓ ✗ ● –) in state colours (`src/shell/RunsView.tsx:30`, `src/shell/PullsView.tsx:50`). Pictures `runs-all`, `run-failed`.
- A pull request's or a run's actions: a wrapping row of grey buttons, a select and one filled button. Pictures `pull-open`, `run-failed`.
- Jobs are bare `<details>`, the log a plain monospace box. Picture `run-log`.
- Script rows: an outline play icon, the name in bold, the command in grey monospace. Picture `scripts-list`.
- The session row's ⋯ and its menu, Title Case items with outline icons. Picture `sessions-menu`.
- A plugin's view: a bordered HTML table with a grey header, buttons stacked one per line, the native progress bar. Picture `plugin-view`.
- The selects (`src/ui/Select.tsx`): a bordered field with a chevron. Pictures `diff-base-hover`, `pull-merge-methods`.

### Seen while capturing (for the area's pass)

- An error under the search or the references sits flush against the panel's left edge, its first letter cut ("rg:" shows as "g:"): `.files-error` has no inset of its own outside the worktree's block (`src/styles.css:1199`; `src/shell/RightPanel.tsx:789`, `src/shell/ReferencesView.tsx:55`, the same in `src/shell/SessionsView.tsx:140`). Pictures `files-contents-error`, `references-error`.
- Four looks for an error in one panel: red text with no inset (`.files-error`), red text inset 12 px (`.pulls-error`), red monospace output (the commit box's `pre`), and a yellow box with a warning icon (the plugin's) (`src/styles.css:1199`, `src/styles.css:5416`, `src/shell/CommitBox.tsx:92`, `src/styles.css:6941`). Pictures `files-contents-error`, `pulls-list-error`, `diff-commit-error`, `plugin-action-error`.
- Inside a pull request's or a run's details an error is inset 24 px while the text around it is at 12 px: `.pulls-error`'s margin adds to `.pull-body`'s padding (`src/styles.css:5416`, `src/styles.css:5497`). Pictures `pull-review-refused`, `run-action-error`.
- A repository not on GitHub is said in the error red, under "Updated now" and Refresh, though it is a lasting fact, not a failure (`src/shell/PullsView.tsx:165`). Pictures `pulls-no-repository`, `runs-no-repository`.
- Five heading styles for a group: Comments' (uppercase, normal weight, letter-spaced), Scripts' (uppercase, bold, letter-spaced), PRs' and Actions' (uppercase, bold, no letter-spacing), "From fix-login" (bold, not uppercase) and a plugin's section (larger, lighter grey, sentence case) (`src/styles.css:4972`, `src/styles.css:6051`, `src/styles.css:5441`, `src/styles.css:4701`, `src/styles.css:6806`). Pictures `comments-open`, `scripts-list`, `pulls-list`, `sessions-focused-deleted`, `plugin-view`.
- Three looks for a select in the panel: the Diff's base is a bordered field taller than its line; the Actions' branch is borderless in its bar; the merge method and the port are bordered fields (`src/styles.css:3662`). After a pick the Diff's base keeps its focus border. Pictures `diff-open`, `runs-branch`, `pull-open`, `scripts-preview`, `diff-base-turn`, `diff-error`.
- The search by name does not mark the match, where the search in contents and References do, and its names are not coloured by status as the tree's are (`src/shell/RightPanel.tsx:705`). Pictures `files-names-results` against `files-contents-results`, `files-tree-open`.
- References' file rows have no file icon, the Files search's have one; its rows start 8 px in, its "Too many" line 12 px (`src/shell/ReferencesView.tsx:68`). Pictures `references-definitions` against `files-contents-results`.
- Long names are cut at their end, losing the extension ("descripto…"), and long folders too (References' "…/stripe/we…"), while a session's files cut the folder in the middle. Pictures `files-long-names-narrow`, `references-definitions`, `sessions-files`.
- The middle cut of a session's files garbles at the default width: Cart.tsx shows "s./checkout f…" (the folder's head down to one letter, the other worktree's name to "f…"), intent.ts "src/…  /handlers" with a gap (`src/shell/SessionsView.tsx:384`, `src/styles.css:4649`). Picture `sessions-files`.
- An eight-level path has no indent guides: a row's parent is hard to find. Picture `files-long-names`.
- With no changes the Diff says "No changes" twice (the summary and the tree) and keeps a disabled commit box, "0 of 0 staged"; when git fails it still says both, under git's error (`src/shell/RightPanel.tsx:927`, `src/shell/RightPanel.tsx:1071`). Pictures `diff-none`, `diff-error`.
- The "changed since seen" dot pushes that row's counts and letter left, out of the column of the other rows (`src/shell/RightPanel.tsx:1168`). Picture `diff-changed-since-seen`.
- The jj note is a plain grey line atop a commit box that stays usable (`src/styles.css:6279`). Picture `diff-jj-note`.
- Two multi-line fields: the commit message is monospace with the resize grip, a comment's edit field sans (`src/styles.css:6285`). Pictures `diff-open`, `comments-editing`.
- A comment's quoted code is cut at its right edge with no ellipsis (`.comment-code`: `white-space: pre; overflow: hidden`, `src/styles.css:5037`). Picture `comments-groups`.
- A comment being edited has no Save or Cancel: only Enter and Esc, said nowhere. Picture `comments-editing`.
- "Send all open" and Send, disabled with no agent, almost vanish in One Light. Picture `comments-open` (light).
- What a Viewer may not do is hidden in the Diff (no commit box) but disabled in Comments (Send, "Send all open"), and Resolve stays. Pictures `viewer-diff`, `viewer-comments`.
- The ports line wraps at the default width, "Preview" alone on a second line (`src/styles.css:6003`). Picture `scripts-list`.
- Script rows are taller than the Files rows for the same one line (about 28 px against 22 px). Pictures `scripts-list`, `files-tree-open`.
- The preview with nothing listening is a blank white frame in One Dark, with nothing said (`src/shell/ScriptsView.tsx:216`). Picture `scripts-preview`.
- The olive of "modified" and of warnings is weak on One Light's beige: modified names, the scripts' problem line, the waiting sessions' icons. Pictures `files-statuses`, `scripts-list`, `sessions-states` (light).
- Meta lines wrap with their separator at the start of the next line ("· Approved"), and a run's mark is left alone on its line above its meta (`src/shell/PullsView.tsx:281`, `src/shell/RunsView.tsx:213`). Pictures `pull-open`, `run-running`, `narrow-run`, `narrow-pull`.
- With two Claude accounts every session row takes a third line for the account's name alone ("Default") (`src/shell/SessionsView.tsx:275`). Pictures `sessions-states`, `sessions-many-end`.
- Durations stay in hours past a day ("1997h 59m", `src/runs.ts:76`), and dates older than 30 days follow the machine's locale ("9/27/2026", `src/sessions.ts:131`). Pictures `runs-all`, `run-running`, `pulls-list`.
- Jobs have no disclosure mark and no hover: an open and a closed job look alike; "Show the end of its log" is inset 19 px, in line with neither the jobs nor the steps (`src/shell/RunsView.tsx:292`, `src/styles.css:5607`). Pictures `run-job-hover`, `run-failed`.
- Busy says itself in the commit box ("Committing…"), but a pull request's or a run's busy actions are only disabled (`src/shell/PullsView.tsx:332`, `src/shell/RunsView.tsx:233`). Pictures `pull-busy`, `run-busy` against `diff-commit-busy`.
- "Conflicts with the base" is grey meta text like the rest of the line. Picture `pull-conflicts-empty`.
- A table in a pull request's comment runs past the panel's edge. Picture `pull-review-refused`.
- "PRs" on the rail and in the bar, "Pull requests" on the back button (`src/shell/RightPanel.tsx:405`, `src/shell/PullsView.tsx:229`). Pictures `pulls-list`, `pull-open`.
- The session menu is in Title Case ("Resume in Worktree", "Show Its Terminal"), the panel's buttons in sentence case ("Show its worktree", "Re-run all jobs") (`src/shell/SessionsView.tsx:492`). Pictures `sessions-menu`, `sessions-menu-live`.
- The sessions' search field has no magnifier, the files' has one (`src/shell/SessionsView.tsx:121`). Pictures `sessions-list`, `files-search-empty`.
- An idle session's mark is a green check, which reads as "done". Picture `sessions-states`.
- The keyboard's active row and a drag's drop target look the same, a thin accent outline (`src/styles.css:1269`, `src/styles.css:1274`). Pictures `files-row-active`, `files-drag-over-folder`.
- A folder project shows the branch icon before its name, though it has no git (`src/shell/RightPanel.tsx:328`). Picture `frame-folder-project`.
- References say "0 in 0 files" over the language server's error (`src/shell/ReferencesView.tsx:49`). Picture `references-error`.
- At 640 px the counts and letters sit about 450 px right of the names. Picture `wide-files`.
- `viewer-diff` and `collaborator-diff` show a worktree with no changes, so the missing staging boxes the rows are about cannot be seen: a pass that checks them adds a change first.

## Dialogs, the palette, menus and toasts (33.7)

Covers `src/ui/Dialog.tsx`, `dialogs.ts`, `Select.tsx`, `NumberInput.tsx` and, in `src/shell/`, `AddProjectDialog`, `FolderField`, `NewWorktreeDialog`, `WorktreeMenu` (menus, delete, rename, remove merged), `ReviewDialogs`, `FileMenu`, `ConfirmDialog`, `PushDialog`, `NewPullDialog`, `RunWorkflowDialog`, `CloseAppDialog`, `TranslocatedDialog`, `UninstallDialog`, `PluginInstallDialog`, `SpaceDialog`, `Hosts` (the host list of New space), `ConnectionBlock`, `Palette`, `WorktreePicker`, `Toasts`, and the menus of `TerminalArea`, `SessionsView`, `LineAuthor`, `src/viewer/TableView` and `SendButton`.
Specs: `e2e/inventory/dialogs.inv.ts` and `dialogs-linux.inv.ts`. Settings itself is the `settings` area's; dialogs are clipped with 28 px around them, menus with 40 px.

### Add project (`AddProjectDialog`, `FolderField`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-1 | The dialog over the dimmed window | `/`, the tree's "Add project" button (⇧⌘O) | [dark](inventory/dialogs/add-project-window-dark.webp) · [light](inventory/dialogs/add-project-window-light.webp) |
| dialogs-2 | Existing folder, as it opens: the home folder listed, the path field focused, "Add project" enabled | same; clipped to the dialog | [dark](inventory/dialogs/add-project-initial-dark.webp) · [light](inventory/dialogs/add-project-initial-light.webp) |
| dialogs-3 | A folder entered: its sub-folders listed, repositories marked, "Up a level" on top | click `projects` in the folder list | [dark](inventory/dialogs/add-project-folder-entered-dark.webp) · [light](inventory/dialogs/add-project-folder-entered-light.webp) |
| dialogs-4 | A row of the folder list under the pointer (the list only) | hover the repository `shop` | [dark](inventory/dialogs/add-project-folder-row-hover-dark.webp) · [light](inventory/dialogs/add-project-folder-row-hover-light.webp) |
| dialogs-5 | Text after the last separator filters the list; nothing left: "No folders here" (the field and the list's text) | type `/home/user/projects/zz` | [dark](inventory/dialogs/add-project-no-folders-dark.webp) · [light](inventory/dialogs/add-project-no-folders-light.webp) |
| dialogs-6 | A path that is not there: the service's words in the list (the field and the text) | type `/nowhere/at/all` | [dark](inventory/dialogs/add-project-cannot-open-dark.webp) · [light](inventory/dialogs/add-project-cannot-open-light.webp) |
| dialogs-7 | The service's refusal after Enter: the field invalid, the error under it (those only) | type `/home/user/nowhere`, Enter | [dark](inventory/dialogs/add-project-refused-dark.webp) · [light](inventory/dialogs/add-project-refused-light.webp) |
| dialogs-8 | A folder on a network volume: the warning line under the field (those only) | type `/mnt/share/wiki` | [dark](inventory/dialogs/add-project-network-warning-dark.webp) · [light](inventory/dialogs/add-project-network-warning-light.webp) |
| dialogs-9 | Keyboard focus ring on the primary button (footer only) | type `/home/user/projects/shop`, ⌥Tab to "Add project" (WebKit on a Mac skips buttons with a plain Tab) | [dark](inventory/dialogs/add-project-focus-primary-dark.webp) · [light](inventory/dialogs/add-project-focus-primary-light.webp) |
| dialogs-10 | Keyboard focus ring on Cancel (footer only) | ⌥Tab to Cancel | [dark](inventory/dialogs/add-project-focus-cancel-dark.webp) · [light](inventory/dialogs/add-project-focus-cancel-light.webp) |
| dialogs-11 | Keyboard focus ring on the header's Close (header only) | ⌥⇧Tab to the × | [dark](inventory/dialogs/add-project-focus-close-dark.webp) · [light](inventory/dialogs/add-project-focus-close-light.webp) |
| dialogs-12 | The WSL / Windows select open (the select and its list; the mock's service says it runs in WSL) | click the folder kind select | [dark](inventory/dialogs/add-project-kind-open-dark.webp) · [light](inventory/dialogs/add-project-kind-open-light.webp) |
| dialogs-13 | A Windows folder asked for: the `C:\\` listing and the note that Windows folders are slower | pick "Windows" in the select | [dark](inventory/dialogs/add-project-windows-side-dark.webp) · [light](inventory/dialogs/add-project-windows-side-light.webp) |
| dialogs-14 | "New project", as it opens: parent folder, name, the boxes | click "New project" | [dark](inventory/dialogs/add-project-new-initial-dark.webp) · [light](inventory/dialogs/add-project-new-initial-light.webp) |
| dialogs-15 | "New folder": its name row on top of the list, focused | click "New folder" | [dark](inventory/dialogs/add-project-new-folder-naming-dark.webp) · [light](inventory/dialogs/add-project-new-folder-naming-light.webp) |
| dialogs-16 | A folder name the service refuses (the name row and the error) | type `bad/name`, Enter | [dark](inventory/dialogs/add-project-new-folder-refused-dark.webp) · [light](inventory/dialogs/add-project-new-folder-refused-light.webp) |
| dialogs-17 | A project name that exists: the refusal under the fields (the fields and the error) | name `projects` under `/home/user/`, "Create project" | [dark](inventory/dialogs/add-project-new-refused-dark.webp) · [light](inventory/dialogs/add-project-new-refused-light.webp) |
| dialogs-18 | A new project ready, "Initialize git" unticked, a checkbox focused | name `acme`, untick the box, focus the next one | [dark](inventory/dialogs/add-project-new-filled-dark.webp) · [light](inventory/dialogs/add-project-new-filled-light.webp) |
| dialogs-19 | The service on Windows itself: no kind select, Windows folders only | `/?mock=choose`, click "Windows" in the connection block, then "Add project" | [dark](inventory/dialogs/add-project-native-windows-dark.webp) · [light](inventory/dialogs/add-project-native-windows-light.webp) |
| dialogs-20 | In a space on a remote host: the host's own folders, the host named | `/?mock=remote`, the space select's second "Default" (gpu-box), then "Add project" | [dark](inventory/dialogs/add-project-remote-host-dark.webp) · [light](inventory/dialogs/add-project-remote-host-light.webp) |

### New worktree (`NewWorktreeDialog`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-21 | As it opens: name focused, the branch list with its default marked, the plan, the terminal box ticked | `/`, right click the project `shop`, "New worktree…" | [dark](inventory/dialogs/new-worktree-initial-dark.webp) · [light](inventory/dialogs/new-worktree-initial-light.webp) |
| dialogs-22 | A name git refuses (a space): the field invalid, the service's words under it (those only) | type `Fix Cart` | [dark](inventory/dialogs/new-worktree-name-invalid-dark.webp) · [light](inventory/dialogs/new-worktree-name-invalid-light.webp) |
| dialogs-23 | A name already in use (the field and its error) | type `fix-login` | [dark](inventory/dialogs/new-worktree-name-taken-dark.webp) · [light](inventory/dialogs/new-worktree-name-taken-light.webp) |
| dialogs-24 | The base branch filter with one match (the filter and the list) | type `release` in the filter | [dark](inventory/dialogs/new-worktree-filter-match-dark.webp) · [light](inventory/dialogs/new-worktree-filter-match-light.webp) |
| dialogs-25 | The filter with no match: "No branches found" (the filter and the list) | type `zzz` | [dark](inventory/dialogs/new-worktree-filter-none-dark.webp) · [light](inventory/dialogs/new-worktree-filter-none-light.webp) |
| dialogs-26 | The long remote list (200 branches in `shop`), scrolled with the arrow keys from the filter (the filter and the list) | filter `renovate`, ↓ twelve times | [dark](inventory/dialogs/new-worktree-branches-scrolled-dark.webp) · [light](inventory/dialogs/new-worktree-branches-scrolled-light.webp) |
| dialogs-27 | A branch row under the pointer (the branch picker only) | hover `develop` | [dark](inventory/dialogs/new-worktree-branch-hover-dark.webp) · [light](inventory/dialogs/new-worktree-branch-hover-light.webp) |
| dialogs-28 | "Open a terminal" unticked: "Start claude" disabled (the boxes only) | untick the box | [dark](inventory/dialogs/new-worktree-no-terminal-dark.webp) · [light](inventory/dialogs/new-worktree-no-terminal-light.webp) |
| dialogs-29 | Keyboard focus ring on a checkbox (its row only) | ⌥Tab to the box | [dark](inventory/dialogs/new-worktree-checkbox-focus-dark.webp) · [light](inventory/dialogs/new-worktree-checkbox-focus-light.webp) |
| dialogs-30 | The project select open inside the dialog, an option under the pointer (the select and its list) | click the Project select, hover `api` | [dark](inventory/dialogs/new-worktree-project-open-dark.webp) · [light](inventory/dialogs/new-worktree-project-open-light.webp) |
| dialogs-31 | "From issue": the number field | click "From issue" | [dark](inventory/dialogs/new-worktree-issue-initial-dark.webp) · [light](inventory/dialogs/new-worktree-issue-initial-light.webp) |
| dialogs-32 | Not a number: "Type the issue's number" (the field and its error) | type `abc` | [dark](inventory/dialogs/new-worktree-issue-invalid-dark.webp) · [light](inventory/dialogs/new-worktree-issue-invalid-light.webp) |
| dialogs-33 | An issue GitHub does not know: `gh`'s refusal (the field and its error) | type `99999`, "Create worktree" (the mock knows 42 and 57) | [dark](inventory/dialogs/new-worktree-issue-refused-dark.webp) · [light](inventory/dialogs/new-worktree-issue-refused-light.webp) |
| dialogs-34 | Created, with the service's notes: the dialog stays on them, only Close | project `api`; a `worktree_created` message with two notes, sent through `/src/connect.ts` (the mock's has none) | [dark](inventory/dialogs/new-worktree-created-notes-dark.webp) · [light](inventory/dialogs/new-worktree-created-notes-light.webp) |

### A worktree's delete, rename, review and bring back (`WorktreeMenu`, `ReviewDialogs`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-35 | "Delete worktree": what goes, Cancel focused | right click `fix-login`, "Delete…" | [dark](inventory/dialogs/delete-worktree-initial-dark.webp) · [light](inventory/dialogs/delete-worktree-initial-light.webp) |
| dialogs-36 | git's refusal (uncommitted changes): the error, the button now "Delete anyway" | click Delete | [dark](inventory/dialogs/delete-worktree-refused-dark.webp) · [light](inventory/dialogs/delete-worktree-refused-light.webp) |
| dialogs-37 | The danger button under the pointer (footer only) | hover "Delete anyway" | [dark](inventory/dialogs/delete-worktree-danger-hover-dark.webp) · [light](inventory/dialogs/delete-worktree-danger-hover-light.webp) |
| dialogs-38 | "Rename worktree": the name, the plan | right click `feat-checkout`, "Rename…" | [dark](inventory/dialogs/rename-worktree-initial-dark.webp) · [light](inventory/dialogs/rename-worktree-initial-light.webp) |
| dialogs-39 | A name git refuses | type `Feat Checkout` | [dark](inventory/dialogs/rename-worktree-invalid-dark.webp) · [light](inventory/dialogs/rename-worktree-invalid-light.webp) |
| dialogs-40 | A new name ready | type `checkout-v2` | [dark](inventory/dialogs/rename-worktree-valid-dark.webp) · [light](inventory/dialogs/rename-worktree-valid-light.webp) |
| dialogs-41 | Refused while a terminal is open in it | open a terminal in `feat-checkout` first, then rename and submit | [dark](inventory/dialogs/rename-worktree-refused-dark.webp) · [light](inventory/dialogs/rename-worktree-refused-light.webp) |
| dialogs-42 | "Review in a new worktree": what it makes, "Create review" focused | right click `shop`'s `main`, "Review in a new worktree…" | [dark](inventory/dialogs/review-worktree-initial-dark.webp) · [light](inventory/dialogs/review-worktree-initial-light.webp) |
| dialogs-43 | A review worktree's menu: "Bring changes back…", "Discard review…" (danger) | create the review, right click `review-main` | [dark](inventory/dialogs/menu-worktree-review-dark.webp) · [light](inventory/dialogs/menu-worktree-review-light.webp) |
| dialogs-44 | "Bring changes back": the review's commits that go back | the menu's "Bring changes back…" | [dark](inventory/dialogs/bring-back-plan-dark.webp) · [light](inventory/dialogs/bring-back-plan-light.webp) |
| dialogs-45 | Nothing to bring back: the empty text, submit disabled | bring them back, then the item again | [dark](inventory/dialogs/bring-back-nothing-dark.webp) · [light](inventory/dialogs/bring-back-nothing-light.webp) |
| dialogs-46 | The service's refusal after submit (the reviewed worktree has uncommitted changes) | review `fix-login`, "Bring changes back…", "Bring back" | [dark](inventory/dialogs/bring-back-refused-dark.webp) · [light](inventory/dialogs/bring-back-refused-light.webp) |
| dialogs-47 | The plan not answered yet: "Looking at the review's commits…" | `worktreeDialog.plan` set to `null` in the store (`/src/store.ts`): the mock answers at once | [dark](inventory/dialogs/bring-back-loading-dark.webp) · [light](inventory/dialogs/bring-back-loading-light.webp) |
| dialogs-48 | The plan refused: the error in its place | a `bring_back_plan` message with an error, sent through `/src/connect.ts` | [dark](inventory/dialogs/bring-back-plan-error-dark.webp) · [light](inventory/dialogs/bring-back-plan-error-light.webp) |
| dialogs-49 | "Discard review": Cancel focused, the danger button | the review's menu, "Discard review…" | [dark](inventory/dialogs/discard-review-initial-dark.webp) · [light](inventory/dialogs/discard-review-initial-light.webp) |
| dialogs-50 | Refused (a terminal open in it): the button now "Discard anyway" | "New terminal here" in the review first, then Discard | [dark](inventory/dialogs/discard-review-refused-dark.webp) · [light](inventory/dialogs/discard-review-refused-light.webp) |
| dialogs-51 | The review could not be made: the error under the text | `feat-checkout`'s dialog, a `create_worktree_failed` message for it sent through `/src/connect.ts` | [dark](inventory/dialogs/review-worktree-refused-dark.webp) · [light](inventory/dialogs/review-worktree-refused-light.webp) |
| dialogs-52 | "Remove merged worktrees": none to remove | project `api`'s menu, "Remove merged worktrees…" (refactor-auth is merged but has changes) | [dark](inventory/dialogs/remove-merged-none-dark.webp) · [light](inventory/dialogs/remove-merged-none-light.webp) |
| dialogs-53 | Two merged, clean worktrees listed, each with its box and date, one with a long name | create `done` and a long-named worktree in `api`, then the item again | [dark](inventory/dialogs/remove-merged-list-dark.webp) · [light](inventory/dialogs/remove-merged-list-light.webp) |
| dialogs-54 | After removing: "Removed" by one, the refusal by the one with a terminal | click "Remove (2)" | [dark](inventory/dialogs/remove-merged-results-dark.webp) · [light](inventory/dialogs/remove-merged-results-light.webp) |

### File and folder names (`FileMenu`'s `FileNameDialog`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-55 | "New file": the name focused, the folder it goes to, Create disabled | `fix-login`, the tab bar's "+", "New file…" | [dark](inventory/dialogs/file-name-new-file-dark.webp) · [light](inventory/dialogs/file-name-new-file-light.webp) |
| dialogs-56 | A name that exists: the error under the field | type `package.json`, Enter | [dark](inventory/dialogs/file-name-refused-dark.webp) · [light](inventory/dialogs/file-name-refused-light.webp) |
| dialogs-57 | "Rename file": the name filled, Rename disabled until it changes | Files tree, right click `README.md`, "Rename…" | [dark](inventory/dialogs/file-name-rename-file-dark.webp) · [light](inventory/dialogs/file-name-rename-file-light.webp) |
| dialogs-58 | "New folder" inside a folder, a name typed | right click `src`, "New Folder…", type `payments` | [dark](inventory/dialogs/file-name-new-folder-dark.webp) · [light](inventory/dialogs/file-name-new-folder-light.webp) |
| dialogs-59 | "Rename folder" | right click `src`, "Rename…" | [dark](inventory/dialogs/file-name-rename-folder-dark.webp) · [light](inventory/dialogs/file-name-rename-folder-light.webp) |

### The yes/no question (`ConfirmDialog`), by caller

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-60 | "Discard changes?" (a dirty file closed): Cancel focused | edit `README.md`, click its tab's close | [dark](inventory/dialogs/confirm-discard-changes-dark.webp) · [light](inventory/dialogs/confirm-discard-changes-light.webp) |
| dialogs-61 | Keyboard focus ring on the danger button (footer only) | ⌥Tab to Discard | [dark](inventory/dialogs/confirm-focus-danger-dark.webp) · [light](inventory/dialogs/confirm-focus-danger-light.webp) |
| dialogs-62 | "Delete file?" (to the Trash, on a Mac) | Files tree, right click `package.json`, "Delete…" | [dark](inventory/dialogs/confirm-delete-file-dark.webp) · [light](inventory/dialogs/confirm-delete-file-light.webp) |
| dialogs-63 | "Delete folder?" with its file count | right click `src`, "Delete…" | [dark](inventory/dialogs/confirm-delete-folder-dark.webp) · [light](inventory/dialogs/confirm-delete-folder-light.webp) |
| dialogs-64 | "Remove project?" for a git project | right click `shop`, "Remove project…" | [dark](inventory/dialogs/confirm-remove-project-dark.webp) · [light](inventory/dialogs/confirm-remove-project-light.webp) |
| dialogs-65 | "Remove group?" for a folder of repositories | add `/home/user/work`, right click it, "Remove group…" | [dark](inventory/dialogs/confirm-remove-group-dark.webp) · [light](inventory/dialogs/confirm-remove-group-light.webp) |
| dialogs-66 | "Remove project?" for a folder that is not a repository | add `/home/user/projects/notes`, right click it, "Remove project…" | [dark](inventory/dialogs/confirm-remove-folder-project-dark.webp) · [light](inventory/dialogs/confirm-remove-folder-project-light.webp) |
| dialogs-67 | "Commit?" with the staged count and the message | Diff tab, stage `src/auth/session.ts`, type a message, Commit | [dark](inventory/dialogs/confirm-commit-dark.webp) · [light](inventory/dialogs/confirm-commit-light.webp) |
| dialogs-68 | "Delete session?" | Sessions tab, "Actions for Checkout totals", Delete | [dark](inventory/dialogs/confirm-delete-session-dark.webp) · [light](inventory/dialogs/confirm-delete-session-light.webp) |
| dialogs-69 | "Merge pull request?" | `fix-login`'s #12 badge, Merge | [dark](inventory/dialogs/confirm-merge-pull-dark.webp) · [light](inventory/dialogs/confirm-merge-pull-light.webp) |
| dialogs-70 | "Close pull request?" | same view, Close | [dark](inventory/dialogs/confirm-close-pull-dark.webp) · [light](inventory/dialogs/confirm-close-pull-light.webp) |
| dialogs-71 | "Cancel run?" | `fix-login`'s run badge, "Re-run failed jobs", Cancel | [dark](inventory/dialogs/confirm-cancel-run-dark.webp) · [light](inventory/dialogs/confirm-cancel-run-light.webp) |
| dialogs-72 | "Switch gh's active account?" over the space dialog | New space, GitHub account `mock-personal`, "Make active in gh…" | [dark](inventory/dialogs/confirm-switch-gh-account-dark.webp) · [light](inventory/dialogs/confirm-switch-gh-account-light.webp) |
| dialogs-73 | A plugin view's danger button asks first ("Remove stopped?") | `/?views=on`, `fix-login`, Containers tab, "Remove stopped" | [dark](inventory/dialogs/confirm-plugin-danger-dark.webp) · [light](inventory/dialogs/confirm-plugin-danger-light.webp) |

### Push, create pull request, run workflow (`PushDialog`, `NewPullDialog`, `RunWorkflowDialog`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-74 | Push a branch with no upstream: where it goes, the note about hooks | Diff tab's "Push…" in `fix-login` | [dark](inventory/dialogs/push-set-upstream-dark.webp) · [light](inventory/dialogs/push-set-upstream-light.webp) |
| dialogs-75 | Push a branch with an upstream: "1 commit to send" | right click `shop`'s `main`, "Push…" | [dark](inventory/dialogs/push-ahead-dark.webp) · [light](inventory/dialogs/push-ahead-light.webp) |
| dialogs-76 | While git runs: "Pushing…", the buttons disabled (footer only) | `git[worktree].busy = "push"` set in the store (the mock answers at once) | [dark](inventory/dialogs/push-busy-dark.webp) · [light](inventory/dialogs/push-busy-light.webp) |
| dialogs-77 | The target not known yet: "Looking for where … goes…" | `pushTargets[worktree]` cleared in the store | [dark](inventory/dialogs/push-looking-dark.webp) · [light](inventory/dialogs/push-looking-light.webp) |
| dialogs-78 | No branch to push (a detached HEAD): the error, Push disabled | a `push_target` message with an error, sent through `/src/connect.ts` | [dark](inventory/dialogs/push-no-branch-dark.webp) · [light](inventory/dialogs/push-no-branch-light.webp) |
| dialogs-79 | git's refusal, in its own words and font | right click `api`'s `refactor-auth`, "Push…", Push (the mock rejects it) | [dark](inventory/dialogs/push-rejected-dark.webp) · [light](inventory/dialogs/push-rejected-light.webp) |
| dialogs-80 | "Create pull request": title focused, base, description, Draft, "Push … first" ticked | a new worktree `coupons`, its PRs tab, "Create pull request…" | [dark](inventory/dialogs/new-pull-initial-dark.webp) · [light](inventory/dialogs/new-pull-initial-light.webp) |
| dialogs-81 | Filled, Draft ticked, the description focused | type a title and a description | [dark](inventory/dialogs/new-pull-filled-dark.webp) · [light](inventory/dialogs/new-pull-filled-light.webp) |
| dialogs-82 | `gh`'s refusal above the footer | a `pull_failed` message, sent through `/src/connect.ts` | [dark](inventory/dialogs/new-pull-refused-dark.webp) · [light](inventory/dialogs/new-pull-refused-light.webp) |
| dialogs-83 | While `gh` runs: "Creating…" (footer only) | `pullBusy` set in the store | [dark](inventory/dialogs/new-pull-busy-dark.webp) · [light](inventory/dialogs/new-pull-busy-light.webp) |
| dialogs-84 | "Run workflow": a workflow with no input, the branch | `fix-login`'s run badge, Runs, "Run workflow…" | [dark](inventory/dialogs/run-workflow-initial-dark.webp) · [light](inventory/dialogs/run-workflow-initial-light.webp) |
| dialogs-85 | A workflow with inputs: a choice, a boolean, a string, a required mark, a description | pick "Release (release.yml)" | [dark](inventory/dialogs/run-workflow-inputs-dark.webp) · [light](inventory/dialogs/run-workflow-inputs-light.webp) |
| dialogs-86 | The branch emptied: Run disabled (from the field to the footer) | clear the Branch field | [dark](inventory/dialogs/run-workflow-no-branch-dark.webp) · [light](inventory/dialogs/run-workflow-no-branch-light.webp) |
| dialogs-87 | `gh`'s refusal above the footer | a `workflow_failed` message, sent through `/src/connect.ts` | [dark](inventory/dialogs/run-workflow-refused-dark.webp) · [light](inventory/dialogs/run-workflow-refused-light.webp) |
| dialogs-88 | While it starts: "Starting…" (footer only) | `workflowBusy` set in the store | [dark](inventory/dialogs/run-workflow-busy-dark.webp) · [light](inventory/dialogs/run-workflow-busy-light.webp) |
| dialogs-89 | The workflows not read yet: "Reading the workflows…" | `workflows` set to `null` in the store | [dark](inventory/dialogs/run-workflow-reading-dark.webp) · [light](inventory/dialogs/run-workflow-reading-light.webp) |
| dialogs-90 | No workflow can be run by hand | a `workflows` message with none, sent through `/src/connect.ts` | [dark](inventory/dialogs/run-workflow-none-dark.webp) · [light](inventory/dialogs/run-workflow-none-light.webp) |
| dialogs-91 | The read failed: the error | a `workflows` message with an error, sent through `/src/connect.ts` | [dark](inventory/dialogs/run-workflow-error-dark.webp) · [light](inventory/dialogs/run-workflow-error-light.webp) |

### Close, update, moved, uninstall (`CloseAppDialog`, `TranslocatedDialog`, `UninstallDialog`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-92 | "Close Hive?" with one agent running | a terminal in `main`, `claude`, a prompt; then the window's close (`windowAction("close")` of `/src/window.ts`) | [dark](inventory/dialogs/close-app-one-agent-dark.webp) · [light](inventory/dialogs/close-app-one-agent-light.webp) |
| dialogs-93 | "Close Hive?" with two agents running | a second working agent in `fix-login`, close again | [dark](inventory/dialogs/close-app-agents-dark.webp) · [light](inventory/dialogs/close-app-agents-light.webp) |
| dialogs-94 | With an agent on a remote host: the "Keep 1 agent running on gpu-box?" box and its note | `/?mock=remote`, gpu-box's space, a working agent, close | [dark](inventory/dialogs/close-app-remote-agents-dark.webp) · [light](inventory/dialogs/close-app-remote-agents-light.webp) |
| dialogs-95 | "Update Hive?" with an agent running | `/?mock=update`, a working agent, the title bar's "Restart to update to v9.9.9" | [dark](inventory/dialogs/update-app-dark.webp) · [light](inventory/dialogs/update-app-light.webp) |
| dialogs-96 | "Move Hive to Applications": the steps, "Copy command", OK focused | a `translocated` message with `notice`, sent through `/src/connect.ts` (the mock never sends it) | [dark](inventory/dialogs/translocated-dark.webp) · [light](inventory/dialogs/translocated-light.webp) |
| dialogs-97 | What goes to the Trash by kind, the two boxes, the open-terminal warning, Cancel focused | a terminal, the mock's `menu uninstall` | [dark](inventory/dialogs/uninstall-list-dark.webp) · [light](inventory/dialogs/uninstall-list-light.webp) |
| dialogs-98 | "Also remove the Claude account folders" ticked: one more group (from the group to the box) | tick the box | [dark](inventory/dialogs/uninstall-with-accounts-dark.webp) · [light](inventory/dialogs/uninstall-with-accounts-light.webp) |
| dialogs-99 | "Keep my settings, spaces and accounts" ticked: the other box disabled (the boxes and the footer) | tick the box | [dark](inventory/dialogs/uninstall-keep-data-dark.webp) · [light](inventory/dialogs/uninstall-keep-data-light.webp) |
| dialogs-100 | The list not answered yet: "Listing…" | `uninstallList` set to `null` in the store | [dark](inventory/dialogs/uninstall-listing-dark.webp) · [light](inventory/dialogs/uninstall-listing-light.webp) |
| dialogs-101 | Nothing left to remove | an `uninstall_list` message with no item, sent through `/src/connect.ts` | [dark](inventory/dialogs/uninstall-nothing-dark.webp) · [light](inventory/dialogs/uninstall-nothing-light.webp) |
| dialogs-102 | "Hive is uninstalled" with what could not be removed, and Quit | an `uninstalled` message with two failures, sent through `/src/connect.ts` (the mock's always succeeds, and then the page quits) | [dark](inventory/dialogs/uninstall-failed-dark.webp) · [light](inventory/dialogs/uninstall-failed-light.webp) |

### A plugin's install and update (`PluginInstallDialog`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-103 | "Install prisma?" (over Settings): what it is, where from, what it adds, no permission asked; Cancel focused | Settings → Plugins, "Install from folder…", `/home/mock/plugins/prisma`, "Check…" | [dark](inventory/dialogs/plugin-install-dark.webp) · [light](inventory/dialogs/plugin-install-light.webp) |
| dialogs-104 | One that cannot be installed: its problems in the error colour, only Close | the folder `/home/mock/plugins/bad` | [dark](inventory/dialogs/plugin-install-blocked-dark.webp) · [light](inventory/dialogs/plugin-install-blocked-light.webp) |
| dialogs-105 | "Update Docker?": the versions, what it now also asks | "Check for updates", "Update to v1.1.0…" | [dark](inventory/dialogs/plugin-update-dark.webp) · [light](inventory/dialogs/plugin-update-light.webp) |
| dialogs-106 | An update that asks nothing new, drops a permission, keeps one off | a `plugin_review` message, sent through `/src/connect.ts` | [dark](inventory/dialogs/plugin-update-nothing-new-dark.webp) · [light](inventory/dialogs/plugin-update-nothing-new-light.webp) |
| dialogs-107 | A plugin loaded in place for development, with no description | a `plugin_review` message, sent through `/src/connect.ts` | [dark](inventory/dialogs/plugin-install-no-permission-dark.webp) · [light](inventory/dialogs/plugin-install-no-permission-light.webp) |

### A space (`SpaceDialog`, the host list of `Hosts.tsx`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-108 | As it opens: every field with its help line | the tree's space select, "New space…" | [dark](inventory/dialogs/space-new-dark.webp) · [light](inventory/dialogs/space-new-light.webp) |
| dialogs-109 | The GitHub account select open (the select and its list) | click it | [dark](inventory/dialogs/space-gh-account-open-dark.webp) · [light](inventory/dialogs/space-gh-account-open-light.webp) |
| dialogs-110 | A GitHub account with no git name: the warning, "Use the GitHub account's", "Make active in gh…" (that part of the dialog) | pick `mock-personal` | [dark](inventory/dialogs/space-identity-warning-dark.webp) · [light](inventory/dialogs/space-identity-warning-light.webp) |
| dialogs-111 | The git name and e-mail filled from the GitHub account (the dialog's top half) | click "Use the GitHub account's" | [dark](inventory/dialogs/space-filled-dark.webp) · [light](inventory/dialogs/space-filled-light.webp) |
| dialogs-112 | The service's refusal above the footer (the dialog's bottom) | a `space_failed` message, sent through `/src/connect.ts` (the mock refuses no name) | [dark](inventory/dialogs/space-refused-dark.webp) · [light](inventory/dialogs/space-refused-light.webp) |
| dialogs-113 | "Edit space": "Delete space" disabled while the space has projects | the space select, "Edit space…" | [dark](inventory/dialogs/space-edit-dark.webp) · [light](inventory/dialogs/space-edit-light.webp) |
| dialogs-114 | An empty space: "Delete space" enabled (footer only) | create the space `Work`, then "Edit space…" | [dark](inventory/dialogs/space-edit-empty-dark.webp) · [light](inventory/dialogs/space-edit-empty-light.webp) |
| dialogs-115 | In a 500 px high window: the body scrolls, the footer stays | the same dialog, the viewport set to 1440×500 | [dark](inventory/dialogs/space-short-window-dark.webp) · [light](inventory/dialogs/space-short-window-light.webp) |
| dialogs-116 | With hosts: the "Where" list, this Mac and the hosts with their state (the field only) | `/?mock=remote&hosts=3`, "New space…" | [dark](inventory/dialogs/space-new-where-dark.webp) · [light](inventory/dialogs/space-new-where-light.webp) |
| dialogs-117 | A host picked, the list focused: the account help names the host (the list to the help line) | click `gpu-box`, ⌥Tab to the list | [dark](inventory/dialogs/space-new-on-host-dark.webp) · [light](inventory/dialogs/space-new-on-host-light.webp) |
| dialogs-118 | Fifty hosts: the filter over the list (the field only) | `/?mock=remote&hosts=50`, "New space…" | [dark](inventory/dialogs/space-new-many-hosts-dark.webp) · [light](inventory/dialogs/space-new-many-hosts-light.webp) |
| dialogs-119 | The host filter with no match (the field only) | type `zzz` | [dark](inventory/dialogs/space-new-no-host-matches-dark.webp) · [light](inventory/dialogs/space-new-no-host-matches-light.webp) |

### The connection block (`ConnectionBlock`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-120 | The block over the empty window, the status bar "disconnected" | `/?mock=disconnected` | [dark](inventory/dialogs/connection-window-dark.webp) · [light](inventory/dialogs/connection-window-light.webp) |
| dialogs-121 | "Lost the connection to the hive service": the reason, Reconnect focused | same; clipped to the block | [dark](inventory/dialogs/connection-disconnected-dark.webp) · [light](inventory/dialogs/connection-disconnected-light.webp) |
| dialogs-122 | Reconnect under the pointer | hover it | [dark](inventory/dialogs/connection-reconnect-hover-dark.webp) · [light](inventory/dialogs/connection-reconnect-hover-light.webp) |
| dialogs-123 | "The app and the hive service versions differ": both versions, the command | `/?mock=mismatch` | [dark](inventory/dialogs/connection-mismatch-dark.webp) · [light](inventory/dialogs/connection-mismatch-light.webp) |
| dialogs-124 | "Where should Hive run?": the two choices, WSL the default | `/?mock=choose` | [dark](inventory/dialogs/connection-choose-dark.webp) · [light](inventory/dialogs/connection-choose-light.webp) |
| dialogs-125 | A development build's text (`cargo install`) | a `disconnected` message with `bundled: false`, sent through `/src/connect.ts` | [dark](inventory/dialogs/connection-disconnected-dev-dark.webp) · [light](inventory/dialogs/connection-disconnected-dev-light.webp) |
| dialogs-126 | A development build's text for versions that differ | a `version_mismatch` message with `bundled: false`, sent through `/src/connect.ts` | [dark](inventory/dialogs/connection-mismatch-dev-dark.webp) · [light](inventory/dialogs/connection-mismatch-dev-light.webp) |

### The command palette (`Palette`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-128 | Empty query: the Commands group, its heading and icon, the key chips, the first row selected, the footer hints | same; clipped to the palette | [dark](inventory/dialogs/palette-empty-dark.webp) · [light](inventory/dialogs/palette-empty-light.webp) |
| dialogs-129 | The selection moved with the arrows (the list only) | ↓ three times | [dark](inventory/dialogs/palette-selected-row-dark.webp) · [light](inventory/dialogs/palette-selected-row-light.webp) |
| dialogs-130 | The list scrolled to its end: agents with their state, then worktrees with their project | scroll the list to the bottom | [dark](inventory/dialogs/palette-scrolled-end-dark.webp) · [light](inventory/dialogs/palette-scrolled-end-light.webp) |
| dialogs-131 | A query with matches in two groups | type `work` | [dark](inventory/dialogs/palette-query-dark.webp) · [light](inventory/dialogs/palette-query-light.webp) |
| dialogs-132 | A match in the worktree's files: path, line and the line's text | type `rememberMe` | [dark](inventory/dialogs/palette-files-dark.webp) · [light](inventory/dialogs/palette-files-light.webp) |
| dialogs-133 | No match | type `zzzqqqxxx` | [dark](inventory/dialogs/palette-no-matches-dark.webp) · [light](inventory/dialogs/palette-no-matches-light.webp) |
| dialogs-134 | The files' search still running: "Searching files…" | `searchResults` set to `null` in the store (the mock answers at once) | [dark](inventory/dialogs/palette-searching-dark.webp) · [light](inventory/dialogs/palette-searching-light.webp) |
| dialogs-135 | `@` with no file open | `/`, ⇧⌘P, type `@` | [dark](inventory/dialogs/palette-outline-no-file-dark.webp) · [light](inventory/dialogs/palette-outline-no-file-light.webp) |
| dialogs-136 | `@` in a file with no language server yet | open `src/server.ts`, ⇧⌘P, type `@` | [dark](inventory/dialogs/palette-outline-no-server-dark.webp) · [light](inventory/dialogs/palette-outline-no-server-light.webp) |
| dialogs-137 | `@`: the file's symbols, indented by depth, with their kind | "Allow" in the file's status line, then `@` | [dark](inventory/dialogs/palette-outline-dark.webp) · [light](inventory/dialogs/palette-outline-light.webp) |
| dialogs-138 | `@` with a query | type `@total` | [dark](inventory/dialogs/palette-outline-filtered-dark.webp) · [light](inventory/dialogs/palette-outline-filtered-light.webp) |
| dialogs-139 | `@` while the server is asked | `symbols` set to `null` in the store | [dark](inventory/dialogs/palette-outline-asking-dark.webp) · [light](inventory/dialogs/palette-outline-asking-light.webp) |
| dialogs-140 | The theme list ("Select a theme"): System, built-in, the user's, a plugin's | the palette's "Theme: Select…" | [dark](inventory/dialogs/palette-themes-dark.webp) · [light](inventory/dialogs/palette-themes-light.webp) |
| dialogs-141 | An arrow previews a theme behind the list (the whole window, in the other of the two themes) | filter `One`, arrow to the other theme | [dark](inventory/dialogs/palette-themes-preview-dark.webp) · [light](inventory/dialogs/palette-themes-preview-light.webp) |

### The worktree picker (`WorktreePicker`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-142 | Every worktree with its project and path, the first selected, the footer hint | `/`, ⇧⌘T | [dark](inventory/dialogs/picker-list-dark.webp) · [light](inventory/dialogs/picker-list-light.webp) |
| dialogs-143 | The selection moved | ↓ twice | [dark](inventory/dialogs/picker-selected-row-dark.webp) · [light](inventory/dialogs/picker-selected-row-light.webp) |
| dialogs-144 | A filter with matches | type `api` | [dark](inventory/dialogs/picker-filter-dark.webp) · [light](inventory/dialogs/picker-filter-light.webp) |
| dialogs-145 | "No worktrees found" | type `zzz` | [dark](inventory/dialogs/picker-none-dark.webp) · [light](inventory/dialogs/picker-none-light.webp) |

### Context menus (`WorktreeMenu`'s `ContextMenu`, `FileMenu`, `TerminalArea`, `SessionsView`, `LineAuthor`, `TableView`, `SendButton`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-146 | A linked worktree's menu: terminal, the project's scripts, copy, reveal, push, review, rename, delete (danger) | `/`, right click `fix-login`; the menu and its row | [dark](inventory/dialogs/menu-worktree-linked-dark.webp) · [light](inventory/dialogs/menu-worktree-linked-light.webp) |
| dialogs-147 | The main worktree's menu: Rename and Delete disabled | right click `shop`'s `main` | [dark](inventory/dialogs/menu-worktree-main-dark.webp) · [light](inventory/dialogs/menu-worktree-main-light.webp) |
| dialogs-148 | An item under the pointer (the item and its neighbours) | hover "Copy path" | [dark](inventory/dialogs/menu-item-hover-dark.webp) · [light](inventory/dialogs/menu-item-hover-light.webp) |
| dialogs-149 | The danger item under the pointer (the item and its neighbours) | hover "Delete…" | [dark](inventory/dialogs/menu-danger-hover-dark.webp) · [light](inventory/dialogs/menu-danger-hover-light.webp) |
| dialogs-150 | An item reached with the arrow keys: its focus ring (the item and its neighbours) | ↓ twice | [dark](inventory/dialogs/menu-item-focus-dark.webp) · [light](inventory/dialogs/menu-item-focus-light.webp) |
| dialogs-151 | A git project's menu, with a key chip | right click `shop` | [dark](inventory/dialogs/menu-project-dark.webp) · [light](inventory/dialogs/menu-project-light.webp) |
| dialogs-152 | A group's menu | right click the added `work` | [dark](inventory/dialogs/menu-project-group-dark.webp) · [light](inventory/dialogs/menu-project-group-light.webp) |
| dialogs-153 | A folder project's menu: "Initialize git" | right click the added `notes` | [dark](inventory/dialogs/menu-project-folder-dark.webp) · [light](inventory/dialogs/menu-project-folder-light.webp) |
| dialogs-154 | The tab bar's "+" menu | click "+" in `fix-login` | [dark](inventory/dialogs/menu-new-tab-dark.webp) · [light](inventory/dialogs/menu-new-tab-light.webp) |
| dialogs-155 | A file's menu | Files tree, right click `README.md` | [dark](inventory/dialogs/menu-file-dark.webp) · [light](inventory/dialogs/menu-file-light.webp) |
| dialogs-156 | A folder's menu | right click `src` | [dark](inventory/dialogs/menu-folder-dark.webp) · [light](inventory/dialogs/menu-folder-light.webp) |
| dialogs-157 | The Files tree's own menu | right click the tree's empty part | [dark](inventory/dialogs/menu-files-background-dark.webp) · [light](inventory/dialogs/menu-files-background-light.webp) |
| dialogs-158 | A terminal tab's menu | open a terminal, right click its tab | [dark](inventory/dialogs/menu-tab-terminal-dark.webp) · [light](inventory/dialogs/menu-tab-terminal-light.webp) |
| dialogs-159 | A pinned tab's menu: "Unpin tab", Close disabled with "Unpin to close" | "Pin tab", right click again | [dark](inventory/dialogs/menu-tab-pinned-dark.webp) · [light](inventory/dialogs/menu-tab-pinned-light.webp) |
| dialogs-160 | The terminal's own menu: Copy disabled with nothing selected, key chips | right click in the terminal | [dark](inventory/dialogs/menu-terminal-pane-dark.webp) · [light](inventory/dialogs/menu-terminal-pane-light.webp) |
| dialogs-161 | A tab in a split: Unsplit, "Replace with" and its submenu open, "Swap sides" | "Split right", open `README.md` in a tab, right click the first tab, "Replace with" | [dark](inventory/dialogs/menu-tab-pair-submenu-dark.webp) · [light](inventory/dialogs/menu-tab-pair-submenu-light.webp) |
| dialogs-162 | A file tab's menu | right click the `README.md` tab | [dark](inventory/dialogs/menu-tab-file-dark.webp) · [light](inventory/dialogs/menu-tab-file-light.webp) |
| dialogs-163 | With two Claude accounts in use: the account note atop a terminal's menu | a second space with an account and the terminal's `account` set in the store (the mock has one account) | [dark](inventory/dialogs/menu-tab-account-note-dark.webp) · [light](inventory/dialogs/menu-tab-account-note-light.webp) |
| dialogs-164 | A session's menu | Sessions tab in `main`, "Actions for Checkout totals" | [dark](inventory/dialogs/menu-session-dark.webp) · [light](inventory/dialogs/menu-session-light.webp) |
| dialogs-165 | "Continue in" and its submenu (opens on the left: no room on the right) | two Claude accounts set in the store's settings, then the item | [dark](inventory/dialogs/menu-session-continue-in-dark.webp) · [light](inventory/dialogs/menu-session-continue-in-light.webp) |
| dialogs-166 | A table cell's menu (danger items for the deletes) | open `data/orders.csv`, right click a cell | [dark](inventory/dialogs/menu-table-dark.webp) · [light](inventory/dialogs/menu-table-light.webp) |
| dialogs-167 | An editor line number's menu | Diff tab, `src/auth/session.ts`, Edit, right click line 10 | [dark](inventory/dialogs/menu-line-dark.webp) · [light](inventory/dialogs/menu-line-light.webp) |
| dialogs-168 | "Who wrote this line?": the answer by the line (no session; its commit) | the menu's item | [dark](inventory/dialogs/popover-line-author-dark.webp) · [light](inventory/dialogs/popover-line-author-light.webp) |
| dialogs-169 | The agents to send a comment to, each with its state | two `claude` terminals with titles, a comment added (`transport.addComment`), Comments tab, Send | [dark](inventory/dialogs/menu-send-to-agent-dark.webp) · [light](inventory/dialogs/menu-send-to-agent-light.webp) |
| dialogs-170 | A menu opened by the window's right edge: kept inside | right click the right end of a Files row | [dark](inventory/dialogs/menu-at-right-edge-dark.webp) · [light](inventory/dialogs/menu-at-right-edge-light.webp) |
| dialogs-171 | A menu opened by the window's bottom edge: kept inside (window 1440×420) | the viewport set to 1440×420, right click `tsconfig.json` | [dark](inventory/dialogs/menu-at-bottom-edge-dark.webp) · [light](inventory/dialogs/menu-at-bottom-edge-light.webp) |

### The select and the number field (`Select`, `NumberInput`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-172 | Closed | Settings → Appearance, the Theme select | [dark](inventory/dialogs/select-closed-dark.webp) · [light](inventory/dialogs/select-closed-light.webp) |
| dialogs-173 | Keyboard focus ring | ⌥Tab to it | [dark](inventory/dialogs/select-focus-dark.webp) · [light](inventory/dialogs/select-focus-light.webp) |
| dialogs-174 | Under the pointer | hover it | [dark](inventory/dialogs/select-hover-dark.webp) · [light](inventory/dialogs/select-hover-light.webp) |
| dialogs-175 | Open: groups with headings, the chosen option ticked and active, many options (the list scrolls) | Enter | [dark](inventory/dialogs/select-open-grouped-dark.webp) · [light](inventory/dialogs/select-open-grouped-light.webp) |
| dialogs-176 | Another option made active with the arrows | ↓ twice | [dark](inventory/dialogs/select-option-active-dark.webp) · [light](inventory/dialogs/select-option-active-light.webp) |
| dialogs-177 | An option under the pointer | hover "System" | [dark](inventory/dialogs/select-option-hover-dark.webp) · [light](inventory/dialogs/select-option-hover-light.webp) |
| dialogs-178 | Type-ahead: a letter moves to the option that starts with it | type `d` | [dark](inventory/dialogs/select-typeahead-dark.webp) · [light](inventory/dialogs/select-typeahead-light.webp) |
| dialogs-179 | The longest option on the mock | the "Diff colors" select | [dark](inventory/dialogs/select-long-option-dark.webp) · [light](inventory/dialogs/select-long-option-light.webp) |
| dialogs-180 | Near the window's bottom the list opens above the select (window 1440×560; the select and its list) | the viewport set to 1440×560, New space, the GitHub account select | [dark](inventory/dialogs/select-opens-upward-dark.webp) · [light](inventory/dialogs/select-opens-upward-light.webp) |
| dialogs-181 | A disabled option ("Pick a group"), the current value | `/?mock=remote`, Settings → Sharing, the Unix group select | [dark](inventory/dialogs/select-option-disabled-dark.webp) · [light](inventory/dialogs/select-option-disabled-light.webp) |
| dialogs-182 | Empty (the setting's default), with its label | Settings → Terminal, "Font size" | [dark](inventory/dialogs/number-input-empty-dark.webp) · [light](inventory/dialogs/number-input-empty-light.webp) |
| dialogs-183 | A value typed, the field focused | type `14` | [dark](inventory/dialogs/number-input-focus-dark.webp) · [light](inventory/dialogs/number-input-focus-light.webp) |
| dialogs-184 | A stepper button under the pointer | hover the increase button | [dark](inventory/dialogs/number-input-button-hover-dark.webp) · [light](inventory/dialogs/number-input-button-hover-light.webp) |
| dialogs-185 | At the maximum: the increase button disabled | type `32` | [dark](inventory/dialogs/number-input-max-dark.webp) · [light](inventory/dialogs/number-input-max-light.webp) |
| dialogs-186 | At the minimum: the decrease button disabled | type `8` | [dark](inventory/dialogs/number-input-min-dark.webp) · [light](inventory/dialogs/number-input-min-light.webp) |
| dialogs-187 | A value, the field left | blur the field | [dark](inventory/dialogs/number-input-filled-dark.webp) · [light](inventory/dialogs/number-input-filled-light.webp) |

### Toasts (`Toasts`)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-189 | An error: it stays until dismissed | same; clipped to the toast | [dark](inventory/dialogs/toast-error-dark.webp) · [light](inventory/dialogs/toast-error-light.webp) |
| dialogs-190 | Its dismiss button under the pointer | hover the × | [dark](inventory/dialogs/toast-close-hover-dark.webp) · [light](inventory/dialogs/toast-close-hover-light.webp) |
| dialogs-191 | An error and a confirmation stacked, the newest at the bottom | the worktree menu's "Copy path" | [dark](inventory/dialogs/toast-stack-dark.webp) · [light](inventory/dialogs/toast-stack-light.webp) |
| dialogs-192 | A confirmation alone (it fades after 4 s: its fade is stopped by the spec's own style rule for the picture) | dismiss the error | [dark](inventory/dialogs/toast-info-dark.webp) · [light](inventory/dialogs/toast-info-light.webp) |
| dialogs-193 | Three long texts (the most that show), one with a path that has no space to break at | `showNotice` of `/src/store.ts`, three times | [dark](inventory/dialogs/toast-long-stack-dark.webp) · [light](inventory/dialogs/toast-long-stack-light.webp) |

### Off a Mac (`e2e/inventory/dialogs-linux.inv.ts`, a Linux user agent)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| dialogs-194 | The palette's key chips as `Ctrl+Shift+…`, the footer's `Enter` and `Esc` | `/`, Ctrl+Shift+P | [dark](inventory/dialogs/linux-palette-empty-dark.webp) · [light](inventory/dialogs/linux-palette-empty-light.webp) |
| dialogs-195 | A project's menu with a `Ctrl+Shift+N` chip | right click `shop` | [dark](inventory/dialogs/linux-menu-project-dark.webp) · [light](inventory/dialogs/linux-menu-project-light.webp) |
| dialogs-196 | A worktree's menu: "Show in Explorer" | right click `fix-login` | [dark](inventory/dialogs/linux-menu-worktree-dark.webp) · [light](inventory/dialogs/linux-menu-worktree-light.webp) |
| dialogs-197 | A file's menu: "Show in Explorer" | Files tree, right click `package.json` | [dark](inventory/dialogs/linux-menu-file-dark.webp) · [light](inventory/dialogs/linux-menu-file-light.webp) |
| dialogs-198 | "Delete file?" where nothing goes to a trash | the menu's "Delete…" | [dark](inventory/dialogs/linux-confirm-delete-file-dark.webp) · [light](inventory/dialogs/linux-confirm-delete-file-light.webp) |
| dialogs-199 | The terminal's own menu: `Ctrl+Shift+C` / `V`, no key for Clear | right click in a terminal | [dark](inventory/dialogs/linux-menu-terminal-pane-dark.webp) · [light](inventory/dialogs/linux-menu-terminal-pane-light.webp) |
| dialogs-200 | The connection lost, off a Mac | `/?mock=disconnected` | [dark](inventory/dialogs/linux-connection-disconnected-dark.webp) · [light](inventory/dialogs/linux-connection-disconnected-light.webp) |
| dialogs-201 | Versions that differ: "Stop the old one in WSL" | `/?mock=mismatch` | [dark](inventory/dialogs/linux-connection-mismatch-dark.webp) · [light](inventory/dialogs/linux-connection-mismatch-light.webp) |

### Not reachable on the mock

Reached only by a message sent as the service sends it (`onMessage` of `/src/connect.ts`) or by a value put in the store (`/src/store.ts`), as each row above says: the mock never produces them.

- New worktree's notes after it is created: the mock's `worktree_created` always has `notes: []` (`src/shell/NewWorktreeDialog.tsx:106`).
- "Bring changes back" while its plan is asked for, and a plan the service refuses: the mock answers at once and never refuses one (`src/shell/ReviewDialogs.tsx:95`).
- A review that cannot be created (`src/shell/ReviewDialogs.tsx:27`).
- Push while git runs, while its target is looked for, and with no branch: the mock answers at once (`src/shell/PushDialog.tsx:20`).
- Create pull request refused or busy; Run workflow refused, busy, still reading, with no workflow or with a failed read (`src/shell/NewPullDialog.tsx:40`, `src/shell/RunWorkflowDialog.tsx:89`).
- "Move Hive to Applications": the mock never sends `translocated` (`src/shell/TranslocatedDialog.tsx:17`).
- Uninstall's "Listing…", "Nothing of Hive's is left to remove" and "Hive is uninstalled" with failures: the mock's `uninstalled` always has `failed: []`, and the page then quits (`src/shell/UninstallDialog.tsx:61`). Its "Uninstalling…" button (`src/shell/UninstallDialog.tsx:149`) is not pictured: it is the dialog's own state after the click, and the mock answers within a frame.
- A space's refusal: the mock refuses no space name (`src/shell/SpaceDialog.tsx:278`).
- A plugin update that asks nothing new, and a plugin with no description loaded for development: the mock's reviews are fixed (`src/shell/PluginInstallDialog.tsx:45`).
- The connection block's development-build texts: the mock is always `bundled` (`src/shell/ConnectionBlock.tsx:91`).
- The Claude account note atop a terminal's menus and a session's "Continue in" submenu: the mock starts with one Claude account; adding one is Settings → Accounts, the `settings` area's (`src/shell/TerminalArea.tsx:554`, `src/shell/SessionsView.tsx:413`).
- The palette's "Searching files…" and "Asking the language server…": the mock answers before a picture can be taken (`src/shell/Palette.tsx:524`, `src/shell/Palette.tsx:312`).
- Long toasts: no path of the mock gives a text that long (`src/shell/Toasts.tsx:9`).

Not pictured at all:

- Tooltips: every one is a native `title` (the dialogs' "Close (Esc)", disabled menu items' reasons, select options' `title`), drawn by the WebView outside the page, so no picture can hold it.
- Permission prompts: `?mock=denied` only changes two rows of Settings → Notifications (`src/shell/SettingsDialog.tsx:2059`), the `settings` area's; no dialog or prompt of this area asks for a permission.
- A host's own dialog: `src/shell/Hosts.tsx` has none outside Settings → Hosts (the `settings` area's); its only part here is the "Where" list of New space. The status bar's hosts popover, the space switcher's list and the bell's inbox menu are the `chrome` area's.
- Settings' own questions ("Remove plugin?", "Reset every shortcut?", "Run Hive on …?") are the `settings` area's; the commit picker (`src/shell/CommitPicker.tsx`) is the `editor` area's.
- The palette has no match highlighting to picture: a row's text is plain (`src/shell/Palette.tsx:512`).
- A disabled select (`src/ui/Select.tsx:204`): the only one on the mock is the pull request's merge method while it merges (`src/shell/PullsView.tsx:330`), the `panel` area's.

### Looks generic (for 33.2)

- The dialog shell (`src/ui/Dialog.tsx`): a title, a ×, a hairline, the body, a hairline, right-aligned buttons, on a dimmed backdrop: the stock modal of any component kit. Picture `add-project-initial`.
- The yes/no question (`src/shell/ConfirmDialog.tsx`): a title ending in "?", one sentence, Cancel and a filled button; over a dozen callers, all the same box. Picture `confirm-discard-changes`.
- Context menus (`ContextMenu` in `src/shell/WorktreeMenu.tsx:69`): a rounded panel, 16 px outline icons, hairline separators, red for danger: the stock menu. Picture `menu-worktree-linked`.
- The command palette and the worktree picker (`src/shell/Palette.tsx`, `WorktreePicker.tsx`): a search field over a list with small group headings, grey key chips at the right and a hint footer: the command palette every app has. Pictures `palette-empty`, `picker-list`.
- The select (`src/ui/Select.tsx`): a field with a chevron, a floating list with a tick on the chosen option. Picture `select-open-grouped`.
- Toasts (`src/shell/Toasts.tsx`, `src/styles.css:4114`): a card with a 2 px coloured left border (3 px before 33.1) and a ×: the stock toast. Picture `toast-stack`.
- The number field's stepper (`src/ui/NumberInput.tsx`): two tiny carets stacked at the right edge. Picture `number-input-focus`.
- The connection block (`src/shell/ConnectionBlock.tsx`): a plain card with a code box and one button, with no mark of Hive in the one screen the user sees when nothing else works. Picture `connection-disconnected`.
- "Remove merged worktrees" uses the WebView's own checkboxes (blue, system-drawn), not the app's `.checkbox` (`src/shell/WorktreeMenu.tsx:408`). Picture `remove-merged-list`.
- Create pull request's description is a native `<textarea>` with the WebView's resize grip (`src/styles.css:3060`). Picture `new-pull-initial`.
- The "Who wrote this line?" popover (`src/shell/LineAuthor.tsx:93`): a bare text card. Picture `popover-line-author`.

### Seen while capturing (for the area's pass)

- Several dialogs open with the keyboard focus (and its ring) on the header's ×, not on a field or their main button: Push and Run workflow ask for `button.primary`, still disabled while the target or the workflows load (`src/shell/PushDialog.tsx:20`, `src/shell/RunWorkflowDialog.tsx:89`); Bring changes back asks for its disabled submit while loading, with nothing to bring or after an error (`src/shell/ReviewDialogs.tsx:95`); the space dialog names no focus at all (`src/shell/SpaceDialog.tsx:278`). Pictures `push-set-upstream`, `push-ahead`, `run-workflow-initial`, `bring-back-nothing`, `bring-back-loading`, `bring-back-plan-error`, `space-new`, `space-edit`.
- After the "Switch gh's active account?" question closes, the focus is on the space dialog itself, which then has a 2 px accent ring around the whole dialog. Pictures `space-filled`, `space-refused` (`src/ui/Dialog.tsx`).
- Branch rows of New worktree have no hover style, while the folder rows of Add project have one (`src/styles.css:3748`). Pictures `new-worktree-branch-hover`, `add-project-folder-row-hover`.
- New worktree's branch list ends in half a row: its height is not a whole number of rows. Picture `new-worktree-initial` (`.branch-list`'s fixed 156 px, `src/styles.css:3725`).
- With a name the service refuses, the plan still spells the folder and branch from it ("Folder: .claude/worktrees/Feat Checkout/"). Picture `rename-worktree-invalid` (`src/shell/WorktreeMenu.tsx:546`; the same in `src/shell/NewWorktreeDialog.tsx:275`).
- Remove merged worktrees: the date is `toLocaleDateString()` of a time counted back from now ("9/19/2026" here), so it follows the machine's locale, not the app's own date style, and the two pictures change from one day to the next (`src/shell/WorktreeMenu.tsx:415`). Pictures `remove-merged-list`, `remove-merged-results`.
- A disabled option of a select has no look of its own: "Pick a group" reads as any other option, ticked and active (`src/ui/Select.tsx:175`; `src/styles.css:3517` has no rule for `[aria-disabled]`, unlike `.host-picker` at `src/styles.css:3288`). Picture `select-option-disabled`.
- Two help-line styles in dialogs: `.hint` (padded on every side, so indented from the labels) in Push, Create pull request and Run workflow, `.field-help` (flush with the labels) in the space dialog and Add project (`src/styles.css:697`, `src/styles.css:2738`). Pictures `push-set-upstream`, `new-pull-initial`, `run-workflow-inputs` against `space-new`.
- Run workflow, when the read fails, shows the error and under it "No workflow of this repository can be run by hand", which is not what happened (`src/shell/RunWorkflowDialog.tsx:104`). Picture `run-workflow-error`.
- The worktree picker's footer has one hint ("↑↓ navigate"); the palette's has three (navigate, run, close) (`src/shell/WorktreePicker.tsx:80`, `src/shell/Palette.tsx:536`). Pictures `picker-list`, `palette-empty`.
- A menu opened at the window's right or bottom edge is kept inside it with no margin: its border and shadow touch the edge (`src/shell/WorktreeMenu.tsx:107`). Pictures `menu-at-right-edge`, `menu-at-bottom-edge`.
- The table's menu and the "Continue in" submenu's rows have no icons, where every other menu item has one (`src/viewer/TableView.tsx:411`, `src/shell/SessionsView.tsx:413`). Pictures `menu-table`, `menu-session-continue-in`.
- A menu opened with the pointer shows no active item until a key is pressed (the first item has the focus, without a mark). Picture `menu-worktree-linked` against `menu-item-focus`.
- The refusal toast has no subject: "in use by fish (1): close its terminals first" does not say what is in use (the service words it the same; `src/transport/mock.ts:1468`). Picture `toast-error`.
- A toast's text breaks a long path anywhere, and three long toasts take a third of the panel's height. Picture `toast-long-stack` (`src/styles.css:4114`).
- With a refused field a dialog grows and moves up (by design, `src/ui/dialogs.ts`); seen in `add-project-refused` against `add-project-initial`.
- On the mock the service always says it runs in WSL ("WSL: Ubuntu"), so Add project shows the WSL / Windows select even with the Mac layout, which the Mac app never shows. Picture `add-project-initial`.
- The connection block's only button always has the focus ring, as the one focusable thing. Pictures `connection-disconnected`, `connection-mismatch`.
- Off a Mac the palette's key chips are long ("Ctrl+Shift+N") and of uneven width down the list; the terminal menu's Clear has none. Pictures `linux-palette-empty`, `linux-menu-terminal-pane`.

## Settings (33.7)

`src/shell/SettingsDialog.tsx` (the dialog, its navigation and search, every section's fields), `src/shell/PluginsSettings.tsx`, and what Settings embeds: `HostsSettings` and `JoinHive` (`src/shell/Hosts.tsx`), `SharingSettings` (`src/shell/Sharing.tsx`), `src/shell/SearchField.tsx`, `src/shell/FolderField.tsx`, `src/ui/Select.tsx`, `src/ui/NumberInput.tsx`. Captured by `e2e/inventory/settings.inv.ts` (macOS layout) and `e2e/inventory/settings-linux.inv.ts` (what differs off a Mac), on `e2e/inventory/settings-kit.ts`.

### The dialog

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-1 | Settings in the window: opened on the last section (Terminal), the search field focused, the backdrop over the app | `/`, ⌘, | [dark](inventory/settings/dialog-window-dark.webp) · [light](inventory/settings/dialog-window-light.webp) |
| settings-2 | Header: the close button hovered | hover "Close (Esc)" | [dark](inventory/settings/dialog-close-hover-dark.webp) · [light](inventory/settings/dialog-close-hover-light.webp) |
| settings-3 | Header: the close button with the keyboard's focus | focus from the keyboard | [dark](inventory/settings/dialog-close-focus-dark.webp) · [light](inventory/settings/dialog-close-focus-light.webp) |
| settings-4 | Footer: "Open settings file" hovered, "Close" at rest | hover | [dark](inventory/settings/dialog-footer-hover-dark.webp) · [light](inventory/settings/dialog-footer-hover-light.webp) |
| settings-5 | Footer: "Close" with the keyboard's focus | focus from the keyboard | [dark](inventory/settings/dialog-footer-focus-dark.webp) · [light](inventory/settings/dialog-footer-focus-light.webp) |
| settings-6 | At 800×500 (the smallest window off a Mac) | viewport 800×500 | [dark](inventory/settings/dialog-800x500-dark.webp) · [light](inventory/settings/dialog-800x500-light.webp) |
| settings-7 | At 640×500 (the smallest macOS window): the navigation's last rows under the footer | viewport 640×500 | [dark](inventory/settings/dialog-640x500-dark.webp) · [light](inventory/settings/dialog-640x500-light.webp) |
| settings-8 | The service's refusal at the top of the section (`settings_failed`) | Accounts → New account named "Default" → Add | [dark](inventory/settings/dialog-refusal-dark.webp) · [light](inventory/settings/dialog-refusal-light.webp) |
| settings-9 | In a remote space: no "Open settings file" in the footer, no theme actions in Appearance | `/?mock=remote`, space "Default · gpu-box", Settings → Appearance | [dark](inventory/settings/dialog-remote-space-dark.webp) · [light](inventory/settings/dialog-remote-space-light.webp) |

### Navigation and search

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-10 | The sections: Terminal selected, the search field focused (as opened) | `/`, ⌘, | [dark](inventory/settings/nav-dark.webp) · [light](inventory/settings/nav-light.webp) |
| settings-11 | A section row hovered (Agents) | hover | [dark](inventory/settings/nav-section-hover-dark.webp) · [light](inventory/settings/nav-section-hover-light.webp) |
| settings-12 | The selected row hovered | hover | [dark](inventory/settings/nav-selected-hover-dark.webp) · [light](inventory/settings/nav-selected-hover-light.webp) |
| settings-13 | A section row with the keyboard's focus (Agents) | focus from the keyboard | [dark](inventory/settings/nav-section-focus-dark.webp) · [light](inventory/settings/nav-section-focus-light.webp) |
| settings-14 | Search "font": the matching fields of every section, the clear button, no section selected | type in "Search settings" | [dark](inventory/settings/search-fields-dark.webp) · [light](inventory/settings/search-fields-light.webp) |
| settings-15 | The search field's clear button hovered | hover "Clear search" | [dark](inventory/settings/search-clear-hover-dark.webp) · [light](inventory/settings/search-clear-hover-light.webp) |
| settings-16 | Search "palette": no field, the one command it finds as a Keyboard row | type "palette" | [dark](inventory/settings/search-commands-dark.webp) · [light](inventory/settings/search-commands-light.webp) |
| settings-17 | Search "terminal": fields, then the commands found | type "terminal" | [dark](inventory/settings/search-fields-and-commands-dark.webp) · [light](inventory/settings/search-fields-and-commands-light.webp) |
| settings-18 | Search "keyboard": the section by its name, every command | type "keyboard" | [dark](inventory/settings/search-keyboard-dark.webp) · [light](inventory/settings/search-keyboard-light.webp) |
| settings-19 | Search with no result: "No setting matches." | type "zzzz" | [dark](inventory/settings/search-none-dark.webp) · [light](inventory/settings/search-none-light.webp) |

### Controls, in each of their states

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-20 | Text field: empty, its placeholder (the theme's font), label and help | `/`, Settings → Terminal, Font family | [dark](inventory/settings/terminal-text-field-empty-dark.webp) · [light](inventory/settings/terminal-text-field-empty-light.webp) |
| settings-21 | Text field: hovered (no change) | hover | [dark](inventory/settings/terminal-text-field-hover-dark.webp) · [light](inventory/settings/terminal-text-field-hover-light.webp) |
| settings-22 | Text field: focused | focus | [dark](inventory/settings/terminal-text-field-focus-dark.webp) · [light](inventory/settings/terminal-text-field-focus-light.webp) |
| settings-23 | Text field: filled | type a font list | [dark](inventory/settings/terminal-text-field-filled-dark.webp) · [light](inventory/settings/terminal-text-field-filled-light.webp) |
| settings-24 | Number field with its stepper: empty | `/`, Settings → Terminal, Font size | [dark](inventory/settings/terminal-number-empty-dark.webp) · [light](inventory/settings/terminal-number-empty-light.webp) |
| settings-25 | Number field: filled | type 14 | [dark](inventory/settings/terminal-number-filled-dark.webp) · [light](inventory/settings/terminal-number-filled-light.webp) |
| settings-26 | Number field: a stepper button hovered | hover "Increase Font size" | [dark](inventory/settings/terminal-number-stepper-hover-dark.webp) · [light](inventory/settings/terminal-number-stepper-hover-light.webp) |
| settings-27 | Number field: focused | focus | [dark](inventory/settings/terminal-number-focus-dark.webp) · [light](inventory/settings/terminal-number-focus-light.webp) |
| settings-28 | Number field at its lowest: the decrease button off | type 8 | [dark](inventory/settings/terminal-number-min-dark.webp) · [light](inventory/settings/terminal-number-min-light.webp) |
| settings-29 | Number field at its highest: the increase button off | type 32 | [dark](inventory/settings/terminal-number-max-dark.webp) · [light](inventory/settings/terminal-number-max-light.webp) |
| settings-30 | Number field past its limit: nothing marks it (the mock keeps 99) | type 99 | [dark](inventory/settings/terminal-number-out-of-range-dark.webp) · [light](inventory/settings/terminal-number-out-of-range-light.webp) |
| settings-31 | Select: closed | `/`, Settings → Terminal, Cursor style | [dark](inventory/settings/terminal-select-dark.webp) · [light](inventory/settings/terminal-select-light.webp) |
| settings-32 | Select: hovered (no change) | hover | [dark](inventory/settings/terminal-select-hover-dark.webp) · [light](inventory/settings/terminal-select-hover-light.webp) |
| settings-33 | Select: the keyboard's focus | focus from the keyboard | [dark](inventory/settings/terminal-select-focus-dark.webp) · [light](inventory/settings/terminal-select-focus-light.webp) |
| settings-34 | Select: open, the current option active and ticked | click | [dark](inventory/settings/terminal-select-open-dark.webp) · [light](inventory/settings/terminal-select-open-light.webp) |
| settings-35 | Select: another option hovered | hover "Underline" | [dark](inventory/settings/terminal-select-option-hover-dark.webp) · [light](inventory/settings/terminal-select-option-hover-light.webp) |
| settings-36 | Select with four options, open (Option as Meta, macOS only) | click | [dark](inventory/settings/terminal-option-as-meta-open-dark.webp) · [light](inventory/settings/terminal-option-as-meta-open-light.webp) |
| settings-37 | Checkbox: off | `/`, Settings → Terminal, Blinking cursor | [dark](inventory/settings/terminal-checkbox-off-dark.webp) · [light](inventory/settings/terminal-checkbox-off-light.webp) |
| settings-38 | Checkbox: hovered (no change) | hover | [dark](inventory/settings/terminal-checkbox-hover-dark.webp) · [light](inventory/settings/terminal-checkbox-hover-light.webp) |
| settings-39 | Checkbox: the keyboard's focus | focus from the keyboard | [dark](inventory/settings/terminal-checkbox-focus-dark.webp) · [light](inventory/settings/terminal-checkbox-focus-light.webp) |
| settings-40 | Checkbox: on | check | [dark](inventory/settings/terminal-checkbox-on-dark.webp) · [light](inventory/settings/terminal-checkbox-on-light.webp) |
| settings-41 | Checkbox with a help line under it (Screen reader) | `/`, Settings → Terminal | [dark](inventory/settings/terminal-checkbox-help-dark.webp) · [light](inventory/settings/terminal-checkbox-help-light.webp) |
| settings-42 | Range slider: hovered | `/`, Settings → Notifications, Alert volume | [dark](inventory/settings/notifications-volume-hover-dark.webp) · [light](inventory/settings/notifications-volume-hover-light.webp) |
| settings-43 | Range slider: the keyboard's focus | focus from the keyboard | [dark](inventory/settings/notifications-volume-focus-dark.webp) · [light](inventory/settings/notifications-volume-focus-light.webp) |
| settings-44 | Range slider at 0 | set 0 | [dark](inventory/settings/notifications-volume-min-dark.webp) · [light](inventory/settings/notifications-volume-min-light.webp) |
| settings-45 | Range slider at 100 | set 100 | [dark](inventory/settings/notifications-volume-max-dark.webp) · [light](inventory/settings/notifications-volume-max-light.webp) |
| settings-46 | Multi-line field: empty with its placeholder, focused | `/`, Settings → Projects, Setup script | [dark](inventory/settings/projects-textarea-focus-dark.webp) · [light](inventory/settings/projects-textarea-focus-light.webp) |
| settings-47 | Multi-line field: three lines | type three commands | [dark](inventory/settings/projects-textarea-filled-dark.webp) · [light](inventory/settings/projects-textarea-filled-light.webp) |

### Terminal

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-48 | The section: font family and size, scrollback, cursor style, blinking cursor, copy on select, Option as Meta | `/`, Settings → Terminal | [dark](inventory/settings/terminal-dark.webp) · [light](inventory/settings/terminal-light.webp) |
| settings-49 | Its end: Screen reader, macOS permissions | scroll to the end | [dark](inventory/settings/terminal-end-dark.webp) · [light](inventory/settings/terminal-end-light.webp) |
| settings-50 | macOS permissions: both granted | `/`, Settings → Terminal | [dark](inventory/settings/terminal-permissions-granted-dark.webp) · [light](inventory/settings/terminal-permissions-granted-light.webp) |
| settings-51 | macOS permissions: an "Open System Settings" link hovered | hover | [dark](inventory/settings/terminal-permissions-link-hover-dark.webp) · [light](inventory/settings/terminal-permissions-link-hover-light.webp) |
| settings-52 | macOS permissions: Screen Recording not granted | `/?mock=denied` | [dark](inventory/settings/terminal-permissions-denied-dark.webp) · [light](inventory/settings/terminal-permissions-denied-light.webp) |

### Appearance

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-53 | The section: Theme with its actions, Diff colors, Layout with no changes | `/`, Settings → Appearance | [dark](inventory/settings/appearance-dark.webp) · [light](inventory/settings/appearance-light.webp) |
| settings-54 | Theme select open: System, Built-in, Your themes (one with a problem), a plugin's | click Theme | [dark](inventory/settings/appearance-theme-open-dark.webp) · [light](inventory/settings/appearance-theme-open-light.webp) |
| settings-55 | Diff colors select open | click Diff colors | [dark](inventory/settings/appearance-diff-colors-open-dark.webp) · [light](inventory/settings/appearance-diff-colors-open-light.webp) |
| settings-56 | Color-blind diff colors chosen | pick "Color-blind (blue and orange)" | [dark](inventory/settings/appearance-diff-colors-color-blind-dark.webp) · [light](inventory/settings/appearance-diff-colors-color-blind-light.webp) |
| settings-57 | Theme: System, with its Dark theme and Light theme selects (the page's colour scheme emulated as the run's theme) | pick System | [dark](inventory/settings/appearance-theme-system-dark.webp) · [light](inventory/settings/appearance-theme-system-light.webp) |
| settings-58 | System's Dark theme select open: the dark themes only | click Dark theme | [dark](inventory/settings/appearance-theme-system-dark-open-dark.webp) · [light](inventory/settings/appearance-theme-system-dark-open-light.webp) |
| settings-59 | A theme of yours (Dusk, shown in both pictures): its file's problem, "4 contrast warnings" closed, "Edit theme" | pick "Dusk (dark)" | [dark](inventory/settings/appearance-theme-yours-dark.webp) · [light](inventory/settings/appearance-theme-yours-light.webp) |
| settings-60 | Its contrast warnings open | click "4 contrast warnings" | [dark](inventory/settings/appearance-theme-warnings-open-dark.webp) · [light](inventory/settings/appearance-theme-warnings-open-light.webp) |
| settings-61 | A theme that can't be used (One Dark, its fallback, in both pictures): the reason in red | pick "Broken (dark, 1 problem)" | [dark](inventory/settings/appearance-theme-unusable-dark.webp) · [light](inventory/settings/appearance-theme-unusable-light.webp) |
| settings-62 | Its toast over the window | same | [dark](inventory/settings/appearance-theme-unusable-toast-dark.webp) · [light](inventory/settings/appearance-theme-unusable-toast-light.webp) |
| settings-63 | New theme…: the name field, Create off, Cancel | click "New theme…" | [dark](inventory/settings/appearance-theme-new-dark.webp) · [light](inventory/settings/appearance-theme-new-light.webp) |
| settings-64 | A name with no letter or digit: Create off and why | type "!!!" | [dark](inventory/settings/appearance-theme-new-invalid-dark.webp) · [light](inventory/settings/appearance-theme-new-invalid-light.webp) |
| settings-65 | A name typed: Create on | type "Night shift" | [dark](inventory/settings/appearance-theme-new-typed-dark.webp) · [light](inventory/settings/appearance-theme-new-typed-light.webp) |
| settings-66 | A setting that names a theme the list does not have: "solarized (missing)" | set in the app's store through the dev server (`useHive.setState`), as the service's message would (the mock refuses such a save) | [dark](inventory/settings/appearance-theme-missing-dark.webp) · [light](inventory/settings/appearance-theme-missing-light.webp) |
| settings-67 | Layout: the changes a plugin made, each with who made it | `/?layout=tidy` | [dark](inventory/settings/appearance-layout-changes-dark.webp) · [light](inventory/settings/appearance-layout-changes-light.webp) |
| settings-68 | Layout: the settings file's problems above the changes | `/?layout=tidy`, `layout.problems` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/appearance-layout-problems-dark.webp) · [light](inventory/settings/appearance-layout-problems-light.webp) |

### Notifications

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-69 | The section: alert volume, Dock bounce, menu bar icon, long commands | `/`, Settings → Notifications | [dark](inventory/settings/notifications-dark.webp) · [light](inventory/settings/notifications-light.webp) |
| settings-70 | Notifications turned off in System Settings: the note and its link, above the fields | `/?mock=denied` | [dark](inventory/settings/notifications-denied-dark.webp) · [light](inventory/settings/notifications-denied-light.webp) |
| settings-71 | The note's link hovered | hover | [dark](inventory/settings/notifications-denied-link-hover-dark.webp) · [light](inventory/settings/notifications-denied-link-hover-light.webp) |

### Agents and Worktrees

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-72 | Agents: silence before waiting, confirm closing, keep the Mac awake | `/`, Settings → Agents | [dark](inventory/settings/agents-dark.webp) · [light](inventory/settings/agents-light.webp) |
| settings-73 | Worktrees: the default base branch, empty ("Current branch") | `/`, Settings → Worktrees | [dark](inventory/settings/worktrees-dark.webp) · [light](inventory/settings/worktrees-light.webp) |
| settings-74 | The default base branch typed | type "develop" | [dark](inventory/settings/worktrees-filled-dark.webp) · [light](inventory/settings/worktrees-filled-light.webp) |

### Accounts

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-75 | The section: Claude accounts (the default one, "Log in…" off with no worktree selected), GitHub accounts, Sessions, Shared | `/`, Settings → Accounts | [dark](inventory/settings/accounts-dark.webp) · [light](inventory/settings/accounts-light.webp) |
| settings-76 | Sessions: "Share sessions between accounts" on | check | [dark](inventory/settings/accounts-sessions-on-dark.webp) · [light](inventory/settings/accounts-sessions-on-light.webp) |
| settings-77 | Shared: "Open folder" hovered | hover | [dark](inventory/settings/accounts-shared-hover-dark.webp) · [light](inventory/settings/accounts-shared-hover-light.webp) |
| settings-78 | New account: the name focused, Add off, Hive makes the folder | click "New account" | [dark](inventory/settings/accounts-new-dark.webp) · [light](inventory/settings/accounts-new-light.webp) |
| settings-79 | New account: named, Add on | type "Work" | [dark](inventory/settings/accounts-new-named-dark.webp) · [light](inventory/settings/accounts-new-named-light.webp) |
| settings-80 | New account with an existing folder: the folder field and the home folder's folders, hidden ones too | check "Use an existing folder" | [dark](inventory/settings/accounts-new-folder-dark.webp) · [light](inventory/settings/accounts-new-folder-light.webp) |
| settings-81 | A folder that is a Claude config folder: the note, "No folders here" | click `.claude-work` | [dark](inventory/settings/accounts-new-folder-claude-dark.webp) · [light](inventory/settings/accounts-new-folder-claude-light.webp) |
| settings-82 | A folder that cannot be opened: the service's error in the list | type `/nowhere/at/all/` | [dark](inventory/settings/accounts-new-folder-empty-dark.webp) · [light](inventory/settings/accounts-new-folder-empty-light.webp) |
| settings-83 | Three accounts: a long folder cut at its start, "Not logged in" badges, "Log in…" on (a worktree is selected), the note that one was just made | select fix-login, add "Work" (a long folder) and "Personal" (by name) | [dark](inventory/settings/accounts-list-dark.webp) · [light](inventory/settings/accounts-list-light.webp) |
| settings-84 | "Log in…" hovered | hover | [dark](inventory/settings/accounts-list-log-in-hover-dark.webp) · [light](inventory/settings/accounts-list-log-in-hover-light.webp) |
| settings-85 | An account's remove button hovered | hover | [dark](inventory/settings/accounts-list-remove-hover-dark.webp) · [light](inventory/settings/accounts-list-remove-hover-light.webp) |
| settings-86 | The default account renamed, its field focused | type "Main" | [dark](inventory/settings/accounts-default-renamed-dark.webp) · [light](inventory/settings/accounts-default-renamed-light.webp) |
| settings-87 | Removing an account whose folder Hive made: the warning, "Also delete its folder", Cancel and the danger button | click remove on "Personal" | [dark](inventory/settings/accounts-remove-dark.webp) · [light](inventory/settings/accounts-remove-light.webp) |
| settings-88 | "Also delete its folder" checked, Remove hovered | check, hover | [dark](inventory/settings/accounts-remove-delete-folder-dark.webp) · [light](inventory/settings/accounts-remove-delete-folder-light.webp) |
| settings-89 | The list and the removal question at 640×600 | viewport 640×600 | [dark](inventory/settings/accounts-640x600-dark.webp) · [light](inventory/settings/accounts-640x600-light.webp) |
| settings-90 | GitHub accounts: gh's own config and its two logins | `/`, Settings → Accounts | [dark](inventory/settings/accounts-gh-dark.webp) · [light](inventory/settings/accounts-gh-light.webp) |
| settings-91 | Add a gh config folder: the folder field | click "Add a gh config folder" | [dark](inventory/settings/accounts-gh-add-dark.webp) · [light](inventory/settings/accounts-gh-add-light.webp) |
| settings-92 | A second gh config folder with its login and its remove button | add `/home/user/.config/gh-work` | [dark](inventory/settings/accounts-gh-folders-dark.webp) · [light](inventory/settings/accounts-gh-folders-light.webp) |
| settings-93 | gh folders with a problem: "Incomplete" (a login whose token is bad) and "Not logged in" ("No account") | `ghAccounts` set in the app's store through the dev server (`useHive.setState`), as the service's message would (the mock's `problem` is always null) | [dark](inventory/settings/accounts-gh-problems-dark.webp) · [light](inventory/settings/accounts-gh-problems-light.webp) |
| settings-94 | Shared: the folder, "Open folder", what it holds | `/`, Settings → Accounts | [dark](inventory/settings/accounts-shared-dark.webp) · [light](inventory/settings/accounts-shared-light.webp) |
| settings-95 | Shared: an empty folder | `shared` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/accounts-shared-none-dark.webp) · [light](inventory/settings/accounts-shared-none-light.webp) |
| settings-96 | Shared: the service's error | `shared` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/accounts-shared-error-dark.webp) · [light](inventory/settings/accounts-shared-error-light.webp) |
| settings-97 | Shared: before the service's answer ("…") | `shared` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/accounts-shared-loading-dark.webp) · [light](inventory/settings/accounts-shared-loading-light.webp) |

### Hosts

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-98 | No host: the alias field (Add host off), "Join someone's Hive", Keep remote terminals | `/`, Settings → Hosts | [dark](inventory/settings/hosts-none-dark.webp) · [light](inventory/settings/hosts-none-light.webp) |
| settings-99 | An alias typed: Add host on | type "build-box" | [dark](inventory/settings/hosts-add-typed-dark.webp) · [light](inventory/settings/hosts-add-typed-light.webp) |
| settings-100 | A host before its first link: "not linked yet" | Add host (the plain mock links to none) | [dark](inventory/settings/hosts-not-linked-dark.webp) · [light](inventory/settings/hosts-not-linked-light.webp) |
| settings-101 | One host, connected | `/?mock=remote`, Settings → Hosts | [dark](inventory/settings/hosts-one-dark.webp) · [light](inventory/settings/hosts-one-light.webp) |
| settings-102 | A row's Test hovered | hover | [dark](inventory/settings/hosts-row-test-hover-dark.webp) · [light](inventory/settings/hosts-row-test-hover-light.webp) |
| settings-103 | A row's remove button hovered | hover | [dark](inventory/settings/hosts-row-remove-hover-dark.webp) · [light](inventory/settings/hosts-row-remove-hover-light.webp) |
| settings-104 | Join someone's Hive: both fields typed, Join on | type "gpu-box" and "alice" | [dark](inventory/settings/hosts-join-typed-dark.webp) · [light](inventory/settings/hosts-join-typed-light.webp) |
| settings-105 | A Hive joined ("connected as Dev (Viewer)") and one that refuses this user, with Reconnect | join alice, then carol | [dark](inventory/settings/hosts-joined-dark.webp) · [light](inventory/settings/hosts-joined-light.webp) |
| settings-106 | Ten hosts in every link state: the filter, the list in its own scrolling box | `/?mock=remote&hosts=10` | [dark](inventory/settings/hosts-ten-dark.webp) · [light](inventory/settings/hosts-ten-light.webp) |
| settings-107 | A row reconnecting, with Reconnect | same | [dark](inventory/settings/hosts-row-reconnecting-dark.webp) · [light](inventory/settings/hosts-row-reconnecting-light.webp) |
| settings-108 | A row of another version: the reason on three lines, "Restart the remote service" | same | [dark](inventory/settings/hosts-row-version-dark.webp) · [light](inventory/settings/hosts-row-version-light.webp) |
| settings-109 | A row refused ("Permission denied (publickey)."), with Reconnect | same | [dark](inventory/settings/hosts-row-refused-dark.webp) · [light](inventory/settings/hosts-row-refused-light.webp) |
| settings-110 | A row's action hovered | hover | [dark](inventory/settings/hosts-row-action-hover-dark.webp) · [light](inventory/settings/hosts-row-action-hover-light.webp) |
| settings-111 | Keep remote terminals (minutes) | same | [dark](inventory/settings/hosts-keep-minutes-dark.webp) · [light](inventory/settings/hosts-keep-minutes-light.webp) |
| settings-112 | Fifty hosts | `/?mock=remote&hosts=50` | [dark](inventory/settings/hosts-many-dark.webp) · [light](inventory/settings/hosts-many-light.webp) |
| settings-113 | The filter with matches | type "build-1" | [dark](inventory/settings/hosts-filter-matches-dark.webp) · [light](inventory/settings/hosts-filter-matches-light.webp) |
| settings-114 | The filter with none: "No host matches." | type "nothing-like-this" | [dark](inventory/settings/hosts-filter-none-dark.webp) · [light](inventory/settings/hosts-filter-none-light.webp) |

### Sharing

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-115 | No remote host yet | `/`, Settings → Sharing | [dark](inventory/settings/sharing-no-host-dark.webp) · [light](inventory/settings/sharing-no-host-light.webp) |
| settings-116 | A host's form as it comes: off, "Pick a group", nobody listed, Save off | `/?mock=remote`, Settings → Sharing | [dark](inventory/settings/sharing-form-dark.webp) · [light](inventory/settings/sharing-form-light.webp) |
| settings-117 | A new person's row: placeholders, Viewer | click "Add person" | [dark](inventory/settings/sharing-person-empty-dark.webp) · [light](inventory/settings/sharing-person-empty-light.webp) |
| settings-118 | A person's row filled | type in its four fields | [dark](inventory/settings/sharing-person-filled-dark.webp) · [light](inventory/settings/sharing-person-filled-light.webp) |
| settings-119 | A person's remove button hovered | hover | [dark](inventory/settings/sharing-person-remove-hover-dark.webp) · [light](inventory/settings/sharing-person-remove-hover-light.webp) |
| settings-120 | A save the service refuses: its reason above Save, the draft kept | Share on with no group, Save | [dark](inventory/settings/sharing-refused-dark.webp) · [light](inventory/settings/sharing-refused-light.webp) |
| settings-121 | Unix group select open (a disabled "Pick a group" first) | click | [dark](inventory/settings/sharing-group-open-dark.webp) · [light](inventory/settings/sharing-group-open-light.webp) |
| settings-122 | A person's Role select open | click | [dark](inventory/settings/sharing-role-open-dark.webp) · [light](inventory/settings/sharing-role-open-light.webp) |
| settings-123 | Changed and ready to save: Save on (the last refusal still shown) | pick a group, a space, a role, add a second person | [dark](inventory/settings/sharing-changed-dark.webp) · [light](inventory/settings/sharing-changed-light.webp) |
| settings-124 | Saved: Save off, no error | Save | [dark](inventory/settings/sharing-saved-dark.webp) · [light](inventory/settings/sharing-saved-light.webp) |
| settings-125 | The form at 640×600 | viewport 640×600 | [dark](inventory/settings/sharing-640x600-dark.webp) · [light](inventory/settings/sharing-640x600-light.webp) |
| settings-126 | With several hosts: the Host select, open | `/?mock=remote&hosts=3` | [dark](inventory/settings/sharing-host-open-dark.webp) · [light](inventory/settings/sharing-host-open-light.webp) |
| settings-127 | A host that is not connected | pick build-03 | [dark](inventory/settings/sharing-not-connected-dark.webp) · [light](inventory/settings/sharing-not-connected-light.webp) |
| settings-128 | A host still asked: "Asking build-03…" | `links` and `sharing` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/sharing-asking-dark.webp) · [light](inventory/settings/sharing-asking-light.webp) |
| settings-129 | "Not shared: …": the host's service could not share as saved | `sharing[host].error` set in the app's store through the dev server (`useHive.setState`), as the service's message would (the mock's is always null) | [dark](inventory/settings/sharing-not-shared-dark.webp) · [light](inventory/settings/sharing-not-shared-light.webp) |
| settings-130 | A host whose Hive cannot be shared | `sharing[host].unavailable` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/sharing-unavailable-dark.webp) · [light](inventory/settings/sharing-unavailable-light.webp) |

### Projects

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-131 | The section: the Project select and its long help, Setup script, Run scripts, Archive script | `/`, Settings → Projects | [dark](inventory/settings/projects-dark.webp) · [light](inventory/settings/projects-light.webp) |
| settings-132 | Its end: the archive script's help | scroll to the end | [dark](inventory/settings/projects-end-dark.webp) · [light](inventory/settings/projects-end-light.webp) |
| settings-133 | Run scripts: the row to add one, Add off | `/`, Settings → Projects | [dark](inventory/settings/projects-run-empty-dark.webp) · [light](inventory/settings/projects-run-empty-light.webp) |
| settings-134 | Run scripts: name and command typed, Add on | type both | [dark](inventory/settings/projects-run-typed-dark.webp) · [light](inventory/settings/projects-run-typed-light.webp) |
| settings-135 | Run scripts: two rows (one command longer than its field) above the row to add | add "dev" and "storybook" | [dark](inventory/settings/projects-run-rows-dark.webp) · [light](inventory/settings/projects-run-rows-light.webp) |
| settings-136 | A run script's remove button hovered | hover | [dark](inventory/settings/projects-run-remove-hover-dark.webp) · [light](inventory/settings/projects-run-remove-hover-light.webp) |
| settings-137 | Project select open: one space, its projects under its name | click Project | [dark](inventory/settings/projects-select-open-dark.webp) · [light](inventory/settings/projects-select-open-light.webp) |
| settings-138 | Project select open with two spaces: a group per space, the current first | new space "Work", add `/home/user/dotfiles`, Settings → Projects | [dark](inventory/settings/projects-select-spaces-dark.webp) · [light](inventory/settings/projects-select-spaces-light.webp) |
| settings-139 | No project: "Add a project to give it scripts." | `/?mock=empty` | [dark](inventory/settings/projects-none-dark.webp) · [light](inventory/settings/projects-none-light.webp) |

### Code intelligence

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-140 | The section: Language servers (found, not found, two for one language), Limits | `/`, Settings → Code intelligence | [dark](inventory/settings/code-dark.webp) · [light](inventory/settings/code-light.webp) |
| settings-141 | Its end: the three limits | scroll to the end | [dark](inventory/settings/code-end-dark.webp) · [light](inventory/settings/code-end-light.webp) |
| settings-142 | A language off, another's diagnostics off | uncheck Rust and "Python diagnostics" | [dark](inventory/settings/code-servers-off-dark.webp) · [light](inventory/settings/code-servers-off-light.webp) |
| settings-143 | Before the service's answer: "Looking for servers…" | `codeServers: null` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/code-servers-looking-dark.webp) · [light](inventory/settings/code-servers-looking-light.webp) |
| settings-144 | Language servers in your projects: none asked yet | `/`, Settings → Plugins | [dark](inventory/settings/code-projects-none-dark.webp) · [light](inventory/settings/code-projects-none-light.webp) |
| settings-145 | A project open: a language allowed, one not, the others from its old answer for all; “Allow” and “Don't allow” each | its `code` and `code_languages` saved through the dialog's own `saveSettings` (dev-server import), then its row opened | [dark](inventory/settings/code-projects-asked-dark.webp) · [light](inventory/settings/code-projects-asked-light.webp) |
| settings-146 | “Don't allow any” hovered | hover | [dark](inventory/settings/code-projects-refuse-hover-dark.webp) · [light](inventory/settings/code-projects-refuse-hover-light.webp) |
| settings-147 | At 640×500: the servers' last column one word wide | viewport 640×500 | [dark](inventory/settings/code-640x500-dark.webp) · [light](inventory/settings/code-640x500-light.webp) |

### Plugins

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-148 | The section: the three actions, then the plugins (one that can't be used, one with code) | `/`, Settings → Plugins | [dark](inventory/settings/plugins-dark.webp) · [light](inventory/settings/plugins-light.webp) |
| settings-149 | Its end: the last plugin | scroll to the end | [dark](inventory/settings/plugins-end-dark.webp) · [light](inventory/settings/plugins-end-light.webp) |
| settings-150 | A plugin copied in by hand: "can't be used", its switch off for good, its problem | `/`, Settings → Plugins | [dark](inventory/settings/plugins-plugin-unusable-dark.webp) · [light](inventory/settings/plugins-plugin-unusable-light.webp) |
| settings-151 | A plugin with code: version, switch on, description, source, permissions (one granted, one not), Log closed, Remove… | same | [dark](inventory/settings/plugins-plugin-dark.webp) · [light](inventory/settings/plugins-plugin-light.webp) |
| settings-152 | A plugin's Remove… hovered | hover | [dark](inventory/settings/plugins-plugin-remove-hover-dark.webp) · [light](inventory/settings/plugins-plugin-remove-hover-light.webp) |
| settings-153 | A plugin's log open | click Log | [dark](inventory/settings/plugins-plugin-log-dark.webp) · [light](inventory/settings/plugins-plugin-log-light.webp) |
| settings-154 | A plugin switched off | uncheck On | [dark](inventory/settings/plugins-plugin-off-dark.webp) · [light](inventory/settings/plugins-plugin-off-light.webp) |
| settings-155 | A data-only plugin: no permissions, no log | `/`, Settings → Plugins | [dark](inventory/settings/plugins-plugin-data-dark.webp) · [light](inventory/settings/plugins-plugin-data-light.webp) |
| settings-156 | Install from folder…: the folder field and its list, Check… off | click "Install from folder…" | [dark](inventory/settings/plugins-install-folder-dark.webp) · [light](inventory/settings/plugins-install-folder-light.webp) |
| settings-157 | A folder typed: Check… on (the mock lists no such folder) | type `/home/mock/plugins/prisma` | [dark](inventory/settings/plugins-install-folder-typed-dark.webp) · [light](inventory/settings/plugins-install-folder-typed-light.webp) |
| settings-158 | The install dialog the answer opens | click "Check…" | [dark](inventory/settings/plugins-install-dialog-dark.webp) · [light](inventory/settings/plugins-install-dialog-light.webp) |
| settings-159 | Install from Git…: URL and Tag empty, Fetch… off | click "Install from Git…" | [dark](inventory/settings/plugins-install-git-dark.webp) · [light](inventory/settings/plugins-install-git-light.webp) |
| settings-160 | URL and tag typed: Fetch… on | type both | [dark](inventory/settings/plugins-install-git-typed-dark.webp) · [light](inventory/settings/plugins-install-git-typed-light.webp) |
| settings-161 | A URL the service refuses: its reason under the actions | Fetch… an `http://` URL | [dark](inventory/settings/plugins-refused-dark.webp) · [light](inventory/settings/plugins-refused-light.webp) |
| settings-162 | A newer tag found: "Update to v1.1.0…" on the plugin's row | click "Check for updates" | [dark](inventory/settings/plugins-update-offered-dark.webp) · [light](inventory/settings/plugins-update-offered-light.webp) |
| settings-163 | The update dialog: what it now also asks | click "Update to v1.1.0…" | [dark](inventory/settings/plugins-update-dialog-dark.webp) · [light](inventory/settings/plugins-update-dialog-light.webp) |
| settings-164 | "Every plugin installed from Git is up to date." | Update, then check again | [dark](inventory/settings/plugins-up-to-date-dark.webp) · [light](inventory/settings/plugins-up-to-date-light.webp) |
| settings-165 | The plugin updated: its new version and the permission it added, granted | same | [dark](inventory/settings/plugins-plugin-updated-dark.webp) · [light](inventory/settings/plugins-plugin-updated-light.webp) |
| settings-166 | "Remove plugin?" | click Remove… | [dark](inventory/settings/plugins-remove-dialog-dark.webp) · [light](inventory/settings/plugins-remove-dialog-light.webp) |
| settings-167 | No plugins installed | remove all three | [dark](inventory/settings/plugins-none-dark.webp) · [light](inventory/settings/plugins-none-light.webp) |
| settings-168 | While checking for updates: "Checking…", off | `plugins.waiting` set in the app's store through the dev server (`useHive.setState`), as the service's message would (the mock answers at once) | [dark](inventory/settings/plugins-checking-dark.webp) · [light](inventory/settings/plugins-checking-light.webp) |
| settings-169 | While fetching: "Fetching and checking the plugin…" | `plugins.waiting` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/plugins-fetching-dark.webp) · [light](inventory/settings/plugins-fetching-light.webp) |
| settings-170 | A check that could not ask a plugin, and a problem of the plugins folder | `plugins.updateProblems` and `.problems` set in the app's store through the dev server (`useHive.setState`), as the service's message would (the mock has neither) | [dark](inventory/settings/plugins-problems-dark.webp) · [light](inventory/settings/plugins-problems-light.webp) |
| settings-171 | An install whose dialog was left: "An install waits for your answer. Review it" | `plugins.reviews` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/plugins-review-waiting-dark.webp) · [light](inventory/settings/plugins-review-waiting-light.webp) |
| settings-172 | A plugin Hive turned off, loaded in development, one permission partly granted, a grammar stopped: "dev", "turned off", "Turn on again" | `plugins.plugins` and `grammarStops` set in the app's store through the dev server (`useHive.setState`), as the service's message would (the mock has no such plugin) | [dark](inventory/settings/plugins-plugin-stopped-dark.webp) · [light](inventory/settings/plugins-plugin-stopped-light.webp) |

### Keyboard

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-173 | The section: its search field, every command with its chords, remove and add buttons | `/`, Settings → Keyboard | [dark](inventory/settings/keyboard-dark.webp) · [light](inventory/settings/keyboard-light.webp) |
| settings-174 | The plugins' commands after Hive's ("No shortcut"), then Fixed keys | scroll | [dark](inventory/settings/keyboard-plugin-commands-dark.webp) · [light](inventory/settings/keyboard-plugin-commands-light.webp) |
| settings-175 | Its end: the fixed keys (macOS' terminal keys among them) | scroll to the end | [dark](inventory/settings/keyboard-fixed-keys-dark.webp) · [light](inventory/settings/keyboard-fixed-keys-light.webp) |
| settings-176 | The search field focused | focus | [dark](inventory/settings/keyboard-search-focus-dark.webp) · [light](inventory/settings/keyboard-search-focus-light.webp) |
| settings-177 | Search "terminal": the commands found, then Fixed keys | type | [dark](inventory/settings/keyboard-search-matches-dark.webp) · [light](inventory/settings/keyboard-search-matches-light.webp) |
| settings-178 | Search by a chord as shown ("⇧⌘P") | type | [dark](inventory/settings/keyboard-search-chord-dark.webp) · [light](inventory/settings/keyboard-search-chord-light.webp) |
| settings-179 | "No command matches." | type "zzzz" | [dark](inventory/settings/keyboard-search-none-dark.webp) · [light](inventory/settings/keyboard-search-none-light.webp) |
| settings-180 | A command's row at rest | `/`, Settings → Keyboard | [dark](inventory/settings/keyboard-row-dark.webp) · [light](inventory/settings/keyboard-row-light.webp) |
| settings-181 | A chord's remove button hovered | hover | [dark](inventory/settings/keyboard-row-remove-hover-dark.webp) · [light](inventory/settings/keyboard-row-remove-hover-light.webp) |
| settings-182 | The add button hovered | hover | [dark](inventory/settings/keyboard-row-add-hover-dark.webp) · [light](inventory/settings/keyboard-row-add-hover-light.webp) |
| settings-183 | A chord's remove button with the keyboard's focus | focus from the keyboard | [dark](inventory/settings/keyboard-row-remove-focus-dark.webp) · [light](inventory/settings/keyboard-row-remove-focus-light.webp) |
| settings-184 | The add button with the keyboard's focus | focus from the keyboard | [dark](inventory/settings/keyboard-row-add-focus-dark.webp) · [light](inventory/settings/keyboard-row-add-focus-light.webp) |
| settings-185 | A command with two default chords | same | [dark](inventory/settings/keyboard-row-two-chords-dark.webp) · [light](inventory/settings/keyboard-row-two-chords-light.webp) |
| settings-186 | Recording: "Press the keys…" | click + | [dark](inventory/settings/keyboard-recording-dark.webp) · [light](inventory/settings/keyboard-recording-light.webp) |
| settings-187 | A key that is no shortcut: the reason under the row | press A | [dark](inventory/settings/keyboard-refused-dark.webp) · [light](inventory/settings/keyboard-refused-light.webp) |
| settings-188 | A second chord recorded: the changed dot, Reset | press ⇧⌘K | [dark](inventory/settings/keyboard-changed-dark.webp) · [light](inventory/settings/keyboard-changed-light.webp) |
| settings-189 | Reset hovered | hover | [dark](inventory/settings/keyboard-reset-hover-dark.webp) · [light](inventory/settings/keyboard-reset-hover-light.webp) |
| settings-190 | A Ctrl chord added: "⌃G no longer reaches the terminal" | press Ctrl+G | [dark](inventory/settings/keyboard-reaches-terminal-dark.webp) · [light](inventory/settings/keyboard-reaches-terminal-light.webp) |
| settings-191 | A chord another command has: the note with "Take it" and "Keep both" | press ⇧⌘M | [dark](inventory/settings/keyboard-conflict-dark.webp) · [light](inventory/settings/keyboard-conflict-light.webp) |
| settings-192 | "Take it" hovered | hover | [dark](inventory/settings/keyboard-conflict-link-hover-dark.webp) · [light](inventory/settings/keyboard-conflict-link-hover-light.webp) |
| settings-193 | Both kept: the warning on the row that runs | click "Keep both" | [dark](inventory/settings/keyboard-conflict-kept-dark.webp) · [light](inventory/settings/keyboard-conflict-kept-light.webp) |
| settings-194 | Both kept: the warning on the row that lost the chord | same | [dark](inventory/settings/keyboard-conflict-other-dark.webp) · [light](inventory/settings/keyboard-conflict-other-light.webp) |
| settings-195 | Every chord removed: "No shortcut", the changed dot, Reset | remove ⌘, from Open settings | [dark](inventory/settings/keyboard-no-shortcut-dark.webp) · [light](inventory/settings/keyboard-no-shortcut-light.webp) |
| settings-196 | With a change: "Reset all" under the list | scroll to it | [dark](inventory/settings/keyboard-reset-all-dark.webp) · [light](inventory/settings/keyboard-reset-all-light.webp) |
| settings-197 | "Reset every shortcut?" | click "Reset all" | [dark](inventory/settings/keyboard-reset-all-dialog-dark.webp) · [light](inventory/settings/keyboard-reset-all-dialog-light.webp) |
| settings-198 | Problems in the settings file, above the search | a keymap with an unknown command and a refused chord, saved through the dialog's own `saveSettings` (dev-server import) | [dark](inventory/settings/keyboard-problems-dark.webp) · [light](inventory/settings/keyboard-problems-light.webp) |

### About

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-199 | The versions and paths | `/`, Settings → About | [dark](inventory/settings/about-dark.webp) · [light](inventory/settings/about-light.webp) |
| settings-200 | No `claude` on PATH, and a git that cannot be used | `diagnostics` set in the app's store through the dev server (`useHive.setState`), as the service's message would (the mock's `git_error` is null) | [dark](inventory/settings/about-problems-dark.webp) · [light](inventory/settings/about-problems-light.webp) |
| settings-201 | Before the service's answer ("…") | `diagnostics: null` set in the app's store through the dev server (`useHive.setState`), as the service's message would | [dark](inventory/settings/about-loading-dark.webp) · [light](inventory/settings/about-loading-light.webp) |

### Off a Mac (`settings-linux.inv.ts`, a Linux user agent)

| # | State | How it is reached on the mock | Picture |
|---|---|---|---|
| settings-202 | Terminal without Option as Meta and macOS permissions | `/`, Ctrl+, | [dark](inventory/settings/linux-terminal-dark.webp) · [light](inventory/settings/linux-terminal-light.webp) |
| settings-203 | Notifications without the Dock bounce and the menu bar icon | Settings → Notifications | [dark](inventory/settings/linux-notifications-dark.webp) · [light](inventory/settings/linux-notifications-light.webp) |
| settings-204 | Agents without "Keep the Mac awake" | Settings → Agents | [dark](inventory/settings/linux-agents-dark.webp) · [light](inventory/settings/linux-agents-light.webp) |
| settings-205 | Keyboard with the chords in words (Ctrl+Shift+P) | Settings → Keyboard | [dark](inventory/settings/linux-keyboard-dark.webp) · [light](inventory/settings/linux-keyboard-light.webp) |
| settings-206 | Its end: the shorter list of fixed keys | scroll to the end | [dark](inventory/settings/linux-keyboard-fixed-keys-dark.webp) · [light](inventory/settings/linux-keyboard-fixed-keys-light.webp) |
| settings-207 | A recorded chord in words, and its note | record Ctrl+Alt+K | [dark](inventory/settings/linux-keyboard-changed-dark.webp) · [light](inventory/settings/linux-keyboard-changed-light.webp) |
| settings-208 | Where the app offers WSL or Windows: the navigation without Hosts and Sharing | `/?mock=choose`, WSL, Ctrl+, | [dark](inventory/settings/linux-service-nav-dark.webp) · [light](inventory/settings/linux-service-nav-light.webp) |
| settings-209 | Terminal there: the Service setting first | same | [dark](inventory/settings/linux-service-dark.webp) · [light](inventory/settings/linux-service-light.webp) |
| settings-210 | Service select open | click | [dark](inventory/settings/linux-service-open-dark.webp) · [light](inventory/settings/linux-service-open-light.webp) |
| settings-211 | "Run Hive on Windows?" | pick Windows | [dark](inventory/settings/linux-service-dialog-dark.webp) · [light](inventory/settings/linux-service-dialog-light.webp) |
| settings-212 | On Windows itself: the Shell setting at the end of Terminal | `/?mock=choose`, switch to Windows | [dark](inventory/settings/linux-shell-dark.webp) · [light](inventory/settings/linux-shell-light.webp) |
| settings-213 | Shell select open | click | [dark](inventory/settings/linux-shell-open-dark.webp) · [light](inventory/settings/linux-shell-open-light.webp) |
| settings-214 | The archive script's help naming the shell | Settings → Projects | [dark](inventory/settings/linux-projects-archive-dark.webp) · [light](inventory/settings/linux-projects-archive-light.webp) |
| settings-215 | A folder field with Windows paths | Accounts → New account → Use an existing folder | [dark](inventory/settings/linux-accounts-new-folder-dark.webp) · [light](inventory/settings/linux-accounts-new-folder-light.webp) |

### Not reachable on the mock

- A setting the service refuses for its value (a number past its range, a bad shell): the mock saves anything, so only the account-name refusal shows the red line at the top (`settings-8`) (`src/shell/SettingsDialog.tsx:2408`)
- About → "Hive service: not connected": a page with no service shows the blocking connection dialog, and Settings does not open over it (`src/shell/SettingsDialog.tsx:1312`)
- About → "Terminals without hooks" with names: the mock has no terminal marked `unhooked` (`src/shell/SettingsDialog.tsx:1317`)
- Reached only by setting the store (said in each row), since the mock answers at once or never sends them: plugins "Checking…" / "Fetching…", a plugin Hive turned off / loaded in development / partly granted, the plugins folder's and the update check's problems, an install left waiting, "Looking for servers…", "Asking <host>…", "Not shared: …" and a Hive that cannot be shared, gh folders' "Incomplete" / "Not logged in", Shared's error and "…", About's "…" and git error, the layout's problems, a missing theme
- Not captured, though the mock has it: Settings inside a Hive joined as a teammate (`/?mock=guest`); only its Hosts row is here (`hosts-joined`)
- Settings has no Updates section and no uninstall entry: nothing to capture for them here

### Looks generic (for 33.2)

- Checkbox: the browser's own box tinted with `accent-color`, in every section and as the plugins' "On" switch (`terminal-checkbox-on`, `plugins-plugin`; `src/styles.css:2825`)
- Range slider: the browser's own track and thumb (`notifications-volume-hover`; `src/styles.css:2886`)
- Disclosures: bare `<details>` with the browser's triangle (`appearance-theme-warnings-open`, `plugins-plugin-log`; `src/shell/SettingsDialog.tsx:957`, `src/shell/PluginsSettings.tsx:331`)
- Multi-line field: a plain textarea with the browser's resize handle (`projects-textarea-filled`; `src/styles.css:3060`)
- Buttons: every action is the same grey "secondary" rectangle, with no order of importance within a section (`plugins`, `accounts`, `appearance`)
- Select: a bordered box with a caret, a plain list with a tick (`terminal-select-open`, `appearance-theme-open`)
- Number stepper: two tiny carets stacked at the field's edge (`terminal-number-filled`)
- Navigation: a plain list of icon + name rows with a grey selected pill; nothing says where a search result lives (`nav`, `search-fields`)
- Badges: thin outlined pills ("Not logged in", "Incomplete") beside bare coloured words ("can't be used", "dev", "turned off") for the same kind of mark (`accounts-list`, `plugins-plugin-stopped`)
- About: a plain label-over-value list in a mostly empty pane (`about`)
- Plugin cards: the only boxed items in Settings, as bordered rectangles holding stacked small text (`plugins`)
- Sections are a single column of label / control / grey help text from top to bottom, with uppercase group headings in some sections only (`terminal`, `accounts`)

### Seen while capturing (for the area's pass)

- At 640×500, the smallest macOS window, the navigation does not fit: its rows squeeze together and the last ones (Plugins, Keyboard, About) sit under the footer, where "Open settings file" takes the pointer; the spec reaches them with a dispatched click (`dialog-640x500`; `.settings-nav`, `src/styles.css:2847`, in `.settings-main`'s `height: min(520px, calc(100vh - 240px))`, `src/styles.css:2844`)
- At 640×500 the language servers' "where" column is one word wide (`code-640x500`; `src/styles.css:6488`)
- At 640 wide the accounts' name fields shrink until the names are cut ("Persor…") (`accounts-640x600`; `.accounts`, `src/styles.css:3121`)
- A checkbox with the keyboard's focus shows no ring (`terminal-checkbox-focus`; `.field input { outline: none }`, `src/styles.css:2663`), and neither does the volume slider (`notifications-volume-focus`; `box-shadow: none`, `src/styles.css:2886`)
- Text fields, selects and checkboxes do not change on hover, while buttons, rows and stepper buttons do (`terminal-text-field-hover`, `terminal-select-hover`, `terminal-checkbox-hover`)
- The stepper's button that is off at a limit looks almost like the one that is on (`terminal-number-min`, `terminal-number-max`), and a number past its limit is not marked in the field (`terminal-number-out-of-range`)
- Plugins → "Check…" and "Fetch…" have no button class: bare text beside a real "Cancel" button, though they are the forms' main action (`plugins-install-folder-typed`, `plugins-install-git-typed`; `src/shell/PluginsSettings.tsx:155`, `:199`)
- "Open settings file" in Appearance → Layout is as wide as the section, unlike every other secondary button and the footer's button of the same name just below it (`appearance`, `appearance-layout-problems`; `src/shell/SettingsDialog.tsx:1120`)
- Sharing: a refusal ("Pick the Unix group your teammates are in") stays after the group is picked, until the next save (`sharing-changed`; `src/shell/Sharing.tsx:202`)
- Keyboard rows: the remove "✕" (14 px bold since 33.1, 15 before) is heavier than the chord it removes and than the small "+" beside it; the chord chips are the smallest text of the dialog (`keyboard-row`, `keyboard-row-two-chords`; `src/shell/SettingsDialog.tsx:1152`)
- Keyboard conflict: "Take it" and "Keep both" are two links with only a space between them, on their own line (`keyboard-conflict`)
- The same remove "✕" is used at the same weight in accounts, hosts, run scripts and people, where it reads as the row's strongest mark (`accounts-list`, `hosts-ten`, `projects-run-rows`, `sharing-person-filled`)
- Hosts: a long link state wraps onto three lines in a narrow column while the row's right half is free (`hosts-row-version`)
- One Light: the plugins' red marks and problems ("can't be used", "hive-plugin.json: there is none", the refusal) look faint on the card (`plugins-plugin-unusable`, `plugins-refused`, `plugins-problems`, light)
- A theme that can't be used: its toast says the same as the red line under the select, at the same moment (`appearance-theme-unusable`, `appearance-theme-unusable-toast`)
- Short sections leave most of the fixed-height pane empty (`agents`, `worktrees`, `about`, `sharing-no-host`)
- A folder that does not exist shows the raw OS error in the list ("cannot open …: No such file or directory (os error 2)") (`accounts-new-folder-empty`, `plugins-install-folder-typed`)
- Dusk (the mock's own theme) makes the help text nearly unreadable; its four contrast warnings say so (`appearance-theme-yours`)

## The flows (33.8)

The paths a user walks end to end, across the whole of `src/` (tree, tab bar, terminals, editor, side panel, dialogs, Settings, title and status bars), one picture after each step, at a fixed clock (2026-12-19 15:00 UTC).
Spec: `e2e/inventory/flows.inv.ts` (on `e2e/inventory/shots.ts`). A flow's first step keeps the whole window; later steps keep only the part that changed (a dialog, a menu with what it hangs from, a toast, a band of the window).

How the steps are counted (the line under each flow): as the spec does them, from the page opened to the end of the flow.
**Clicks** include right-clicks, checkbox ticks and the hover that shows a control; **keys** are single presses (a shortcut, Enter, Esc, an arrow); **typed** counts each text entered once, whatever its length; **waits** are the spec's waits on the service before the next action (a listing, a terminal prompt, a refusal, a dialog closing after its submit, a toast).
Not counted: the harness's own moves (picking the theme back, dismissing a toast so it stays out of the next picture), and the **stand-ins**: commands typed or dispatched only so the mock does what a real agent, host, menu or OS would (`state …`, `write …`, `drop-link`, `limit-link`, `notification-click`, `worktree-remove`, `menu uninstall`, store dispatches), with the clicks made only to type them.

### First run on Windows with WSL: where the service runs (`first-run-choose`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-1 | "Where should Hive run?" over the empty window, WSL focused | `/?mock=choose` | [dark](inventory/flows/first-run-choose-01-where-to-run-dark.webp) · [light](inventory/flows/first-run-choose-01-where-to-run-light.webp) |
| flows-2 | The status bar says "Windows connected" | click "Windows" | [dark](inventory/flows/first-run-choose-02-connected-dark.webp) · [light](inventory/flows/first-run-choose-02-connected-light.webp) |

Steps: 2 · 1 click · 0 keys · 1 wait.

### First run: no project, the first one added, the first agent started (`first-run`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-3 | "No project open" with its "Add project" button | `/?mock=empty` | [dark](inventory/flows/first-run-01-no-project-dark.webp) · [light](inventory/flows/first-run-01-no-project-light.webp) |
| flows-4 | Add project, the home folder listed | click "Add project" in the empty state | [dark](inventory/flows/first-run-02-add-project-home-dark.webp) · [light](inventory/flows/first-run-02-add-project-home-light.webp) |
| flows-5 | `projects` entered: its repositories marked | click `projects` in the folder list | [dark](inventory/flows/first-run-03-folder-entered-dark.webp) · [light](inventory/flows/first-run-03-folder-entered-light.webp) |
| flows-6 | The repository's path in the field | type `shop` (on the mock a click on the repository row enters it and the service then refuses the path, so the name is typed) | [dark](inventory/flows/first-run-04-repository-picked-dark.webp) · [light](inventory/flows/first-run-04-repository-picked-light.webp) |
| flows-7 | `shop` and its worktrees in the tree, nothing selected | Enter | [dark](inventory/flows/first-run-05-project-in-the-tree-dark.webp) · [light](inventory/flows/first-run-05-project-in-the-tree-light.webp) |
| flows-8 | `fix-login` selected: "No terminal in fix-login" and its files | click `fix-login` in the tree | [dark](inventory/flows/first-run-06-worktree-selected-dark.webp) · [light](inventory/flows/first-run-06-worktree-selected-light.webp) |
| flows-9 | The tab bar's "+" menu (Terminal, New file…) | click "+" (New terminal or file) | [dark](inventory/flows/first-run-07-new-tab-menu-dark.webp) · [light](inventory/flows/first-run-07-new-tab-menu-light.webp) |
| flows-10 | A terminal at its prompt | click "Terminal" | [dark](inventory/flows/first-run-08-terminal-open-dark.webp) · [light](inventory/flows/first-run-08-terminal-open-light.webp) |
| flows-11 | The agent detected: a "Claude" row under `fix-login`, the tab's state icon | type `claude`, Enter | [dark](inventory/flows/first-run-09-agent-detected-dark.webp) · [light](inventory/flows/first-run-09-agent-detected-light.webp) |

Steps: 9 · 5 clicks · 2 keys · 2 typed · 6 waits.

### macOS keeps Hive from notifying and from Screen Recording (`first-run-permissions`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-12 | The window: nothing says a permission is missing | `/?mock=denied` | [dark](inventory/flows/first-run-permissions-01-no-sign-in-the-window-dark.webp) · [light](inventory/flows/first-run-permissions-01-no-sign-in-the-window-light.webp) |
| flows-13 | Settings → Notifications: "turned off in System Settings" and its link | ⌘, then click "Notifications" | [dark](inventory/flows/first-run-permissions-02-notifications-off-dark.webp) · [light](inventory/flows/first-run-permissions-02-notifications-off-light.webp) |
| flows-14 | Settings → Terminal → macOS permissions: Screen Recording "Not granted" | click "Terminal", scroll to "macOS permissions" | [dark](inventory/flows/first-run-permissions-03-screen-recording-denied-dark.webp) · [light](inventory/flows/first-run-permissions-03-screen-recording-denied-light.webp) |

Steps: 3 · 2 clicks (and a scroll) · 1 key · 0 waits.

### Hive opened where it was downloaded (`first-run-translocated`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-15 | "Move Hive to Applications": four steps and "Copy command" | `/`, then the `translocated` message put in the store (`apply` of `/src/reduce.ts`), as the app sends it when run from a download | [dark](inventory/flows/first-run-translocated-01-move-to-applications-dark.webp) · [light](inventory/flows/first-run-translocated-01-move-to-applications-light.webp) |

Steps: 1 · 1 click (OK, after the picture) · 0 keys · 0 waits · 1 stand-in.

### Add a project: browse, a refusal, the project in the tree (`add-project`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-16 | The tree before | `/` | [dark](inventory/flows/add-project-01-start-dark.webp) · [light](inventory/flows/add-project-01-start-light.webp) |
| flows-17 | Add project, the home folder listed | click the tree's "Add project" (⇧⌘O) | [dark](inventory/flows/add-project-02-dialog-dark.webp) · [light](inventory/flows/add-project-02-dialog-light.webp) |
| flows-18 | The service refuses: "cannot open /home/user/nowhere: No such file or directory (os error 2)" | type `/home/user/nowhere` over the path, Enter | [dark](inventory/flows/add-project-03-refused-dark.webp) · [light](inventory/flows/add-project-03-refused-light.webp) |
| flows-19 | A repository's path typed, "Add project" enabled | type `/home/user/dotfiles` over the path | [dark](inventory/flows/add-project-04-folder-typed-dark.webp) · [light](inventory/flows/add-project-04-folder-typed-light.webp) |
| flows-20 | `dotfiles` at the end of the tree | Enter | [dark](inventory/flows/add-project-05-added-dark.webp) · [light](inventory/flows/add-project-05-added-light.webp) |

Steps: 5 · 1 click · 2 keys · 2 typed · 3 waits.

### A new project made from Hive: a new folder, git and claude in it (`new-project`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-21 | Add project's "New project": parent folder, name, two ticked boxes | `/`, ⇧⌘O, click "New project" | [dark](inventory/flows/new-project-01-new-project-tab-dark.webp) · [light](inventory/flows/new-project-01-new-project-tab-light.webp) |
| flows-22 | A new folder being named on top of the list | click "New folder", type `clients` | [dark](inventory/flows/new-project-02-new-folder-named-dark.webp) · [light](inventory/flows/new-project-02-new-folder-named-light.webp) |
| flows-23 | Inside `clients/`, the project named, "Create project" enabled | Enter, type `acme` in Name | [dark](inventory/flows/new-project-03-named-dark.webp) · [light](inventory/flows/new-project-03-named-light.webp) |
| flows-24 | `acme` in the tree with its agent, a terminal running claude | click "Create project" | [dark](inventory/flows/new-project-04-created-with-claude-dark.webp) · [light](inventory/flows/new-project-04-created-with-claude-light.webp) |

Steps: 4 · 3 clicks · 2 keys · 2 typed · 3 waits.

### Remove a project: its menu, the question, a refusal while it has terminals (`remove-project`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-25 | The project's menu (New worktree, Remove merged worktrees, Remove project) | `/`, click `refactor-auth`, "+" → Terminal, right-click `api` | [dark](inventory/flows/remove-project-01-project-menu-dark.webp) · [light](inventory/flows/remove-project-01-project-menu-light.webp) |
| flows-26 | "Remove project?" (files stay on disk) | click "Remove project…" | [dark](inventory/flows/remove-project-02-asked-dark.webp) · [light](inventory/flows/remove-project-02-asked-light.webp) |
| flows-27 | Refused: "in use by fish (1): close its terminals first" | click "Remove" | [dark](inventory/flows/remove-project-03-refused-terminals-open-dark.webp) · [light](inventory/flows/remove-project-03-refused-terminals-open-light.webp) |
| flows-28 | `api` gone from the tree | close the toast, click the tab's ×, right-click `api`, "Remove project…", "Remove" | [dark](inventory/flows/remove-project-04-removed-dark.webp) · [light](inventory/flows/remove-project-04-removed-light.webp) |

Steps: 4 · 10 clicks · 0 keys · 3 waits.

### A worktree created with its agent, renamed, then deleted while in use (`worktree`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-29 | The project's menu | `/`, right-click `shop` | [dark](inventory/flows/worktree-01-project-menu-dark.webp) · [light](inventory/flows/worktree-01-project-menu-light.webp) |
| flows-30 | New worktree: name focused, `main` the default base | click "New worktree…" | [dark](inventory/flows/worktree-02-dialog-dark.webp) · [light](inventory/flows/worktree-02-dialog-light.webp) |
| flows-31 | A name refused: 'invalid worktree name "Fix Cart"' | type `Fix Cart` | [dark](inventory/flows/worktree-03-name-refused-dark.webp) · [light](inventory/flows/worktree-03-name-refused-light.webp) |
| flows-32 | Named, based on `origin/release/2.4`: the plan below says so | type `fix-cart` over the name, `release` in the branch filter, ↓ | [dark](inventory/flows/worktree-04-named-and-based-dark.webp) · [light](inventory/flows/worktree-04-named-and-based-light.webp) |
| flows-33 | `fix-cart` selected in the tree with its agent, a terminal running claude | Enter | [dark](inventory/flows/worktree-05-created-with-claude-dark.webp) · [light](inventory/flows/worktree-05-created-with-claude-light.webp) |
| flows-34 | The worktree's menu | right-click `fix-cart` | [dark](inventory/flows/worktree-06-worktree-menu-dark.webp) · [light](inventory/flows/worktree-06-worktree-menu-light.webp) |
| flows-35 | Rename worktree, the new name typed | click "Rename…", type `fix-cart-total` | [dark](inventory/flows/worktree-07-rename-dialog-dark.webp) · [light](inventory/flows/worktree-07-rename-dialog-light.webp) |
| flows-36 | Refused in use: "in use by fish (1)…", Rename disabled | click "Rename" | [dark](inventory/flows/worktree-08-rename-refused-in-use-dark.webp) · [light](inventory/flows/worktree-08-rename-refused-in-use-light.webp) |
| flows-37 | `fix-cart-total` in the tree | Esc, click the tab's ×, right-click `fix-cart`, "Rename…", type `fix-cart-total` again, "Rename" | [dark](inventory/flows/worktree-09-renamed-dark.webp) · [light](inventory/flows/worktree-09-renamed-light.webp) |
| flows-38 | Delete worktree asked, Cancel focused | click `fix-cart-total`, "+" → Terminal, right-click it, "Delete…" | [dark](inventory/flows/worktree-10-delete-asked-dark.webp) · [light](inventory/flows/worktree-10-delete-asked-light.webp) |
| flows-39 | Refused in use, "Delete anyway" offered in place | click "Delete" | [dark](inventory/flows/worktree-11-delete-refused-in-use-dark.webp) · [light](inventory/flows/worktree-11-delete-refused-in-use-light.webp) |
| flows-40 | The worktree gone; its terminal's tab stays, named by its path | click "Delete anyway" | [dark](inventory/flows/worktree-12-deleted-its-tab-stays-dark.webp) · [light](inventory/flows/worktree-12-deleted-its-tab-stays-light.webp) |

Steps: 12 · 16 clicks · 3 keys · 5 typed · 8 waits.

### Follow an agent: it asks, the bell and F8 lead to it, it is answered and finishes (`follow-agent`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-41 | Two agents working (`fix-login`, `feat-checkout`), the user in `main`'s terminal | `/`; in `fix-login` and in `feat-checkout`: click the worktree, "+" → Terminal, `claude` Enter, a prompt Enter; then click `main`, "+" → Terminal | [dark](inventory/flows/follow-agent-01-two-agents-working-dark.webp) · [light](inventory/flows/follow-agent-01-two-agents-working-light.webp) |
| flows-42 | `fix-login`'s agent waits for permission: its row turns yellow, the bell counts 1 | stand-in `state waiting_permission` typed in its terminal, then click `main` | [dark](inventory/flows/follow-agent-02-an-agent-asks-dark.webp) · [light](inventory/flows/follow-agent-02-an-agent-asks-light.webp) |
| flows-43 | The inbox: the agent's row and its alert | click the bell | [dark](inventory/flows/follow-agent-03-inbox-open-dark.webp) · [light](inventory/flows/follow-agent-03-inbox-open-light.webp) |
| flows-44 | The inbox closed: the count is gone | Esc | [dark](inventory/flows/follow-agent-04-inbox-closed-count-gone-dark.webp) · [light](inventory/flows/follow-agent-04-inbox-closed-count-gone-light.webp) |
| flows-45 | The waiting agent selected, its terminal shown | F8 | [dark](inventory/flows/follow-agent-05-f8-shows-its-terminal-dark.webp) · [light](inventory/flows/follow-agent-05-f8-shows-its-terminal-light.webp) |
| flows-46 | Answered: working again | click the terminal, type `yes`, Enter | [dark](inventory/flows/follow-agent-06-answered-working-again-dark.webp) · [light](inventory/flows/follow-agent-06-answered-working-again-light.webp) |
| flows-47 | It finished while the user is elsewhere: "waiting for you", the bell counts 1 | stand-in `state waiting_you`, then click `main` | [dark](inventory/flows/follow-agent-07-it-finished-dark.webp) · [light](inventory/flows/follow-agent-07-it-finished-light.webp) |
| flows-48 | The system notification clicked: the agent's terminal shown | stand-in `notification-click` (the OS banner's click) | [dark](inventory/flows/follow-agent-08-notification-clicked-dark.webp) · [light](inventory/flows/follow-agent-08-notification-clicked-light.webp) |

Steps: 8 · 13 clicks · 7 keys · 5 typed · 8 waits · 3 stand-ins.

### Agents in every state: the pending ones walked with F8 and from the bell (`follow-states`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-49 | Twelve agents and subagents in every state, the bell counts 3 | `/?mock=states` | [dark](inventory/flows/follow-states-01-every-state-dark.webp) · [light](inventory/flows/follow-states-01-every-state-light.webp) |
| flows-50 | The first pending agent selected ("waiting for permission") | F8 | [dark](inventory/flows/follow-states-02-f8-first-pending-dark.webp) · [light](inventory/flows/follow-states-02-f8-first-pending-light.webp) |
| flows-51 | The next one ("waiting for you") | F8 | [dark](inventory/flows/follow-states-03-f8-next-pending-dark.webp) · [light](inventory/flows/follow-states-03-f8-next-pending-light.webp) |
| flows-52 | The inbox lists the three | click the bell | [dark](inventory/flows/follow-states-04-inbox-lists-them-dark.webp) · [light](inventory/flows/follow-states-04-inbox-lists-them-light.webp) |
| flows-53 | Its third item selects the agent in error | click the third item | [dark](inventory/flows/follow-states-05-inbox-item-goes-to-it-dark.webp) · [light](inventory/flows/follow-states-05-inbox-item-goes-to-it-light.webp) |
| flows-54 | `shop` collapsed: its row shows the most urgent state | click "Collapse shop" | [dark](inventory/flows/follow-states-06-collapsed-project-shows-most-urgent-dark.webp) · [light](inventory/flows/follow-states-06-collapsed-project-shows-most-urgent-light.webp) |

Steps: 6 · 3 clicks · 2 keys · 0 waits.

### A file opened, edited, saved; then an agent writes under unsaved edits (`edit-file`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-55 | The worktree's files in the side panel | `/`, click `fix-login` | [dark](inventory/flows/edit-file-01-files-of-the-worktree-dark.webp) · [light](inventory/flows/edit-file-01-files-of-the-worktree-light.webp) |
| flows-56 | `README.md` open in a tab | click `README.md` in Files | [dark](inventory/flows/edit-file-02-file-open-dark.webp) · [light](inventory/flows/edit-file-02-file-open-light.webp) |
| flows-57 | Edited: the tab's dot, Save enabled | click the first line, ⌘Home, type `// edited` and a new line | [dark](inventory/flows/edit-file-03-edited-unsaved-dark.webp) · [light](inventory/flows/edit-file-03-edited-unsaved-light.webp) |
| flows-58 | Saved: the dot back to ×, Save disabled | ⌘S | [dark](inventory/flows/edit-file-04-saved-dark.webp) · [light](inventory/flows/edit-file-04-saved-light.webp) |
| flows-59 | "Changed on disk." with Reload, Keep mine, View diff | click the first line, End, type ` and mine`; stand-in `write README.md the agent's text` in a new terminal ("+" → Terminal), then click the `README.md` tab | [dark](inventory/flows/edit-file-05-changed-on-disk-dark.webp) · [light](inventory/flows/edit-file-05-changed-on-disk-light.webp) |
| flows-60 | Mine against the disk's, inline | click "View diff" | [dark](inventory/flows/edit-file-06-mine-against-the-disk-dark.webp) · [light](inventory/flows/edit-file-06-mine-against-the-disk-light.webp) |
| flows-61 | Mine kept, the banner gone | click "Keep mine" | [dark](inventory/flows/edit-file-07-kept-mine-dark.webp) · [light](inventory/flows/edit-file-07-kept-mine-light.webp) |
| flows-62 | "Discard changes?", Cancel focused | click the tab's dot (Close file, unsaved changes) | [dark](inventory/flows/edit-file-08-close-asks-dark.webp) · [light](inventory/flows/edit-file-08-close-asks-light.webp) |
| flows-63 | The file's tab gone | click "Discard" | [dark](inventory/flows/edit-file-09-discarded-dark.webp) · [light](inventory/flows/edit-file-09-discarded-light.webp) |

Steps: 9 · 8 clicks · 3 keys · 2 typed · 3 waits · 1 stand-in (with 3 clicks).

### An agent's changes reviewed, commented, committed, pushed and sent as a pull request (`review`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-64 | `feat-checkout`'s agent has finished ("waiting for you") | `/`; click `feat-checkout`, "+" → Terminal, `claude` Enter, `add the shipping step` Enter; stand-ins: bracketed paste turned on, `state waiting_you` | [dark](inventory/flows/review-01-agent-finished-dark.webp) · [light](inventory/flows/review-01-agent-finished-light.webp) |
| flows-65 | Diff: 2 files changed, "0 of 2 seen", the commit box | click the side panel's "Diff" | [dark](inventory/flows/review-02-changes-listed-dark.webp) · [light](inventory/flows/review-02-changes-listed-light.webp) |
| flows-66 | A file's diff open beside the list | click `src`, `checkout`, `CheckoutSummary.tsx` | [dark](inventory/flows/review-03-file-diff-dark.webp) · [light](inventory/flows/review-03-file-diff-light.webp) |
| flows-67 | Marked seen: "1 of 2 seen" | tick "Seen" | [dark](inventory/flows/review-04-marked-seen-dark.webp) · [light](inventory/flows/review-04-marked-seen-light.webp) |
| flows-68 | A comment being written on line 2 | click an added line, ⇧⌘←, ⇧⌘M, type `keep the total in cents` | [dark](inventory/flows/review-05-comment-being-written-dark.webp) · [light](inventory/flows/review-05-comment-being-written-light.webp) |
| flows-69 | The comment kept: the line marked | Enter | [dark](inventory/flows/review-06-comment-kept-dark.webp) · [light](inventory/flows/review-06-comment-kept-light.webp) |
| flows-70 | Comments: one open | click "Comments" | [dark](inventory/flows/review-07-comments-listed-dark.webp) · [light](inventory/flows/review-07-comments-listed-light.webp) |
| flows-71 | The comment in the agent's prompt, the terminal focused | click "Send all open (1)" | [dark](inventory/flows/review-08-sent-to-the-agent-dark.webp) · [light](inventory/flows/review-08-sent-to-the-agent-light.webp) |
| flows-72 | Both files staged, a message written | click "Diff", tick both Stage boxes, type `Add the shipping step` | [dark](inventory/flows/review-09-staged-with-a-message-dark.webp) · [light](inventory/flows/review-09-staged-with-a-message-light.webp) |
| flows-73 | "Commit?" | click "Commit" | [dark](inventory/flows/review-10-commit-asked-dark.webp) · [light](inventory/flows/review-10-commit-asked-light.webp) |
| flows-74 | "Committed" toast | click "Commit" in the question | [dark](inventory/flows/review-11-committed-dark.webp) · [light](inventory/flows/review-11-committed-light.webp) |
| flows-75 | Push: to `origin/worktree-feat-checkout`, made its upstream | click "Push…" | [dark](inventory/flows/review-12-push-asked-dark.webp) · [light](inventory/flows/review-12-push-asked-light.webp) |
| flows-76 | "Pushed …" toast | click "Push" | [dark](inventory/flows/review-13-pushed-dark.webp) · [light](inventory/flows/review-13-pushed-light.webp) |
| flows-77 | PRs: "Create pull request from …" | click "PRs" | [dark](inventory/flows/review-14-pull-requests-dark.webp) · [light](inventory/flows/review-14-pull-requests-light.webp) |
| flows-78 | Create pull request, title and description written | click "Create pull request from …", type the title and the description | [dark](inventory/flows/review-15-pull-request-written-dark.webp) · [light](inventory/flows/review-15-pull-request-written-light.webp) |
| flows-79 | #23 listed on top, "Opened pull request #23" toast | click "Create" | [dark](inventory/flows/review-16-pull-request-listed-dark.webp) · [light](inventory/flows/review-16-pull-request-listed-light.webp) |
| flows-80 | The pull request's details | click it in the list | [dark](inventory/flows/review-17-pull-request-details-dark.webp) · [light](inventory/flows/review-17-pull-request-details-light.webp) |
| flows-81 | Actions: the branch's runs | click "Actions" | [dark](inventory/flows/review-18-its-runs-dark.webp) · [light](inventory/flows/review-18-its-runs-light.webp) |

Steps: 18 · 23 clicks · 5 keys · 6 typed · 12 waits · 2 stand-ins.

### A remote host: added in Settings, its space shown, a terminal there, the link dropping (`remote`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-82 | One host linked: "1 host" in the status bar | `/?mock=remote` | [dark](inventory/flows/remote-01-one-host-linked-dark.webp) · [light](inventory/flows/remote-01-one-host-linked-light.webp) |
| flows-83 | Settings → Hosts: `gpu-box` connected | ⌘, then click "Hosts" | [dark](inventory/flows/remote-02-settings-hosts-dark.webp) · [light](inventory/flows/remote-02-settings-hosts-light.webp) |
| flows-84 | `lab` added and unreachable: ssh's words; "1 of 2 hosts down" | type `lab` in Host alias, click "Add host" | [dark](inventory/flows/remote-03-host-added-unreachable-dark.webp) · [light](inventory/flows/remote-03-host-added-unreachable-light.webp) |
| flows-85 | The space switcher lists "Default · gpu-box" | click "Remove lab", Esc, click the space switcher | [dark](inventory/flows/remote-04-switcher-lists-the-host-dark.webp) · [light](inventory/flows/remote-04-switcher-lists-the-host-light.webp) |
| flows-86 | The host's projects (`models`) | click "Default · gpu-box" | [dark](inventory/flows/remote-05-the-hosts-projects-dark.webp) · [light](inventory/flows/remote-05-the-hosts-projects-light.webp) |
| flows-87 | A terminal on the host | click `main`, "+" → Terminal, type `echo up`, Enter | [dark](inventory/flows/remote-06-a-terminal-there-dark.webp) · [light](inventory/flows/remote-06-a-terminal-there-light.webp) |
| flows-88 | The link dropped: tree banner, dimmed terminal, "1 host down" | stand-in `drop-link` | [dark](inventory/flows/remote-07-link-dropped-dark.webp) · [light](inventory/flows/remote-07-link-dropped-light.webp) |
| flows-89 | The hosts popover: "reconnecting since 0s", Reconnect | click the status bar's hosts item | [dark](inventory/flows/remote-08-hosts-popover-dark.webp) · [light](inventory/flows/remote-08-hosts-popover-light.webp) |
| flows-90 | Linked again | click "Reconnect gpu-box", Esc | [dark](inventory/flows/remote-09-linked-again-dark.webp) · [light](inventory/flows/remote-09-linked-again-light.webp) |

Steps: 9 · 10 clicks · 4 keys · 2 typed · 6 waits · 1 stand-in.

### A teammate's Hive joined from Settings; one that refuses says so (`remote-join`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-91 | "Join someone's Hive" filled: `gpu-box`, `alice` | `/?mock=remote`, ⌘, click "Hosts", type the alias and the login name, scroll to them | [dark](inventory/flows/remote-join-01-join-form-filled-dark.webp) · [light](inventory/flows/remote-join-01-join-form-filled-light.webp) |
| flows-92 | `alice@gpu-box` connected, "2 hosts" | click "Join" | [dark](inventory/flows/remote-join-02-joined-dark.webp) · [light](inventory/flows/remote-join-02-joined-light.webp) |
| flows-93 | `carol@gpu-box`: "carol's Hive on gpu-box refused you" | type `gpu-box` and `carol`, click "Join" | [dark](inventory/flows/remote-join-03-refused-dark.webp) · [light](inventory/flows/remote-join-03-refused-light.webp) |

Steps: 3 · 3 clicks (and a scroll) · 1 key · 4 typed · 2 waits.

### On a teammate's Hive as a viewer (`guest-viewer`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-94 | Joined: "2 hosts" | `/?mock=guest` | [dark](inventory/flows/guest-viewer-01-joined-dark.webp) · [light](inventory/flows/guest-viewer-01-joined-light.webp) |
| flows-95 | The switcher lists "Default · alice@gpu-box" | click the space switcher | [dark](inventory/flows/guest-viewer-02-switcher-dark.webp) · [light](inventory/flows/guest-viewer-02-switcher-light.webp) |
| flows-96 | Her space: `web`, her terminals, "Dev · Viewer on alice's Hive" | click "Default · alice@gpu-box" | [dark](inventory/flows/guest-viewer-03-her-space-dark.webp) · [light](inventory/flows/guest-viewer-03-her-space-light.webp) |
| flows-97 | A worktree's menu for a viewer: "Copy path" only | right-click `redesign` | [dark](inventory/flows/guest-viewer-04-what-the-role-may-do-dark.webp) · [light](inventory/flows/guest-viewer-04-what-the-role-may-do-light.webp) |
| flows-98 | Her Hive refuses a request: "Your role (Viewer) does not allow list_scripts" | Esc; stand-in: `transport.listScripts` called from the page, as an app menu would | [dark](inventory/flows/guest-viewer-05-refused-by-her-hive-dark.webp) · [light](inventory/flows/guest-viewer-05-refused-by-her-hive-light.webp) |
| flows-99 | Her comment names this user: the inbox's "alice mentioned you in README.md:1" | click "Comments", click the bell | [dark](inventory/flows/guest-viewer-06-mentioned-in-a-comment-dark.webp) · [light](inventory/flows/guest-viewer-06-mentioned-in-a-comment-light.webp) |
| flows-100 | `README.md` open at the comment's line | click the mention | [dark](inventory/flows/guest-viewer-07-the-comments-line-dark.webp) · [light](inventory/flows/guest-viewer-07-the-comments-line-light.webp) |

Steps: 7 · 6 clicks · 1 key · 2 waits · 1 stand-in.

### On a teammate's Hive as a collaborator (`guest-collaborator`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-101 | Joined: "2 hosts" | `/?mock=guest&role=collaborator` | [dark](inventory/flows/guest-collaborator-01-joined-dark.webp) · [light](inventory/flows/guest-collaborator-01-joined-light.webp) |
| flows-102 | The switcher lists her space | click the space switcher | [dark](inventory/flows/guest-collaborator-02-switcher-dark.webp) · [light](inventory/flows/guest-collaborator-02-switcher-light.webp) |
| flows-103 | Her space: "Dev · Collaborator on alice's Hive" in the status bar | click "Default · alice@gpu-box" | [dark](inventory/flows/guest-collaborator-03-her-space-dark.webp) · [light](inventory/flows/guest-collaborator-03-her-space-light.webp) |
| flows-104 | A worktree's menu for a collaborator | right-click `redesign` | [dark](inventory/flows/guest-collaborator-04-what-the-role-may-do-dark.webp) · [light](inventory/flows/guest-collaborator-04-what-the-role-may-do-light.webp) |
| flows-105 | A terminal on her Hive, focused | click "New terminal here" | [dark](inventory/flows/guest-collaborator-05-a-terminal-on-her-hive-dark.webp) · [light](inventory/flows/guest-collaborator-05-a-terminal-on-her-hive-light.webp) |
| flows-106 | Her Hive dropped this app past a cap: toast, banner, "1 of 2 hosts down" | stand-in `limit-link` | [dark](inventory/flows/guest-collaborator-06-dropped-past-a-cap-dark.webp) · [light](inventory/flows/guest-collaborator-06-dropped-past-a-cap-light.webp) |
| flows-107 | The hosts popover: "dropped, reconnecting since …" | click the status bar's hosts item | [dark](inventory/flows/guest-collaborator-07-hosts-popover-dark.webp) · [light](inventory/flows/guest-collaborator-07-hosts-popover-light.webp) |
| flows-108 | Linked again: "2 hosts" | click "Reconnect alice@gpu-box", Esc | [dark](inventory/flows/guest-collaborator-08-linked-again-dark.webp) · [light](inventory/flows/guest-collaborator-08-linked-again-light.webp) |

Steps: 8 · 6 clicks · 1 key · 3 waits · 1 stand-in.

### A shared terminal watched, asked for, driven and handed over (`shared-terminal`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-109 | Shared terminals in the tree ("Terminal N · alice") | `/?mock=shared` | [dark](inventory/flows/shared-terminal-01-shared-terminals-in-the-tree-dark.webp) · [light](inventory/flows/shared-terminal-01-shared-terminals-in-the-tree-light.webp) |
| flows-110 | Watched read-only: "120×40 · Alice" | click alice's terminal row | [dark](inventory/flows/shared-terminal-02-watched-read-only-dark.webp) · [light](inventory/flows/shared-terminal-02-watched-read-only-light.webp) |
| flows-111 | A key says who drives: "Alice is driving · Ask to drive" | click the terminal, type `x` | [dark](inventory/flows/shared-terminal-03-a-key-says-who-drives-dark.webp) · [light](inventory/flows/shared-terminal-03-a-key-says-who-drives-light.webp) |
| flows-112 | "You are driving · Give back" | click "Ask to drive" | [dark](inventory/flows/shared-terminal-04-handed-over-driving-dark.webp) · [light](inventory/flows/shared-terminal-04-handed-over-driving-light.webp) |
| flows-113 | "Bob asks to drive · Hand over · Ignore" | click the terminal, type `echo mine` | [dark](inventory/flows/shared-terminal-05-someone-asks-to-drive-dark.webp) · [light](inventory/flows/shared-terminal-05-someone-asks-to-drive-light.webp) |
| flows-114 | Handed over: the tab says "bob is typing" | click "Hand over" | [dark](inventory/flows/shared-terminal-06-handed-to-them-dark.webp) · [light](inventory/flows/shared-terminal-06-handed-to-them-light.webp) |

Steps: 6 · 5 clicks · 0 keys · 2 typed · 2 waits.

### The service's connection lost: the block, and Reconnect (`recover-disconnected`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-115 | "Lost the connection to the hive service", Reconnect focused | `/?mock=disconnected` | [dark](inventory/flows/recover-disconnected-01-connection-lost-dark.webp) · [light](inventory/flows/recover-disconnected-01-connection-lost-light.webp) |
| flows-116 | The same block again (the mock fails the same way) | click "Reconnect" | [dark](inventory/flows/recover-disconnected-02-reconnect-failed-again-dark.webp) · [light](inventory/flows/recover-disconnected-02-reconnect-failed-again-light.webp) |

Steps: 2 · 1 click · 0 keys · 1 wait.

### The app and the service at different versions (`recover-mismatch`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-117 | "The app and the hive service versions differ": both versions, the `pkill` command, Reconnect | `/?mock=mismatch` | [dark](inventory/flows/recover-mismatch-01-version-mismatch-dark.webp) · [light](inventory/flows/recover-mismatch-01-version-mismatch-light.webp) |

Steps: 1 · 0 clicks · 0 keys · 0 waits (the fix is a command run outside Hive).

### An update offered: asked while an agent runs, and an install that fails (`recover-update`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-118 | "Restart to update to v9.9.9" in the title bar | `/?mock=update` | [dark](inventory/flows/recover-update-01-update-offered-dark.webp) · [light](inventory/flows/recover-update-01-update-offered-light.webp) |
| flows-119 | "Update Hive?" with an agent running, Cancel focused | click `fix-login`, "+" → Terminal, `claude` Enter, a prompt Enter; click the update button | [dark](inventory/flows/recover-update-02-asked-while-an-agent-runs-dark.webp) · [light](inventory/flows/recover-update-02-asked-while-an-agent-runs-light.webp) |
| flows-120 | "Update failed: mock: nothing to install"; the button enabled again | click "Update and restart" | [dark](inventory/flows/recover-update-03-install-failed-dark.webp) · [light](inventory/flows/recover-update-03-install-failed-light.webp) |

Steps: 3 · 5 clicks · 2 keys · 2 typed · 4 waits.

### A terminal whose shell exited, and a worktree removed under its open tab (`recover-terminal`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-121 | The shell exited: the tab's "exited" badge | `/`, click `fix-login`, "+" → Terminal, type `exit`, Enter | [dark](inventory/flows/recover-terminal-01-shell-exited-dark.webp) · [light](inventory/flows/recover-terminal-01-shell-exited-light.webp) |
| flows-122 | Its tab's menu (Split right, Pin tab, Close terminal) | right-click the tab | [dark](inventory/flows/recover-terminal-02-its-tab-menu-dark.webp) · [light](inventory/flows/recover-terminal-02-its-tab-menu-light.webp) |
| flows-123 | Closed: "No terminal in fix-login" | Esc, click the tab's × | [dark](inventory/flows/recover-terminal-03-closed-no-terminal-dark.webp) · [light](inventory/flows/recover-terminal-03-closed-no-terminal-light.webp) |
| flows-124 | A new terminal | click "New terminal" in the empty state | [dark](inventory/flows/recover-terminal-04-a-new-terminal-dark.webp) · [light](inventory/flows/recover-terminal-04-a-new-terminal-light.webp) |
| flows-125 | The worktree removed outside Hive: gone from the tree, its tab stays, named by its path | stand-in `worktree-remove fix-login` | [dark](inventory/flows/recover-terminal-05-worktree-removed-tab-stays-dark.webp) · [light](inventory/flows/recover-terminal-05-worktree-removed-tab-stays-light.webp) |

Steps: 5 · 6 clicks · 2 keys · 1 typed · 3 waits · 1 stand-in.

### Quitting while an agent works (`quit`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-126 | "Close Hive?": "1 agent is running.", Cancel focused | `/`, click `fix-login`, "+" → Terminal, `claude` Enter, a prompt Enter; ⌘Q (sent as the app's close request, `windowAction("close")` of `/src/window.ts`) | [dark](inventory/flows/quit-01-close-asked-dark.webp) · [light](inventory/flows/quit-01-close-asked-light.webp) |

Steps: 1 · 3 clicks · 3 keys · 2 typed · 3 waits.

### Uninstalling Hive from the app menu (`uninstall`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-127 | "Uninstall Hive?": what goes to the Trash, "1 terminal is open" | `/`, click `fix-login`, "+" → Terminal; stand-in `menu uninstall` (the app menu's "Uninstall Hive…") | [dark](inventory/flows/uninstall-01-what-goes-dark.webp) · [light](inventory/flows/uninstall-01-what-goes-light.webp) |
| flows-128 | The Claude account folders listed too | tick "Also remove the Claude account folders Hive made" | [dark](inventory/flows/uninstall-02-accounts-too-dark.webp) · [light](inventory/flows/uninstall-02-accounts-too-light.webp) |
| flows-129 | Keeping the data: the list shrinks, the `/logout` note | tick "Keep my settings, spaces and accounts" | [dark](inventory/flows/uninstall-03-keeping-the-data-dark.webp) · [light](inventory/flows/uninstall-03-keeping-the-data-light.webp) |

Steps: 3 · 5 clicks · 0 keys · 2 waits · 1 stand-in.

### A new space with its own Claude account (`spaces`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-130 | The space switcher open, "New space…" at its end | `/`, click `fix-login`, "+" → Terminal, click the space switcher | [dark](inventory/flows/spaces-01-switcher-dark.webp) · [light](inventory/flows/spaces-01-switcher-light.webp) |
| flows-131 | New space: name and git email filled | click "New space…", type `Work` and `me@work.example` | [dark](inventory/flows/spaces-02-new-space-dialog-dark.webp) · [light](inventory/flows/spaces-02-new-space-dialog-light.webp) |
| flows-132 | In `Work`: "No projects" | Enter | [dark](inventory/flows/spaces-03-new-space-empty-dark.webp) · [light](inventory/flows/spaces-03-new-space-empty-light.webp) |
| flows-133 | Settings → Accounts, a new account named | ⌘, click "Accounts", "New account", type `Work` | [dark](inventory/flows/spaces-04-settings-new-account-dark.webp) · [light](inventory/flows/spaces-04-settings-new-account-light.webp) |
| flows-134 | "Work is made: log in to it.", "Not logged in" | click "Add" | [dark](inventory/flows/spaces-05-account-made-log-in-dark.webp) · [light](inventory/flows/spaces-05-account-made-log-in-light.webp) |
| flows-135 | The status bar names the space's account ("Default") | Esc | [dark](inventory/flows/spaces-06-status-bar-names-the-account-dark.webp) · [light](inventory/flows/spaces-06-status-bar-names-the-account-light.webp) |
| flows-136 | Edit space, the Claude account list open | click "Default" in the status bar, click the "Claude account" select | [dark](inventory/flows/spaces-07-edit-space-account-list-dark.webp) · [light](inventory/flows/spaces-07-edit-space-account-list-light.webp) |
| flows-137 | The status bar: "Work", no usage yet | click "Work", click "Save" | [dark](inventory/flows/spaces-08-account-changed-no-usage-yet-dark.webp) · [light](inventory/flows/spaces-08-account-changed-no-usage-yet-light.webp) |
| flows-138 | Back in `Default`: its place, its tab and its usage as left | click the space switcher, "Default" | [dark](inventory/flows/spaces-09-back-in-the-first-space-dark.webp) · [light](inventory/flows/spaces-09-back-in-the-first-space-light.webp) |
| flows-139 | The usage tooltip | hover "Session 42%" | [dark](inventory/flows/spaces-10-usage-tooltip-dark.webp) · [light](inventory/flows/spaces-10-usage-tooltip-light.webp) |

Steps: 10 · 14 clicks (and a hover) · 3 keys · 3 typed · 5 waits.

### A setting found by search, the theme changed, a shortcut rebound (`settings`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-140 | Settings opened by its shortcut | `/`, click `fix-login`, "+" → Terminal, ⌘, | [dark](inventory/flows/settings-01-opened-by-shortcut-dark.webp) · [light](inventory/flows/settings-01-opened-by-shortcut-light.webp) |
| flows-141 | "theme" found: the Theme select alone | type `theme` in Search settings | [dark](inventory/flows/settings-02-found-by-search-dark.webp) · [light](inventory/flows/settings-02-found-by-search-light.webp) |
| flows-142 | The theme list | click the Theme select | [dark](inventory/flows/settings-03-theme-list-dark.webp) · [light](inventory/flows/settings-03-theme-list-light.webp) |
| flows-143 | Another theme of the same appearance applied (Dusk in the dark run, Dawn in the light one) | click "Dusk" / "Dawn" | [dark](inventory/flows/settings-04-theme-changed-dark.webp) · [light](inventory/flows/settings-04-theme-changed-light.webp) |
| flows-144 | Keyboard: Command palette on ⇧⌘P | the theme picked back (harness), search cleared, click "Keyboard" | [dark](inventory/flows/settings-05-keyboard-section-dark.webp) · [light](inventory/flows/settings-05-keyboard-section-light.webp) |
| flows-145 | Recording a new shortcut | click "Add a shortcut to Command palette" (+) | [dark](inventory/flows/settings-06-recording-a-shortcut-dark.webp) · [light](inventory/flows/settings-06-recording-a-shortcut-light.webp) |
| flows-146 | The conflict asked: "⇧⌘M is also the shortcut of …", Take it / Keep both | ⇧⌘M | [dark](inventory/flows/settings-07-conflict-asked-dark.webp) · [light](inventory/flows/settings-07-conflict-asked-light.webp) |
| flows-147 | Both kept: both rows warn which one runs | click "Keep both" | [dark](inventory/flows/settings-08-conflict-kept-both-rows-warn-dark.webp) · [light](inventory/flows/settings-08-conflict-kept-both-rows-warn-light.webp) |
| flows-148 | Reset: ⇧⌘P alone again | click "Reset Command palette" | [dark](inventory/flows/settings-09-reset-dark.webp) · [light](inventory/flows/settings-09-reset-light.webp) |
| flows-149 | Settings closed, the keyboard back in the terminal | Esc | [dark](inventory/flows/settings-10-closed-focus-back-in-the-terminal-dark.webp) · [light](inventory/flows/settings-10-closed-focus-back-in-the-terminal-light.webp) |

Steps: 10 · 9 clicks · 3 keys · 2 typed (the search, then cleared) · 1 wait.

### The command palette: a command, a worktree, text in files, a theme, a symbol (`palette`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-150 | The palette open, its field focused | `/`, ⇧⌘P | [dark](inventory/flows/palette-01-opened-dark.webp) · [light](inventory/flows/palette-01-opened-light.webp) |
| flows-151 | A command found ("Add project") | type `add proj` | [dark](inventory/flows/palette-02-a-command-typed-dark.webp) · [light](inventory/flows/palette-02-a-command-typed-light.webp) |
| flows-152 | A worktree found under "Agents and worktrees" | type `fix-login` over it | [dark](inventory/flows/palette-03-a-worktree-typed-dark.webp) · [light](inventory/flows/palette-03-a-worktree-typed-light.webp) |
| flows-153 | `fix-login` selected | Enter | [dark](inventory/flows/palette-04-worktree-selected-dark.webp) · [light](inventory/flows/palette-04-worktree-selected-light.webp) |
| flows-154 | Text in files: `src/auth/session.ts:39` | ⇧⌘P, type `rememberMe` | [dark](inventory/flows/palette-05-text-in-files-dark.webp) · [light](inventory/flows/palette-05-text-in-files-light.webp) |
| flows-155 | The file open at the line | click the hit | [dark](inventory/flows/palette-06-file-open-at-the-line-dark.webp) · [light](inventory/flows/palette-06-file-open-at-the-line-light.webp) |
| flows-156 | Symbols: "No language server for this file" | ⇧⌘P, type `@` | [dark](inventory/flows/palette-07-symbols-need-a-language-server-dark.webp) · [light](inventory/flows/palette-07-symbols-need-a-language-server-light.webp) |
| flows-157 | "No matches" | type `zzzqqqxxx` over it | [dark](inventory/flows/palette-08-no-matches-dark.webp) · [light](inventory/flows/palette-08-no-matches-light.webp) |
| flows-158 | "Select a theme" | type `Theme: Select` over it, Enter | [dark](inventory/flows/palette-09-themes-dark.webp) · [light](inventory/flows/palette-09-themes-light.webp) |
| flows-159 | The worktree picker filtered to `feat-checkout` | Esc, ⇧⌘T, type `feat` | [dark](inventory/flows/palette-10-worktree-picker-dark.webp) · [light](inventory/flows/palette-10-worktree-picker-light.webp) |
| flows-160 | A terminal open in `feat-checkout` | Enter | [dark](inventory/flows/palette-11-terminal-opened-there-dark.webp) · [light](inventory/flows/palette-11-terminal-opened-there-light.webp) |

Steps: 11 · 1 click · 8 keys · 7 typed · 3 waits.

### Two terminals split side by side, rearranged, a tab pinned (`arrange`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-161 | Three terminals in `fix-login` | `/`, click `fix-login`, "+" → Terminal three times | [dark](inventory/flows/arrange-01-three-terminals-dark.webp) · [light](inventory/flows/arrange-01-three-terminals-light.webp) |
| flows-162 | Split: two panes | click the first tab, ⇧⌘D | [dark](inventory/flows/arrange-02-split-dark.webp) · [light](inventory/flows/arrange-02-split-light.webp) |
| flows-163 | The tab's menu (Swap sides, …) | right-click the first tab | [dark](inventory/flows/arrange-03-tab-menu-dark.webp) · [light](inventory/flows/arrange-03-tab-menu-light.webp) |
| flows-164 | Sides swapped | click "Swap sides" | [dark](inventory/flows/arrange-04-sides-swapped-dark.webp) · [light](inventory/flows/arrange-04-sides-swapped-light.webp) |
| flows-165 | The third tab held over the right pane: the pane marked | press on the third tab and drag it over the right pane, held | [dark](inventory/flows/arrange-05-dragging-a-tab-over-a-pane-dark.webp) · [light](inventory/flows/arrange-05-dragging-a-tab-over-a-pane-light.webp) |
| flows-166 | Dropped: it takes the right pane | release | [dark](inventory/flows/arrange-06-dropped-dark.webp) · [light](inventory/flows/arrange-06-dropped-light.webp) |
| flows-167 | The first tab pinned (pin mark) | right-click the first tab, click "Pin tab" | [dark](inventory/flows/arrange-07-pinned-dark.webp) · [light](inventory/flows/arrange-07-pinned-light.webp) |
| flows-168 | Closing it refused: "fix-login is pinned. Unpin it to close it." | click the first tab, ⇧⌘P, type `Close the tab`, click it (⌘W on macOS) | [dark](inventory/flows/arrange-08-pinned-tab-stays-dark.webp) · [light](inventory/flows/arrange-08-pinned-tab-stays-light.webp) |
| flows-169 | The split ended: one pane | ⇧⌘D | [dark](inventory/flows/arrange-09-split-ended-dark.webp) · [light](inventory/flows/arrange-09-split-ended-light.webp) |

Steps: 9 · 14 clicks and 1 drag · 3 keys · 1 typed · 3 waits.

### A review made in its own worktree, its commits brought back, then discarded (`review-worktree`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-170 | `main`'s menu: "Review in a new worktree…" | `/`, right-click `main` | [dark](inventory/flows/review-worktree-01-worktree-menu-dark.webp) · [light](inventory/flows/review-worktree-01-worktree-menu-light.webp) |
| flows-171 | "Review in a new worktree" asked: from the tip of main | click "Review in a new worktree…" | [dark](inventory/flows/review-worktree-02-asked-dark.webp) · [light](inventory/flows/review-worktree-02-asked-light.webp) |
| flows-172 | `review-main` under `main`, selected, "review" badge | click "Create review" | [dark](inventory/flows/review-worktree-03-review-worktree-made-dark.webp) · [light](inventory/flows/review-worktree-03-review-worktree-made-light.webp) |
| flows-173 | "Bring changes back": two commits listed | right-click `review-main`, "Bring changes back…" | [dark](inventory/flows/review-worktree-04-bring-back-asked-dark.webp) · [light](inventory/flows/review-worktree-04-bring-back-asked-light.webp) |
| flows-174 | "Brought 2 commits back into main" | click "Bring back" | [dark](inventory/flows/review-worktree-05-brought-back-dark.webp) · [light](inventory/flows/review-worktree-05-brought-back-light.webp) |
| flows-175 | "Discard review" asked | right-click `review-main`, "Discard review…" | [dark](inventory/flows/review-worktree-06-discard-asked-dark.webp) · [light](inventory/flows/review-worktree-06-discard-asked-light.webp) |
| flows-176 | The review worktree gone | click "Discard" | [dark](inventory/flows/review-worktree-07-discarded-dark.webp) · [light](inventory/flows/review-worktree-07-discarded-light.webp) |

Steps: 7 · 9 clicks · 0 keys · 4 waits.

### An agent started from the tree's New chat button (`start-agent`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-177 | `feat-checkout`'s row under the pointer: its "New chat" button | `/`, hover `feat-checkout` | [dark](inventory/flows/start-agent-01-row-hovered-new-chat-dark.webp) · [light](inventory/flows/start-agent-01-row-hovered-new-chat-light.webp) |
| flows-178 | claude running there: the agent's row | click "New chat in feat-checkout" | [dark](inventory/flows/start-agent-02-claude-running-dark.webp) · [light](inventory/flows/start-agent-02-claude-running-light.webp) |

Steps: 2 · 1 click (and a hover) · 0 keys · 2 waits.

### A past session found in Sessions and resumed in a terminal (`resume-session`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-179 | `main`'s sessions | `/`, click `main`, the side panel's "Sessions" | [dark](inventory/flows/resume-session-01-sessions-of-the-worktree-dark.webp) · [light](inventory/flows/resume-session-01-sessions-of-the-worktree-light.webp) |
| flows-180 | A session's menu ("Continue in New Session", …) | click "Actions for Checkout totals" | [dark](inventory/flows/resume-session-02-session-menu-dark.webp) · [light](inventory/flows/resume-session-02-session-menu-light.webp) |
| flows-181 | `claude --resume` in a new terminal | Esc, click "Resume in its worktree" | [dark](inventory/flows/resume-session-03-resumed-in-a-terminal-dark.webp) · [light](inventory/flows/resume-session-03-resumed-in-a-terminal-light.webp) |

Steps: 3 · 4 clicks · 1 key · 2 waits.

### A project script run from Scripts, and stopped (`run-script`)

| # | Step | How it is reached | Picture |
|---|---|---|---|
| flows-182 | Scripts: package.json and Taskfile groups, the worktree's ports | `/`, click `fix-login`, the side panel's "Scripts" | [dark](inventory/flows/run-script-01-scripts-listed-dark.webp) · [light](inventory/flows/run-script-01-scripts-listed-light.webp) |
| flows-183 | `db:up` running in a new terminal, listed under "Running" | click "Run in a new terminal: task db:up" | [dark](inventory/flows/run-script-02-running-in-a-terminal-dark.webp) · [light](inventory/flows/run-script-02-running-in-a-terminal-light.webp) |
| flows-184 | Stopped: "Running" gone | click "Stop db:up (sends Ctrl+C)" | [dark](inventory/flows/run-script-03-stopped-dark.webp) · [light](inventory/flows/run-script-03-stopped-light.webp) |
| flows-185 | A project without scripts: "Open Settings" | click `refactor-auth` | [dark](inventory/flows/run-script-04-no-scripts-open-settings-dark.webp) · [light](inventory/flows/run-script-04-no-scripts-open-settings-light.webp) |

Steps: 4 · 5 clicks · 0 keys · 3 waits.

### Not reachable on the mock

What the mock cannot play, and so no flow above walks; the stand-ins in the tables mark where a flow skips over one.

- The macOS permission prompts themselves (notifications, Screen Recording, Accessibility): drawn by the OS when the app asks; `?mock=denied` only changes Settings' rows (`src-tauri/src/macos.rs:188`; the rows at `src/shell/SettingsDialog.tsx:2069`, `src/shell/SettingsDialog.tsx:2097`). "Open System Settings" opens the OS's own window.
- The system notification banner and its click: native (`src-tauri/src/lib.rs:1510`); the flows stand in with the mock's `notification-click` (`follow-agent`, flows-48). The dock badge and bounce and the menu bar icon are native too (`src/window.ts:76`, `src/window.ts:84`, `src/tray.ts:26`).
- An update that installs: the mock's install always fails, so "Restarting…" and the relaunch are never seen (`src/shell/TitleBar.tsx:137`, `src-tauri/src/lib.rs:3232`). Nor the download before the button shows.
- Translocation itself: the app learns it at launch (`src-tauri/src/lib.rs:1900`); the flow puts its message in the store. The update button's translocated path (`requestUpdate`, `src/shell/CloseAppDialog.tsx:87`) is not walked.
- Closing for real: after "Close Hive" the window closes (`src/window.ts:30`); the native close button and ⌘Q are stood in for by `windowAction("close")`.
- Uninstalling for real: the app menu item is native (`src-tauri/src/menu.rs:91`), and the uninstall moves files and quits (`src-tauri/src/lib.rs:2163`); "Hive is uninstalled" with failures (`src/shell/UninstallDialog.tsx:61`) never shows.
- A real ssh host: adding one that answers, ssh's own prompts (host key, passphrase) and a link that drops and comes back by itself; the mock's `lab` fails at once and `gpu-box` drops only on `drop-link` (`src-tauri/src/remote.rs:1`).
- Logging in to a new Claude account: "Log in…" opens a terminal running claude for `/login` (`src/shell/SettingsDialog.tsx:1610`); the mock has no claude, and in a new empty space the button is disabled.
- A real agent: the fake `claude` only echoes; permission questions, answers and the agent's own work are stood in for by `state …` and `write …` (`src/transport/mock.ts`).
- A worktree removed outside Hive (`git worktree remove`, a deleted folder): stood in for by `worktree-remove` (`recover-terminal`, flows-125).

### Looks generic (for 33.2)

- The empty states: an outline icon, a grey sentence, one filled blue button, centred in an empty pane. Pictures `first-run-01-no-project`, `first-run-06-worktree-selected`, `recover-terminal-03-closed-no-terminal`.
- The connection blocks: a plain card with a code box and one button over a blank app, with nothing of Hive's but the word. Pictures `first-run-choose-01-where-to-run`, `recover-disconnected-01-connection-lost`, `recover-mismatch-01-version-mismatch`.
- The yes/no questions along every flow: the same box, title with a "?", one sentence, Cancel and a filled button. Pictures `remove-project-02-asked`, `review-10-commit-asked`, `quit-01-close-asked`, `review-worktree-06-discard-asked`.
- Context menus: a rounded panel, outline icons, hairline separators, red for danger. Pictures `remove-project-01-project-menu`, `worktree-06-worktree-menu`, `recover-terminal-02-its-tab-menu`.
- Toasts: a card with a coloured left border and a ×. Pictures `remove-project-03-refused-terminals-open`, `review-13-pushed`, `arrange-08-pinned-tab-stays`.
- The tree's agent rows: every agent is "Claude" with a state word under it, the stock list of any tool. Picture `follow-states-01-every-state`.
- The tab bar: flat tabs with a terminal glyph and a ×, named after the worktree. Picture `arrange-01-three-terminals`.
- The bell with an orange count bubble, and the inbox as a plain menu. Pictures `follow-agent-02-an-agent-asks`, `follow-agent-03-inbox-open`.
- The update offer: blue text with a circled arrow at the title bar's right, like a web link. Picture `recover-update-01-update-offered`.
- Settings: a left list of sections with outline icons beside a pane of form rows; the contrast warnings open with a bare "▶". Pictures `settings-02-found-by-search`, `settings-04-theme-changed`.
- The pull request list: GitHub's coloured pills (Open, Draft, Merged) and its status ticks. Picture `review-16-pull-request-listed`.
- "Changed on disk." banner: a tinted strip with three grey buttons. Picture `edit-file-05-changed-on-disk`.
- The status bar's usage ring: a grey ring with no label, read as a loading spinner. Pictures `first-run-01-no-project`, `spaces-08-account-changed-no-usage-yet`.
- The palette and the worktree picker: the command palette every editor has. Pictures `palette-01-opened`, `palette-10-worktree-picker`.

### Seen while capturing (for 33.8)

- Worktree names give way to their badges in the tree: `fix-login` reads "fi…" in nearly every picture, and the hover's "New chat" button squeezes `feat-checkout` to "feat-c…" while the user aims at it. Pictures `first-run-06-worktree-selected`, `follow-agent-01-two-agents-working`, `start-agent-01-row-hovered-new-chat`.
- A worktree just created is marked "merged" (every commit of a fresh branch is on main's), and it stays so after a rename. Pictures `worktree-05-created-with-claude`, `worktree-09-renamed` (`src/shell/Sidebar.tsx:302`).
- After a project is added nothing is selected: one more click on a worktree before anything shows (flows-7 → flows-8, `add-project-05-added`). From there the empty state's "New terminal" is one click, but the flow takes the "+" menu (two). Pictures `first-run-05-project-in-the-tree`, `first-run-06-worktree-selected`.
- Add project is enabled on any path, so a missing folder is refused only after Enter, in the OS's words ("No such file or directory (os error 2)"), while the list above already said "No folders here". Picture `add-project-03-refused`.
- Typing a repository's name changes almost nothing on screen: the list still shows `shop` as a row, with no mark that it is the one picked. Picture `first-run-04-repository-picked` against `first-run-03-folder-entered`.
- Removing a project with an open terminal is asked, confirmed, then refused by a toast with no subject ("in use by fish (1): close its terminals first"); the user then closes the terminal and asks again: 10 clicks for one removal. Pictures `remove-project-02-asked` to `-04-removed` (`src/transport/mock.ts:1468` words it like the service).
- Rename refused in use leaves only Cancel (Rename disabled), where Delete offers "Delete anyway" in place; renaming then means closing the terminal, reopening the dialog and typing the name again. Pictures `worktree-08-rename-refused-in-use`, `worktree-11-delete-refused-in-use`.
- A deleted or removed worktree's terminal tab stays, titled with its full path, with no note that its folder is gone. Pictures `worktree-12-deleted-its-tab-stays`, `recover-terminal-05-worktree-removed-tab-stays`.
- The project row and its `main` both look selected after a deletion and when `main` is chosen. Pictures `worktree-12-deleted-its-tab-stays`, `follow-agent-01-two-agents-working`, `new-project-04-created-with-claude`.
- Tabs are named only after their worktree: three terminals all "fix-login", a new project's tab "main", a script's terminal "fix-login" not "db:up". Pictures `arrange-02-split`, `new-project-04-created-with-claude`, `run-script-02-running-in-a-terminal`.
- The inbox names no worktree or project: its items say "Claude" and a state, the same alert shows twice ("Claude · waiting for permission" and "Claude is waiting for permission"), and three pending agents are three identical "Claude" rows. Pictures `follow-agent-03-inbox-open`, `follow-states-04-inbox-lists-them`.
- Closing the inbox clears the bell's count while the agent still waits: from then on nothing in the title bar says an agent is pending (F8 still works). Picture `follow-agent-04-inbox-closed-count-gone`.
- Commit asks "Commit?" after a deliberate Commit with a message, and its button is red, while "Close Hive" (which ends agents) is blue. Pictures `review-10-commit-asked`, `quit-01-close-asked`.
- "Send all open" puts the comments in the agent's prompt but does not submit them: one more Enter in the terminal, and the button's word says otherwise. Picture `review-08-sent-to-the-agent`.
- The "Pushed" toast breaks the branch name inside it ("origin/worktree-feat-" / "checkout"). Picture `review-13-pushed`.
- A run's duration counts hours with no days ("in progress · 1997h 59m"), and pull requests carry locale dates ("9/27/2026") where sessions say "55m ago". Pictures `review-18-its-runs`, `review-16-pull-request-listed` (`src/runs.ts:76`).
- "View diff" against the disk shows an unexplained "1 text match" under the banner's buttons, and nothing says which side is the disk's and which is mine. Picture `edit-file-06-mine-against-the-disk`.
- Saving gives no feedback but the tab's dot turning into a × and Save greying. Picture `edit-file-04-saved`.
- A dropped link says "Reconnecting to gpu-box…" three times (tree banner, a card over the terminal, the status bar); the popover says "reconnecting since 0s" next to an unexplained "shown" chip; after Reconnect and Esc the terminal's cursor is hollow: the keyboard did not go back to it. Pictures `remote-07-link-dropped`, `remote-08-hosts-popover`, `remote-09-linked-again`.
- An unreachable host shows ssh's raw message over two lines, and its row mixes a text "Reconnect" with a "Test" button. Picture `remote-03-host-added-unreachable`.
- As a guest, the refusal names an internal request ("does not allow list_scripts", `src/reduce.ts:838`), and the drop says "it left more than 1024 messages unread"; her shared terminals' rows ("Terminal 101") sit flush left, not under their worktree, with "alice" touching the panel's edge. Pictures `guest-viewer-05-refused-by-her-hive`, `guest-collaborator-06-dropped-past-a-cap`, `guest-viewer-04-what-the-role-may-do`.
- A key typed into a watched terminal is dropped (only the note appears), so it is typed again after "Ask to drive"; the tab says "Alice is typing" but "bob is typing". Pictures `shared-terminal-03-a-key-says-who-drives`, `shared-terminal-06-handed-to-them`. On the mock Bob already asks at step 4, so steps 4 and 5 look alike (`shared-terminal-04-handed-over-driving`).
- A failed Reconnect changes nothing visible: the same block and text, and the focus ring gone from the button. Picture `recover-disconnected-02-reconnect-failed-again` against `-01-connection-lost`.
- The version mismatch's fix is a shell command with no Copy button, where "Move Hive to Applications" has "Copy command"; "hive service" is lowercase in both blocks. Pictures `recover-mismatch-01-version-mismatch`, `first-run-translocated-01-move-to-applications`.
- An exited shell leaves no line in the pane and no Restart in its menu, which offers "Split right" and "Pin tab" for it; recovering takes Esc, close, New terminal. Pictures `recover-terminal-01-shell-exited`, `recover-terminal-02-its-tab-menu`.
- Uninstall: ticking "Keep my settings, spaces and accounts" silently unticks "Also remove the Claude account folders"; "1 terminal is open: uninstalling closes them". Pictures `uninstall-02-accounts-too`, `uninstall-03-keeping-the-data`.
- A new empty space shows only "No projects", not first-run's "No project open" with its Add project button: the empty state shows only when no space has a project (`src/shell/TerminalArea.tsx:872`). Pictures `spaces-03-new-space-empty` against `first-run-01-no-project`.
- "Work is made: log in to it." while its "Log in…" is disabled (no worktree in the new space; the reason only in a native tooltip, `src/shell/SettingsDialog.tsx:1616`). The account is made in Settings, not in the space dialog: 7 steps from New space to the account set. After the switch the status bar shows "Work", a dot and an empty ring. Pictures `spaces-05-account-made-log-in`, `spaces-08-account-changed-no-usage-yet`.
- Edit space's help lines are environment variable names ("GIT_AUTHOR_NAME and GIT_COMMITTER_NAME."), and "Delete space" is a grey button. Picture `spaces-07-edit-space-account-list`.
- Settings search filters the pane but keeps the whole section list, none marked. The conflict's two links run together: "Take it Keep both". The bundled Dusk theme reports "colors.bgg is not a theme key" and 4 contrast warnings. Pictures `settings-02-found-by-search`, `settings-07-conflict-asked`, `settings-04-theme-changed`.
- Denied permissions: the window shows no sign (three steps to find out in Settings); the notifications note is plain grey text, "Not granted" is the same grey as "Granted", and the heading reads "MACOS PERMISSIONS". Pictures `first-run-permissions-01-no-sign-in-the-window`, `-02-notifications-off`, `-03-screen-recording-denied`.
- "Where should Hive run?" gives no hint which to pick. On the mock the status bar says "This Mac connecting" behind it. Picture `first-run-choose-01-where-to-run`.
- "No language server for this file" in the palette is a dead end: nothing there allows one. Picture `palette-07-symbols-need-a-language-server`.
- "Swap sides" shows no change when both panes hold the same prompt (only which cursor is solid), and after the tab menus both terminals' cursors are hollow: the keyboard is in neither. Pictures `arrange-04-sides-swapped`, `arrange-07-pinned`.
- "Delete worktree" is the one question titled without a "?" ("Remove project?", "Commit?", "Close Hive?"). Picture `worktree-10-delete-asked`.


## What looks generic (33.2 starts here)

D33.6: "vejo muitos componentes genéricos no sistema". What reads as a stock component across the app, by kind, with the pictures that show it best (each area's own list has more):

- **Buttons.** Three looks for every action: the filled accent "primary", the grey "secondary" rectangle and the borderless "ghost"; a section with several actions has no order of importance (Settings → Plugins, Accounts). Banner and status-line actions (the editor's Reload / Keep mine, the language server's Allow / Restart) are a fourth, small bordered box, unrelated to the ghost buttons beside them; Plugins' "Check…" and "Fetch…" have no button style at all. Pictures: `settings/plugins`, `editor/conflict-changed`, `editor/code-status-ask`, `settings/plugins-install-git-typed`.
- **Form controls.** The WebView's own checkbox tinted with `accent-color` (Settings, the Diff's staging boxes, the commit box), its own range slider (volume), `<details>` with the browser's triangle, textareas with the browser's resize grip (commit message, pull request description, comments), and "Remove merged worktrees" with system-drawn checkboxes. Pictures: `settings/terminal-checkbox-on`, `settings/notifications-volume-hover`, `settings/appearance-theme-warnings-open`, `panel/diff-open`, `dialogs/remove-merged-list`.
- **Select and number field.** A bordered field with a chevron and a floating list with a tick; a stepper of two tiny stacked carets. Pictures: `dialogs/select-open-grouped`, `settings/terminal-select-open`, `dialogs/number-input-focus`.
- **Dialogs.** The stock modal: title, ×, hairline, body, hairline, right-aligned buttons over a dimmed backdrop; the yes/no question is the same box for over a dozen callers; the connection block, the one screen seen when nothing works, has no mark of Hive. Pictures: `dialogs/add-project-initial`, `dialogs/confirm-discard-changes`, `dialogs/connection-disconnected`.
- **Menus and the palette.** Context menus are the stock rounded list of outline icon + label + key chip with hairline groups; the command palette, the worktree picker, the commit picker and the outline are the palette every app has. Pictures: `dialogs/menu-worktree-linked`, `dialogs/palette-empty`, `dialogs/picker-list`, `editor/commit-picker`.
- **Toasts.** A panel-coloured card with a coloured left stripe and a ×. Pictures: `dialogs/toast-stack`, `terminals/toast-remote-drop`.
- **Empty states and notices.** A light outline icon, a line and a primary button, in two layouts (left column and centred); elsewhere a single grey line at the top left of a blank view ("No changes in this file.", "No rows."). Pictures: `terminals/empty-no-project`, `terminals/empty-no-terminal`, `editor/notice-binary`, `panel/*-none`.
- **Icons.** Phosphor's regular outline set everywhere, the agent states included; the logo is the only drawing of Hive's own. Pictures: `chrome/sidebar-default`, `panel/bar-default`.
- **The tree.** Chevron, outline folder or branch icon, name, right-aligned counts: a file-explorer tree, the same for projects, worktrees and files. Pictures: `chrome/sidebar-default`, `panel/files-long-names`.
- **The tab bar.** Flat rectangles split by 1 px lines, the active tab told only by its background; one grey outlined chip for three meanings (exited, a badge, someone typing); a progress bar close to the stock element. Pictures: `terminals/tabbar-active-inactive`, `terminals/tabbar-badges`.
- **Badges and pills.** Thin outlined pills beside bare coloured words for the same kind of mark ("Not logged in", "dev", "turned off"), and count pills of yet another shape. Pictures: `settings/accounts-list`, `settings/plugins-plugin-stopped`.
- **Popovers and tooltips.** CodeMirror's stock tooltip boxes (hover, diagnostics, completion), each with its own padding; "Who wrote this line?" a bare text card; the status bar's popovers plain lists; every tooltip of the app a native `title`. Pictures: `editor/hover-info`, `editor/completion-docs`, `dialogs/popover-line-author`, `chrome/hosts-popover-3`.
- **Content.** Rendered Markdown is GitHub's style sheet in the app's colours; the table is a spreadsheet grid with default header cells; the terminal's scrollbar is xterm's square 14 px slab where the app's are 10 px and round. Pictures: `editor/markdown-preview`, `editor/table-default`, `terminals/terminal-scrollbar`.
- **Settings.** One column of label, control and grey help from top to bottom, a plain navigation list with a grey selected pill, About a bare label-over-value list. Pictures: `settings/terminal`, `settings/nav`, `settings/about`.

What is already Hive's own and worth keeping: the agent states' colours and icons (one colour and one icon per state, the same in the tree, the tabs and the inbox), the IBM Plex pairing with Hive Mono in code and terminals, the One Dark / One Light palettes, and the density of the tree and the tab bar.

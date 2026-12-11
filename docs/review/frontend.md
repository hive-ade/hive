# Review 32.4: the frontend's code

Task 32.4 (`TODO.md`). This is an audit (D31.1): no product code, test, script or workflow changed. Each finding is for the human to accept or refuse at 32.7. Each refactor it proposes keeps every rule of `docs/hive.md` and every existing test (D31.2), except where a finding says "changes".

- **Commit audited:** `508f8696` (`main`, Hive 0.36.0, 2026-12-11).
- **Machine:** Apple M5 (10 cores), 24 GB, macOS 27.2.1. bun 1.4.5, Vite 8.3.6, Node 24.23 (only to run the throwaway Playwright scripts), Playwright 1.65.0 (its own Chromium, **headless**).
- **Scope:** `src/` without the tests and without the browser mock (`src/transport/mock*.ts`, `replay.ts`). That is 129 product files, about 34 000 lines. The mock was read only where it is the profiling harness.
- **How:**
  - Read the store, `reduce.ts`, the transport and the largest components.
  - Built the bundle and attributed its bytes with the source maps.
  - Profiled React renders on the mock transport (§3).
  - Checked for leaks by mounting and unmounting components 20–100 times (§4).
  - Grepped for `any`s, casts and effects.
  - Two read-only search agents swept `src/` for #37 candidates and for duplicates. Their reports were checked by hand, and only the claims confirmed in the code are here.
- **Throwaway tools:** the profiler and leak scripts lived in the session's scratchpad, not in the repository. The dev server ran on a port of its own (1921).
- **Machine load:** other agents' audits ran at the same time, so the 1-minute load average was 3.4–7.6 during the timings. Each timing below was taken three times (§3). The render counts do not depend on load; the milliseconds do.

**Left out on purpose:**
- The completion popup (`.completion-popup`, `src/viewer/completion.tsx`'s placement). Task 32.11 is fixing it.
- UX and visual findings. Stage 33's design pass owns them; §7 lists the few seen in passing.
- 28.5's (`docs/review/performance.md`) and 31.1's (`docs/review/tooling.md`) findings. They are cited, not repeated: hidden terminals rendering to the DOM (28.5 §5.2), WebContent's memory (§5.3), the startup chunk (§5.4), and the frontend timing tests (R31.1.6).

## 1. Summary

| Id | Finding | Priority | Effort |
|---|---|---|---|
| R32.4.1 | The Delete worktree, Remove merged and Discard review dialogs open with their destructive button focused: Enter, then Enter again, force-deletes a worktree with uncommitted files | P1 | S |
| R32.4.2 | Every dialog builds its own shell (21 copies); `showModal` lives in `WorktreeMenu.tsx` and is re-written inline 10 times; the initial focus is chosen ad hoc (the root of R32.4.1) | P2 | M |
| R32.4.3 | #37: resuming a session is decided in TypeScript: which account it runs as, moving its log, a 30 s wait, the session id rule and a second `--resume` command builder | P2 | M |
| R32.4.4 | #37: the setup script (#49) is started by the UI in 2 of the 4 ways a worktree is created; the CLI's and Claude's `--worktree` never run it | P2 | M |
| R32.4.5 | Startup bundle 2.42 MB of JS (the `index` chunk 2.0 MB, 1.7 MB at 28.5): CodeMirror (409 KB) and the Markdown stack (333 KB) load at startup, because `terminals.ts` imports `openLink` from `Markdown.tsx` | P3 | M |
| R32.4.6 | A `projects` message replaces every project and worktree object, so the whole tree re-renders: 1 008–1 014 component renders for an unchanged list of 86 worktrees | P3 | S |
| R32.4.7 | The open file's tab state is kept in two places (`s.editing`/`s.edit`/`s.file` and `openFiles[i]`), swapped on every switch | P3 | L |
| R32.4.8 | Files too large to follow: `store.ts` (2 568 lines, 157 state fields, 13 subscribers), `reduce()` (one 742-line switch of 148 cases), `SettingsDialog.tsx` (2 481), `RightPanel.tsx` (1 779) | P3 | L |
| R32.4.9 | Menus and popovers: 5 hand-written dismiss and placement copies that behave differently; `SpaceSwitcher` re-implements `Select`'s listbox; the Menu key opens 3 menus with no keyboard position | P3 | M |
| R32.4.10 | Three pickers (Worktree, Commit, Palette) and two find bars (terminal, editor) share 35–70 lines each | P3 | M |
| R32.4.11 | The Pull requests and Actions views duplicate `since`, the badge hook, the badge button, the check marks and the toolbar | P3 | S |
| R32.4.12 | Small helpers written several times, some already different: "… ago", plural, base name, worktree lookup (two exported `worktreeAt` matching different fields), storage try/catch, clipboard copy, modifier keys | P3 | S |
| R32.4.13 | The commit picker shows a commit's date in UTC (`toISOString`), every other date is local | P3 | S |
| R32.4.14 | #37: a mention's alert and the reconnect summary are decided in `notify.ts`, whose header says nothing there decides an alert | P3 | M |
| R32.4.15 | #37: rules copied from the service: table and workbook by extension (disagrees with Rust on `.csv`), a space's account, the theme id, a file deleted on disk by diffing listings; `contrast.ts` is product code used only by tests | P3 | S |
| R32.4.16 | Type casts: no `any`, no `!`, no `@ts-ignore`, but `Select` is not generic (4 value casts in Settings) and `Partial<HostData>` is cast to `HostData` 5 times, which would hide a missing field | P3 | S |

**Totals:** 16 findings: 1 P1, 3 P2, 12 P3.

**In short.** The React side is in good health:
- The React Compiler and the store's narrow selectors keep renders small. Terminal output, typing and agent states render (almost) nothing beyond the row that changed (§3).
- No effect is missing its cleanup, and no listener or DOM node leaks (§4).
- There is no `any`.

The one P1 is a dialog default that can delete uncommitted work. The P2s are:
- a dialog shell that every dialog writes again (R32.4.2), which is how that default spread;
- two places where domain decisions live in TypeScript (resume, setup script).

The rest is duplication, size and a startup bundle that grew back by 17% since 28.5.

## 2. Bundle

`vite build` (the production build, the same as `bun run build` without `tsc`) at `508f8696`:
- 134 JS files, 4.35 MB in all, plus 114 KB of CSS and the fonts.
- 28.5 measured 133 files and 3.9 MB.

Startup loads `index.html`'s module and its static imports: **8 files, 2.42 MB**. Their bytes, attributed per package from the source maps:

| What | Startup bytes | Needed at startup? |
|---|---|---|
| Hive's own `src/` | 605 KB | Partly. `SettingsDialog.tsx` alone is 60 KB, `RightPanel.tsx` 39 KB, `PluginsSettings` / `SpaceDialog` / `Hosts` ~38 KB together |
| `@xterm/*` (core 331 KB, WebGL 112 KB, search 32 KB, unicode11 25 KB) | 502 KB | Yes, except the search addon (Ctrl+F only) |
| CodeMirror and Lezer (`@codemirror/view` 185 KB, state, autocomplete, merge, search, commands, language-data…) | 409 KB | No: only once a file is opened |
| Markdown: `react-markdown`, `remark-gfm`, `rehype-raw` (`parse5` 149 KB), `rehype-sanitize`, micromark, mdast/hast | 333 KB | No: only for a Markdown preview, a hover, a pull request's body, a plugin view |
| `@phosphor-icons/react` | 269 KB | Yes. Tree-shaking works (200 icon modules for ~130 icons used), but each icon ships its 6 weights |
| `react-dom` | 208 KB | Yes |
| `@tanstack/virtual-core`, `@tauri-apps/api`, zustand, the rest | ~90 KB | Yes |

Loaded only when needed already:
- the fake service (`mock-*.js`, 141 KB, 9.24);
- `@react-symbols/icons` (`utils-*.js`, 552 KB);
- `@codemirror/lang-markdown`;
- the ~100 CodeMirror language chunks of `language-data`.

## 3. Re-renders (React profiler on the mock transport)

**Harness.**
- **Where:** the dev server (React's development build, React Compiler on, StrictMode), `/?mock=states`, headless Chromium at 1440×900.
- **How renders are counted:** a stub of React DevTools' global hook counts, at each commit, every component fiber that rendered, as DevTools does (a new fiber, or one with `PerformedWork`; a bailed-out subtree is skipped). It also sums each one's self time (`actualDuration` minus its children's).
- **The state:**
  - 12 projects and 86 worktrees in the current space (144 tree rows);
  - 47 agents in every state, with subagents;
  - 20 terminals open.

  Projects, agents and states were applied through `reduce.ts`'s `apply`, as the transport applies service messages. The terminals were opened with `openTerminal`.
- **Caveat:** the development build's times are higher than the app's. Read the milliseconds as relative, and the render counts as exact.

Three runs, load 3.4–7.6. Counts were the same in every run, so the times are shown as ranges:

| Scenario | Commits | Component renders | Self time (dev) | What rendered |
|---|---|---|---|---|
| Idle, 5 s | 5 | 30 | 1.0–1.4 ms | the 1 s clock's time labels (`Meta`, `SubagentLine`, `useElapsed`: only rows whose text changes) |
| One `agent_state` | 2 | 12 | 0.4–0.7 ms | that agent's row only |
| One `agent_usage` | 1–2 | 2–8 | 0.1–0.4 ms | that agent's row |
| 20 `agent_state`, one per 50 ms | 22 | 131–134 | 5.6–6.7 ms | the rows that changed, the bell |
| 200 writes of 1 KB into 10 terminals | 1 | 25 | 0.4–0.5 ms | the clock's tick only: output renders no React |
| 20 keys typed in a terminal | 1 | 25 | 0.1–0.3 ms | the clock's tick only |
| Window blur and focus | 3 | 27 | 0.3–0.6 ms | `App` and the clock |
| Click another worktree's row | 2 | 98 | 4.8–6.0 ms | the 12 project nodes, the two worktree rows, the panel |
| Another terminal tab | 2 | 36 | 1.7–3.0 ms | the right panel's header |
| **The same `projects` message again** | 1–2 | **1 008–1 014** | **38.6–49.4 ms** | every `WorktreeNode` (85), its badges and icons, every `AgentRow` (47), every `ProjectNode` (12): R32.4.6 |
| `files`, 20 000 paths, then +1, +2 (Files view shown) | 1–2 | 2–17 | 20–33 ms | `FileTree` rebuilds and re-sorts its tree each time (§6, for 32.2). `apply` itself took 1–4.5 ms |

The palette scenario in the harness did not open the palette (its chord is the host's), so it is left out.

## 4. Effects, listeners, timers and leaks

- **Effects:** all 74 `useEffect` / `useLayoutEffect` with an arrow body were scanned for a listener, subscription, timer, observer or animation frame started without `return`. None was found. The four files where `addEventListener` outnumbers `removeEventListener` (`terminals.ts`, `viewer/editor.ts`, `viewer/searchPanel.tsx`, `viewer/completion.tsx`) attach to elements they own and drop with them. The one `window` listener among them is `{ once: true }` (`terminals.ts:1007`).
- **Timers:** the 20 `setTimeout` / `requestAnimationFrame` calls in product code are each cleared on unmount, guarded on fire, or app-lifetime. The one `setInterval` component pattern is `useRefresh` (`refresh.ts:23`), which clears it. The sidebar's clock is a single 1 s timer shared by every row (`Sidebar.tsx:441–479`).
- **Module-level subscriptions:** 13 in `store.ts:1356–1368`, 1 in `SettingsDialog.tsx:160` and the `follow*` ones started by `main.tsx`. They are app-lifetime by design.
- **Leak check:** headless Chromium, after a double forced GC. Each cycle mounted and unmounted the component; one warm-up cycle came first.

  | Cycle (×20, terminals and files also ×100) | DOM nodes before → after | JS listeners before → after | Heap |
  |---|---|---|---|
  | Open and close a terminal | 620 → 620 | 243 → 243 | +1.3 MiB (×20), +1.8 MiB (×100) |
  | Settings dialog | 798 → 798 | 276 → 276 | +0.3 MiB |
  | Palette | 975 → 975 | 311 → 311 | +0.2 MiB |
  | New worktree dialog | 751 → 751 | 266 → 266 | +0.3 MiB |
  | Open and close a file (read) | 753 → 753 | 266 → 266 | +0.9 MiB (×20), +1.3 MiB (×100) |
  | Open and close a file (editing) | 753 → 753 | 266 → 266 | +0.7 MiB |

  Nodes and listeners come back exactly. The heap does not grow with the number of cycles (×100 adds about what ×20 does), so it is caches filling, not a leak.

## 5. Findings

### R32.4.1 Destructive dialogs focus their destructive button (P1)

- **Where:**
  - `src/shell/WorktreeMenu.tsx:477` (`RemoveWorktreeDialog`, "Delete worktree")
  - `src/shell/WorktreeMenu.tsx:383` (`RemoveMergedDialog`)
  - `src/shell/ReviewDialogs.tsx:195` (`DiscardReviewDialog`)
  - All three use `ref={showModal("button[type=submit]")}`.
- **What:** the dialog opens with "Delete" focused, so Enter deletes the worktree and its folder.
  - When git refuses a worktree with modified or untracked files, the service answers `remove_worktree_failed`, and the same button becomes "Delete anyway" (`--force`, `worktree.rs:465`). It keeps the focus.
  - A second Enter deletes the uncommitted files.
- **Evidence:**
  - Measured headless on the mock: `document.activeElement` is "Delete" when the dialog opens. After `remove_worktree_failed` ("contains modified or untracked files, use --force to delete it", the message `WorktreeMenu.test.tsx:271` uses), it is "Delete anyway".
  - The app's own yes/no dialog does the opposite on purpose: `ConfirmDialog.tsx:45–47`, "Its action is destructive, so Cancel has the focus: Enter cancels". Measured: "Cancel".
- **Proposed change:** focus Cancel (`showModal(".secondary")`) in the three dialogs, as `ConfirmDialog` does. With R32.4.2, a `destructive` dialog does that by construction.
- **Risk:** low. Check the specs that confirm these dialogs with Enter.
- **Effort:** S.
- **Behaviour:** changes the dialogs' default focus. No decision of `docs/hive.md` names it, but a test that presses Enter to delete would have to click instead: the human decides (D31.2).

### R32.4.2 One dialog shell, written 21 times (P2)

- **Where:** every modal under `src/shell/` and `viewer/CodeStatus.tsx`. The header close button alone appears 21 times:
  - `ConfirmDialog.tsx:70`, `TranslocatedDialog.tsx:37`, `UninstallDialog.tsx:75`, `CloseAppDialog.tsx:134`
  - `AddProjectDialog.tsx:126`, `RunWorkflowDialog.tsx:107`, `NewWorktreeDialog.tsx:127`, `ReviewDialogs.tsx:41/125/206`
  - `SpaceDialog.tsx:298`, `PluginInstallDialog.tsx:59`, `PushDialog.tsx:38`, `NewPullDialog.tsx:58`
  - `CodeStatus.tsx:105`, `FileMenu.tsx:165`, `SettingsDialog.tsx:2427`, `WorktreeMenu.tsx:400/488/554`
- **What:** each dialog writes the same skeleton (15–20 lines):
  - `<dialog className="dialog" aria-labelledby ref onClose>`;
  - a `<form>` with `preventDefault`;
  - a header with the title and a "Close (Esc)" ghost button;
  - `dialog-body`;
  - a footer with a secondary Cancel and a primary submit.

  The pieces drift apart:
  - The helper that opens and focuses, `showModal`, lives in `WorktreeMenu.tsx:455`, and 8 files import it from there (`viewer/CodeStatus.tsx` too).
  - 10 dialogs re-write it inline, e.g. `SettingsDialog.tsx:2417–2422`, `CloseAppDialog.tsx:117–122`, `NewWorktreeDialog.tsx:108–113`, `Palette.tsx:453–455`.
  - `const close = () => openModal(null)` is declared in 12 files, and as `cancel` in 2 more.
  - The initial focus is a different selector in each: `.secondary`, `button.primary`, `button[type=submit]`, an input, or nothing.
  - Only `UninstallDialog.tsx:60–62` keeps Esc from closing while its request runs.
  - Delete worktree (`WorktreeMenu.tsx:468–520`) and Discard review (`ReviewDialogs.tsx:186–237`) are the same ~50 lines, except for the title, the verb and the call.
- **Evidence:** the copies above. R32.4.1 is what an ad hoc focus choice cost.
- **Proposed change:** a `Dialog` component in `src/ui/` (composition: `Dialog`, `Dialog.Header`, `Dialog.Body`, `Dialog.Footer`; the `composition-patterns` skill). It would:
  - own `showModal`, the close button and Cancel;
  - focus Cancel when `destructive`;
  - block Esc while `busy`.

  One `DeleteWorktreeDialog` would then serve both delete flows.
- **Risk:** medium: every dialog's markup is touched, and the dialog e2e specs and the axe checks must stay green.
- **Effort:** M.
- **Behaviour:** same (apart from R32.4.1's focus, decided there).

### R32.4.3 #37: resuming a session is decided in TypeScript (P2)

- **Where:** `src/sessions.ts:32` (`isSessionId`), `:38–41` (`resumeArgs`), `:57–61` (`accountFor`), `:63–82` (`moveTo`, `MOVE_WAIT_MS` 30 s), `:99–123` (`resume`), `:130–141` (`restore`).
- **What:** the UI decides these domain rules:
  - which Claude account a session resumes as: the space's account when `settings.claude.share_sessions` is on (21.10, D22.5), else the one it ran as;
  - that a session running outside Hive cannot be resumed, only forked;
  - that a remote's session keeps its account;
  - that the log must move first, and that no answer in 30 s is a failure.

  It then types `claude --resume <id> [--fork-session]` into a new shell.
- **Evidence:**
  - `share_sessions` has no reader in `crates/hive/src` or `src-tauri/src`. Only `hive-protocol/src/lib.rs:2363` declares it, so the policy exists only here.
  - The service has the same id rule (`crates/hive/src/sessions.rs:375–379`, `valid_id`, `ID_LIMIT` 64) and its own shell-quoted resume line (`sessions.rs:329`, `resume_command`, sent as `Session.resume_command`). The UI uses that one only for "Copy resume command" (`SessionsView.tsx:507`). So two builders of the same command line exist, one in each language.
- **Proposed change:** one request, `resume_session { id, fork, account? }`. The service:
  - picks the account;
  - moves the log;
  - opens the terminal (it owns the PTYs) with its own `resume_command`;
  - answers with the terminal or a failure.

  The UI keeps only "show its tab when it already runs in Hive". The launch restore (`restore`) would go through the same request.
- **Risk:** medium: the 21.10 / 22.5 / 26.18 tests move to Rust (rule 6: same assertions, other side). Needs a protocol message (catalog in `docs/architecture.md`).
- **Effort:** M.
- **Behaviour:** same.

### R32.4.4 #37: the setup script is started by the UI (P2)

- **Where:**
  - `src/shell/NewWorktreeDialog.tsx:80–89` (the New worktree dialog);
  - `src/shell/PullsView.tsx:105–118` (`useCheckedOut`, a pull request checked out);
  - both through `scriptsOf(settings, project).setup` and `openWith(path, setup)`.
- **What:** #49 says the setup script runs in a terminal of its own after a worktree is created. A worktree is created four ways, and the UI starts setup in two of them:
  - New worktree dialog: setup runs.
  - Pull request checkout: setup runs.
  - Review worktree (`ReviewDialogs.tsx:16–22`, the same `created` handling): setup does not run.
  - The CLI's `hive worktree create` (`crates/hive/src/cli.rs:296`) and Claude Code's `--worktree` hook (`cli.rs:310`): setup does not run. The service creates these worktrees, and nothing in it runs setup. Its only `setup` code is settings validation (`settings.rs:688`, `:1626–1630`).

  The archive script, its counterpart, runs in the service (`daemon/mod.rs:1540–1548`). The `created` handling itself is written three times (`NewWorktreeDialog`, `ReviewDialogs`, `PullsView`): a `useRef` guard plus an effect. The copies already differ (setup or not; "Close" vs "Done").
- **Evidence:** the locations above, and `grep -rn setup crates/hive/src/daemon`.
- **Proposed change:** the service decides that a new worktree gets its setup. It says so in `worktree_created` (e.g. `setup: true`), or, since it owns the PTYs, it opens the setup terminal itself and the app shows it as any new terminal.
- **Risk:** medium.
- **Effort:** M.
- **Behaviour:** same for the dialog and the pull request. Whether review worktrees and worktrees made by the CLI or by `claude --worktree` should run setup too is the human's call: if yes, it **changes #49's reach**.

### R32.4.5 The startup bundle carries the editor and Markdown (P3)

- **Where:**
  - `src/terminals.ts:9` (`import { openLink, safeUrl } from "./shell/Markdown"`);
  - `src/menu.ts:1`, `shell/RunsView.tsx:26`, `viewer/CodeStatus.tsx:3` (`openLink` only);
  - `src/shell/Markdown.tsx:1–13`: `react-markdown`, `rehype-raw`, `rehype-sanitize`, `remark-gfm`, `@codemirror/language-data`, `viewer/languages`;
  - the static imports of `viewer/*` from `RightPanel.tsx` and of `SettingsDialog` from `App.tsx`, `Palette.tsx`, `Hosts.tsx`, `StatusBar.tsx` and `PluginInstallDialog.tsx`.
- **What:** a link opener in the Markdown component's module pulls the whole Markdown and CodeMirror stack into startup, through the terminal manager. 742 KB of the 2.42 MB loaded at startup is code no startup view uses (§2). The startup chunk `index-*.js` grew from 1.7 MB (28.5) to 2.0 MB.
- **Evidence:** §2's source-map attribution.
- **Proposed change:**
  1. Move `openLink` / `safeUrl` to `src/links.ts`.
  2. `React.lazy` the file views (`CodeView`, `EditView`, `TableView`, `Markdown`), the Settings dialog and the Plugins section.
  3. Load the xterm search addon on the first Ctrl+F.

  `SettingsDialog.tsx`'s save queue (`saveSettings`, `requestSettings`, its `useHive.subscribe` at line 160) is used outside the dialog. It moves to its own module first, so lazy-loading the dialog cannot delay a save.

  Expected: about 0.8 MB (a third) less startup JS. Measure with 28.5's cold load (`e2e/baseline.perf.ts`) before and after.
- **Risk:** low to medium: Suspense fallbacks, and e2e specs that time a file's first open.
- **Effort:** M.
- **Behaviour:** same.
- **Priority:** P3, as in 28.5 §5.4: a cold load is ~0.1 s in a browser. Worth doing together with any app cold-start measurement that proves slow (28.5 §6a).

### R32.4.6 A `projects` message re-renders the whole tree (P3)

- **Where:** `src/reduce.ts:284–315` (`case "projects"`).
- **What:** the reducer stores the message's objects as they come, so every `Project` and `Worktree` is new, even when nothing changed. Every `ProjectNode`, `WorktreeNode`, `AgentRow` and their badges render again. The same case also always builds a new `terminals` and `collapsed` object.
- **When the service sends `projects`:**
  - at connect;
  - on Refresh;
  - on a space switch;
  - when a worktree is added or removed outside Hive (`daemon/mod.rs:929–957`, only when an app does not have the list).

  A single worktree's status comes as `worktree_status` and already keeps the other rows' objects (`reduce.ts:533–543`, 9.23).
- **Evidence:** §3: 1 008–1 014 component renders and 38.6–49.4 ms self time (development build) for the same list of 12 projects and 86 worktrees sent again, against 12 renders for an agent state.
- **Proposed change:** `keptProjects(old, new)`, as `keptChanges` (`reduce.ts:79–85`, 19.13) does for changes: keep the old `Worktree` when its fields are equal, and the old `Project` when its fields and worktrees are. Keep `terminals` / `collapsed` when nothing in them moved.
- **Risk:** low.
- **Effort:** S.
- **Behaviour:** same.

### R32.4.7 The open file's tab state lives in two places (P3)

- **Where:** `src/store.ts:191–213` (`FileTab`: `editing`, `edit`, `view`, `text`, `table`) and `:578–582`, `:806–811` (`openFiles`, `openFile`, top-level `editing`, `edit`, and the shown file's `file` / `table`); `src/tabs.ts:41–48` (`fileTabState`), `:64` (the swap on a switch).
- **What:** the shown file's editor state is in the top-level fields. Every other tab's is in its `openFiles` entry. Switching files copies one out and the other in, and every reader has to ask which applies.
- **Evidence:**
  - `fileTabState` checks both places, and is called 9 times.
  - The top-level fields are read 25 times (`s.edit`) and 6 times (`s.editing`), across 10 files.
  - `openFiles.find((t) => isFor(t, f))` is written 7 times (`tabs.ts:46/65/108`, `store.ts:1804`, `viewer/CodeView.tsx:49`, `viewer/EditView.tsx:146`, `viewer/place.ts:87`).

  A change that updates one place and not the other is the bug this invites. The split pairs (25.1) made it worse: a pane beside the shown file keeps its answers in `FileTab.text` / `.table`.
- **Proposed change:** each tab's state only in `openFiles`, with selectors such as `shownTab(s)` / `tabOf(s, f)`. `openFile` stays as the key of the shown one.
- **Risk:** medium: the editor, save and conflict paths and the 28.27 restore all touch it. The existing tests are the guard.
- **Effort:** L.
- **Behaviour:** same.

### R32.4.8 Files too large to follow (P3)

- **Where and what:**
  - `src/store.ts`: 2 568 lines, 152 top-level declarations, `HiveState` with ~157 fields (`:478–888`), 90 of them per host (`HOST_FIELDS`, `:1063–1149`), and 13 module-level subscribers (`:1356–1368`).
  - `src/reduce.ts`: `reduce()` is one 742-line `switch` with 148 cases (`:138–880`).
  - `src/shell/SettingsDialog.tsx`: 2 481 lines, 14 sections and their helpers in one module (and 60 KB of startup bundle, R32.4.5).
  - `src/shell/RightPanel.tsx`: 1 779 lines: `FileView` ~240 lines, `FileTree` ~180, `SeenBox` ~140, the tree builder and drag and drop.
- **Evidence:** a store field is changed in up to four places in one file (type, `initialState`, `HOST_FIELDS`, saved places). The find-in-file "case" list of `reduce` is the only map of the protocol on the UI side.
- **Proposed change:** split by area, without changing behaviour:
  - `store/` modules (files, sessions, hosts, plugins, layout), each owning its fields, actions and subscribers, composed into one zustand store;
  - `reduce` as per-area reducers chosen by message type;
  - one file per Settings section (which also makes them lazy);
  - `RightPanel`'s tree and its drag and drop into `fileTree.ts` / `FileTree.tsx`.
- **Risk:** medium: wide diff, merge conflicts with any parallel UI task. Do it in a quiet wave.
- **Effort:** L.
- **Behaviour:** same.

### R32.4.9 Menus and popovers dismiss and place themselves five ways (P3)

- **Where:**
  - `shell/WorktreeMenu.tsx:79–110` (`ContextMenu`);
  - `shell/LineAuthor.tsx:72–90`;
  - `shell/Hosts.tsx:178–201`;
  - `shell/SpaceSwitcher.tsx:186–243`;
  - `ui/Select.tsx:92–158`.

  The menu position from the event:
  - three helpers: `shell/Sidebar.tsx:268–274`, `shell/SessionsView.tsx:64–73`, `shell/RightPanel.tsx:295–305`;
  - raw `clientX` / `clientY` at `shell/TerminalArea.tsx:255–258`, `:341–344` and `viewer/TableView.tsx:373–380`.
- **What:**
  - **Dismissal differs:**
    - `ContextMenu` and `LinePopover` close on `pointerdown` (capture), `Hosts` and `SpaceSwitcher` on `mousedown` (bubble).
    - Only `ContextMenu` and `Select` close on scroll.
    - `Hosts` and `LinePopover` stay open on resize.
    - Only `ContextMenu` closes on blur.
  - **Placement differs:**
    - `ContextMenu` and `LinePopover` share two identical clamping lines (`WorktreeMenu.tsx:107–108`, `LineAuthor.tsx:88–89`).
    - `SpaceSwitcher` places its list by hand with no right-edge clamp or flip, while `Select` has `placeList` (28.17).
    - `Hosts` has no left clamp.
  - **`SpaceSwitcher` re-implements `Select`'s listbox:** the option row (`Select.tsx:161–179` / `SpaceSwitcher.tsx:268–287`), the keys (`:140–158` / `:219–243`) and the scroll-into-view effect (`:107–109` / `:196–198`).
  - **Keyboard position:** the three helpers each detect a Menu-key event their own way. The comment at `Sidebar.tsx:270` says the key gives no pointer position. The terminal tab, file tab and table menus have no such fallback.
- **Evidence:** the locations above.
- **Proposed change:**
  - one `usePopover({ anchor | point, onClose })` in `src/ui/`: dismissal on pointerdown outside, Esc, scroll, resize and blur, with placement through `placeList`;
  - one `menuPoint(event)` helper;
  - `SpaceSwitcher` built on `Select`'s listbox (`Select` already takes groups, 28.18).
- **Risk:** low to medium. The menu e2e specs guard it.
- **Effort:** M.
- **Behaviour:** same, except the menus that do not close on scroll or blur today would. That is a small UI change for the human, or the hook takes options.

### R32.4.10 Pickers and find bars written twice or three times (P3)

- **Where:**
  - pickers: `shell/WorktreePicker.tsx:31–84`, `shell/CommitPicker.tsx:37–100`, `shell/Palette.tsx:450–546`;
  - find bars: `shell/TerminalSearch.tsx:60–133` and `viewer/searchPanel.tsx:64` (`FindBar`, already reused by `TableView.tsx:353`).
- **What:**
  - **The three pickers share about 35 lines each:**
    - the `dialog picker` with a backdrop click;
    - the ↑/↓/Enter `onKeyDown` with `composing` (`WorktreePicker:40–46`, `CommitPicker:46–52`, `Palette:459–465`);
    - the `picker-search` field;
    - the `picker-row` buttons with `aria-pressed`, `scrollIntoView` and `onMouseEnter` (`WorktreePicker:62–69`, `CommitPicker:75–81`, `Palette:503–511`);
    - the hints footer.

    They differ only by accident: `WorktreePicker`'s input has no `aria-label` (its name comes from the placeholder), and only the palette sets `autoComplete="off"`.
  - **The terminal's find bar re-implements `FindBar`:** case toggle, count with `aria-live`, previous/next, close. About 70 lines, with different icons and order. Some of that may be on purpose, since the terminal searches older or newer output.
- **Proposed change:** a `Picker` component (items, render a row, on choose) used by the three. `TerminalSearch` on `FindBar`, with the direction as a prop if the order must stay.
- **Risk:** low.
- **Effort:** M.
- **Behaviour:** same. The terminal bar's look aligning with the editor's goes to Stage 33.

### R32.4.11 Pull requests and Actions views duplicate each other (P3)

- **Where:**
  - `since`: `shell/PullsView.tsx:62–66` = `shell/RunsView.tsx:38–42`;
  - `usePullBadges` `:437–444` = `useRunBadges` `:381–389`;
  - `PullBadge` `:412–431` = `RunBadge` `:356–375`;
  - the check marks `CHECK` `:50–55` / `MARK` `:30`;
  - the "Updated … / Refresh" toolbar `:153–163` / `:92–101`.
- **What:** about 50 lines written twice, differing only in the transport call and the panel view.
- **Proposed change:** shared `since`, a `useBadges(list)` hook, a `PanelBadge` component and one checks table in `src/shell/checks.tsx`.
- **Risk:** low.
- **Effort:** S.
- **Behaviour:** same.

### R32.4.12 Small helpers written several times (P3)

| Helper | Copies | Already different? |
|---|---|---|
| "… ago" | `sessions.ts:200–207` (`ago`: "now", "5m ago", "2d ago", then a date) for sessions, pull requests, runs, provenance and comments; the inbox's `Ago` (`shell/TitleBar.tsx:357–358`) is `useElapsed` + " ago" | Yes: the inbox says "0s ago" and "50h ago" where the rest says "now" and "2d ago" |
| Duration | `notify.ts:366–370` (seconds), `runs.ts:69–78` (ISO times) | Same output, different code |
| Plural | `plural` (`shell/Sidebar.tsx:275`) = `counted` (`shell/UninstallDialog.tsx:28`), plus 8 inline ternaries (e.g. `reduce.ts:506`, `FileMenu.tsx:112`, `RightPanel.tsx:927`) | No |
| Base name / folder | `fileName` exists (`tabs.ts:446`); re-done at `notify.ts:361`, `ReferencesView.tsx:65/69/70`, `RightPanel.tsx:290/706/709–711/1315`, `FileMenu.tsx:137/146`, `Palette.tsx:325`, `languages.ts:369`, `sessions.ts:215–218` | Only `SpaceDialog.tsx:66` and `SettingsDialog.tsx:1633` also split on `\` |
| Worktree lookup | `findWorktree` / `owner` (`store.ts:1657–1662`); `worktreeAt` in `tabs.ts:431–437` (by `id`) **and** in `presence.ts:52–56` (by `path`); `Palette.tsx:224`, `SessionsView.tsx:176`, `store.ts:2316`, `notify.ts:86/326` | Two exported functions with one name match different fields. Harmless today (a worktree's id is its path, `hive-protocol` `Worktree.id`), a trap if that changes |
| `findWorktree(s.projects, s.modalWorktree)` selector | 8 dialogs (e.g. `PushDialog.tsx:14`, `WorktreeMenu.tsx:469/525`) | No |
| Storage write in try/catch | 12 (`persist.ts` ×8, `AddProjectDialog.tsx:27/44`, `viewer/target.ts`, `theme.ts:100`) | No |
| Copy to clipboard with a toast | `sessions.ts:168–172`, `WorktreeMenu.tsx:153–157` | Yes: "Copied the path" vs "Copied /path" |
| Modifier keys | `following.ts:99` (with `Fn`, `AltGraph`), `terminals.ts:1188` (without) | Yes, perhaps on purpose |
| LRU trim of a Map | `shell/panelPlace.ts:27–35`, `:51–58` | No |
| `` `${view}\n${host ?? ""}\n${worktree}` `` | `shell/panelPlace.ts:20`, `pluginViews.ts:17`; `host ?? ""` inline where `hostKey` exists (`tabs.ts:330`, `viewer/review.tsx:163`, `TitleBar.tsx:238`) | No |
| Debounced request effect | `FolderField.tsx:62`, `Palette.tsx:414`, `RightPanel.tsx:778` (both `searchFiles` with `SEARCH_DELAY_MS`), `SettingsDialog.tsx:188` | No |

- **Proposed change:** one home each:
  - `src/format.ts`: ago, duration, plural, date;
  - `src/paths.ts`: base name, folder;
  - `persist.ts`'s `save(key, value)`;
  - `store.ts`'s lookups, with the presence one renamed `worktreeByPath`;
  - `useDebounced(fn, ms, deps)`.

  The inbox's "… ago" becomes `ago`. That changes its text ("2d ago" instead of "50h ago"), a small UI change for the human.
- **Risk:** low.
- **Effort:** S.
- **Behaviour:** same, apart from the inbox text.

### R32.4.13 The commit picker's dates are UTC (P3)

- **Where:** `src/shell/CommitPicker.tsx:9` (`day = (ms) => new Date(ms).toISOString().slice(0, 10)`), shown at `:86`.
- **What:** the date is the UTC day. At UTC−3, a commit made after 21:00 shows as the next day. Every other date in the app is local (`sessions.ts:206`, `WorktreeMenu.tsx:425`, `toLocaleDateString`).
- **Proposed change:** the local `YYYY-MM-DD` (from `getFullYear` / `getMonth` / `getDate`), or the shared date format of R32.4.12.
- **Risk:** none.
- **Effort:** S.
- **Behaviour:** a bug fix: a test that pins the UTC day would change.

### R32.4.14 #37: alerts that the UI decides (P3)

- **Where:** `src/notify.ts:215–237` (`mentioned`) and `:417–473` (`linkChanged`, `summarize`, `SUMMARY_MS`).
- **What:** the module's header (`:31–34`) says it only presents the alerts the service decided, and "Nothing here computes a state or a transition". Two alert decisions are made here anyway:
  - **A mention (29.17):** the UI decides whether it alerts (tone and OS notification): new since the host's first list, unread, and not in view.
  - **A remote reconnect (26.18):** the UI snapshots the pending states, holds the alerts 1.5 s, then diffs the states to raise one summary.

  For agents the service decides `alert` and `notify` from the view the app reports (`docs/hive.md` item 5). `Mentions { items }` (`hive-protocol/src/lib.rs:1173–1175`) carries neither flag.
- **Proposed change:** the service marks a mention that should alert (it knows what is read and, from `set_view`, what is shown), and sends the reconnect summary itself. `notify.ts` then only presents.
- **Risk:** medium: timing behaviour moves across the boundary.
- **Effort:** M.
- **Behaviour:** same.

### R32.4.15 #37: rules copied from the service (P3)

- **Where and what:**
  - `store.ts:1834–1837`: `isTable` / `isWorkbook` by regex. Rust decides with `Path::extension()` (`table.rs:24–31`, `workbook.rs:47–60`). They disagree on a file named `.csv`, which Rust reads as no table (`table.rs:209`) and TypeScript as one.
  - `store.ts:2382–2387` (`spaceAccount`): an unknown account folder falls back to the default, "as the service takes it". This copies `settings.rs:293–296` (`Store::known`).
  - `shell/SettingsDialog.tsx:816–822` (`themeId`): the UI makes a new theme's id. The service only checks it (`theme.rs:530–539`).
  - `reduce.ts:944–957` (`deletedFiles`): a tab closes when a file left the listing. The service's watcher knows a deletion but has no event for one made outside Hive (only `file_deleted` for its own).
  - `src/contrast.ts`: product code imported only by `contrast.test.ts` and `presence.test.ts`. Its rules were ported to `crates/hive/src/contrast.rs` (28.16), whose `passes_aa` is in turn called only by tests (`docs/review/service-core.md`, its note for 32.4).
- **Evidence:** the pairs above.
- **Proposed change:**
  - the service sends a file's kind (`table` / `workbook` / text), or the UI asks for the table and takes the answer;
  - the space's resolved account comes with the spaces;
  - `create_theme` takes a name and returns the id;
  - a `files_deleted` event replaces the diff;
  - `contrast.ts` moves to a test helper (or goes, if the tests can use the Rust vectors).

  The protocol limits copied in `viewer/codeSync.ts:9–21` and `occurrences.ts:30` are flow control the UI needs. They are fine, but could come from `welcome` so they cannot drift.
- **Risk:** low each.
- **Effort:** S each (M together).
- **Behaviour:** same, apart from a file named exactly `.csv`.

### R32.4.16 Type casts (P3)

- **Where:**
  - `shell/SettingsDialog.tsx:729/745/761/980` (`v as Settings["terminal"]["cursor_style"]` and the like);
  - `store.ts:1163/1167/1238/1271/2057` (`as HostData` / `as Partial<HostData>`);
  - `store.ts:1526/2186/2214` (`as PaneId`).
- **What:** product code has no `any`, no non-null `!`, no `@ts-ignore`, and one `as unknown as` (`viewer/grammarWorker.ts:60`, the worker's global, legitimate). It has 162 `as` casts:
  - about 50 are DOM narrowing (`as HTMLElement`, `as Node`), which is idiomatic;
  - the rest are listed above.

  `Select` takes `string` values, so each settings select casts its value back to the union. The `HostData` casts turn a `Partial` built from `HOST_FIELDS` into the full type, so a field missing from `HOST_FIELDS` would type-check.
- **Proposed change:**
  - `Select<V extends string>`, removing the 4 casts;
  - `hostData` typed through a mapped type over `HOST_FIELDS` (a `satisfies` check is already there for the keys), so the full `HostData` is proven, not asserted.
- **Risk:** none.
- **Effort:** S.
- **Behaviour:** same.

## 6. For other areas

- **32.2 (git and files):** the service sends a worktree's whole file listing after every change (`files`, `WorktreeFiles`). With 20 000 paths:
  - `apply` takes 1–4.5 ms;
  - the Files view's tree rebuild takes 20–33 ms (development build) on each change (§3).

  The app side pays for the same message too: R32.3.6 (`docs/review/app.md`) measured `pump`'s parse and re-serialization at 2.8–5.7 ms for a 3 MiB `files`. A delta (`files_changed { added, removed }`) or a coalescing window in the service would make all three proportional to the change. A `files_deleted` event would also let R32.4.15's `deletedFiles` go.
- **32.1 (service core):** the new requests and fields that R32.4.3 (`resume_session`), R32.4.4 (setup on `worktree_created`), R32.4.14 (a mention's `alert` / `notify`, the reconnect summary) and R32.4.15 (a file's kind, a space's resolved account, a theme id) propose. Each is a `Control` variant or field plus a handler.
- **32.5 (security):** the UI types two command lines into a shell:
  - `claude --resume <id>` (`sessions.ts:38–41`), guarded by a TypeScript copy of the id rule;
  - the setup script (`openWith`, by design).

  R32.4.3 moves the first into the service's already shell-quoted `resume_command`.
- **Stage 33 (UX):**
  - the inbox's "50h ago" (R32.4.12);
  - the terminal and editor find bars' different icons and order (R32.4.10);
  - `WorktreePicker`'s input named only by its placeholder;
  - menus that do not close on scroll or blur (R32.4.9).

## 7. Checked with no finding

- **Re-renders on the hot paths:** terminal output, typing, agent states and usage, window focus (§3). The React Compiler and the narrow selectors do their job. The 17 hand-written `useMemo` / `useCallback` / `memo` (8 files) were not measured as a problem, and the `react-best-practices` skill says not to add more without a profile.
- **Effects, listeners, timers:** §4.
- **The transport:** `transport/tauri.ts` is a thin table of commands. Failures surface as toasts (`send`), the code queries stay quiet (`quiet`), and requests go to the shown host (`hosted`). `pickTransport` keeps the mock out of the app's bundle. Service messages enter only through `apply` (`reduce.ts:1119`).
- **Stored UI state:** every `localStorage` read (`persist.ts`, `viewer/target.ts`, `theme.ts`) parses into `unknown` and validates before use. The writes swallow a full or blocked storage. Only the try/catch is duplicated (R32.4.12).
- **`@phosphor-icons/react` barrel imports** (26 files): tree-shaken correctly by Vite. Direct imports would not shrink the bundle (§2).
- **#37:** `git.ts`, `pulls.ts`, `runs.ts`, `provenance.ts`, `attention.ts`, `tray.ts`, `usage.ts`, `follow.ts`, `viewer/buffer.ts`, `save.ts`, `gutterMarkers.ts`, `target.ts`, `lineAuthor.ts` and `keymap.ts` only present what the service decided, keep UI state, or (gutter markers) compare an unsaved buffer the service cannot see (#31).

*Done: `docs/review/frontend.md`, 16 findings (R32.4.1–16: 1 P1, 3 P2, 12 P3) for 32.7; nothing changed. Bundle measured (2.42 MB of JS at startup, 742 KB of it editor and Markdown code no startup view needs). Renders profiled on the mock with 86 worktrees, 47 agents and 20 terminals (terminal output and agent states render only what changed; a `projects` message re-renders ~1 000 components). A leak check of 6 mount/unmount cycles: no node or listener left. P1: the destructive dialogs focus Delete, so Enter twice force-deletes a worktree with uncommitted files.*

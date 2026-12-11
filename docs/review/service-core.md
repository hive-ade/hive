# Review 32.1: the service's core

Task 32.1 (`TODO.md`). An audit (D31.1): nothing here changed product code, a test, a script or a workflow. Each finding is for the human to accept or refuse at 32.7. Every proposed change keeps today's behaviour and tests (D31.2), unless its "Behaviour" line says otherwise.

- **Commit audited:** `508f8696` (`main`, 2026-12-11).
- **Machine:** Apple M5 (10 cores), 24 GB, macOS 27.2.1. rustc/cargo 1.99.1, clippy 0.1.99, cargo-machete 0.9.2. A nightly toolchain (already on the host for `cargo fuzz`) was used once, for `-Zprint-type-sizes`.
- **Scope:** `crates/hive-protocol`; in `crates/hive`: the daemon (`daemon/mod.rs`, `app.rs`, `terminals.rs`, `session.rs`, `agents.rs`, `usage.rs`, `claim.rs`, `drive.rs`), terminals and PTYs (`terminal.rs`, `osc.rs`, `procs.rs`, `watch.rs`), the ring buffer and its fan-out (`ring.rs`, `fanout.rs`), hooks (`hook.rs`, `slim.rs`, `wrapper.rs`), agent states (`states.rs`, `transcript.rs`, `statusline.rs`), sessions (`sessions.rs`, `session_watch.rs`), settings (`settings.rs`) and the socket (`paths.rs`, `claim.rs`). The daemon's sharing (`daemon/share*`) and plugin (`daemon/plugins*`) parts were read only where the core's paths go through them. Git, worktrees, files, search, `gh` and the remote are 32.2's; the Tauri app 32.3's; the frontend 32.4's; trust boundaries 32.5's. The tooling (31.1, `docs/review/tooling.md`) and the performance baselines (28.5/29.8, `docs/review/performance.md`) are cited, not repeated.
- **Environment:** every measurement ran in throwaway folders under `/var/tmp/hive-32.1` (its own `HOME`, `XDG_CONFIG_HOME`, `GIT_CONFIG_NOSYSTEM`), with its own target folder. Nothing read or wrote the real `HOME`, `~/.claude` or Hive's folders, no `claude` ran, and no window opened. The throwaway probe crates and scripts stayed there; none is in the repository.

## 1. Summary

| Id | Finding | Priority | Effort |
|---|---|---|---|
| R32.1.1 | Requests that wait inline in the owner app's frame loop (`get_diagnostics`: the login shell, up to 5 s; `remove_account`: `remove_dir_all`): meanwhile that app's typing, acks and resizes wait | P2 | S |
| R32.1.2 | `projects::holder` canonicalizes every worktree on each call: ~244 µs per call with 60 worktrees, up to 500 calls per Sessions list (~0.12 s), one per finished tool | P2 | S |
| R32.1.3 | A terminal's input queue is unbounded: input to a program that does not read stdin piles up in the service | P2 | M |
| R32.1.4 | `app_frame` is one function of 917 lines with 106 match arms | P2 | M |
| R32.1.5 | `State` has 64 fields, its lock order lives in a comment, and 19 `impl State` blocks in 11 files reach into all of it | P3 | L |
| R32.1.6 | `Control` is 536 bytes because of five large variants; the frequent messages are small | P3 | S |
| R32.1.7 | `hive-protocol/src/lib.rs` holds 4 118 lines of code in one file, 1 950 of them the `Control` enum | P3 | M |
| R32.1.8 | Watched and replayed terminal output is copied twice, once through a byte-by-byte iterator 4–5× slower than a slice copy | P3 | S |
| R32.1.9 | Poison-tolerant locking written out ~120 times: 9 `fn lock` copies, 37 guard accessors, 76 inline | P3 | S |
| R32.1.10 | 7 `async fn`s never await, `to_app` among them (~30 callers): the lock reasoning reads "held across an await" where nothing yields | P3 | S |
| R32.1.11 | `daemon.log`: no time on any line, no size bound within a run; a failing runtime-folder check logs every 2 s | P3 | S |
| R32.1.12 | A corrupt `usage.json` is dropped without a log line, then overwritten | P3 | S |
| R32.1.13 | `Agent::background_count` is built into the product but only tests call it | P3 | S |

**In short.** No P1. The core is in good shape on the axes the task names. There is no `unwrap`/`expect`/`panic!` outside tests, no unused dependency and no unused protocol message. Every read of untrusted input has a bound (hook payloads, logs, transcripts, statusline input). Every service file is written atomically with mode `0600`. Terminal output is flow-controlled end to end (28.5 measured it flat under a flood). The four P2s are latency and robustness: two places where one slow operation holds up something unrelated (R32.1.1, R32.1.2), one queue with no bound (R32.1.3), and one function too big to follow (R32.1.4). The P3s are size, copies and boilerplate.

## 2. How the code was audited

| What | How | Result |
|---|---|---|
| `unwrap`/`expect`/`panic!`/`todo!` outside tests | `cargo clippy -p hive -p hive-protocol --lib --bins -- -W clippy::unwrap_used -W clippy::expect_used -W clippy::panic -W clippy::todo -W clippy::unimplemented` (throwaway run, its own target folder, nothing committed) | **0** |
| Unused dependencies | `cargo machete` | none |
| Unused items | the same throwaway clippy run with `-W clippy::pedantic -W clippy::nursery -W unreachable_pub` and the compiler's `dead_code` (on by default, so `-D warnings` keeps it at zero); a throwaway script for `pub`, `pub(crate)` and `pub(super)` functions of `hive` and `hive-protocol` named nowhere else in non-test code of `crates/` and `src-tauri/` | 1 in scope (R32.1.13), 2 for other areas (§5) |
| Unused protocol messages | a throwaway script: each of the 265 `Control` variants, named as `Control::X` in Rust outside `hive-protocol` and as its tag in `src/` | each is used by the service, the app or the CLI |
| Codebase-memory graph's dead-code query | not available to this agent | replaced by the two rows above |
| Locks and async | read the code; clippy's `significant_drop_in_scrutinee` (10), `significant_drop_tightening` (108), `unused_async` (7), `large_futures` (5) | no std guard is held across an await (spawned tasks would not compile, and the State doc says why); R32.1.1, R32.1.10 |
| Type sizes | `RUSTFLAGS=-Zprint-type-sizes cargo +nightly build -p hive-protocol --release` | R32.1.6 |
| Hot paths | read the PTY copy loop, `Output`, `Ring`, `Fanout`, the hook connection, `Agent::apply`; release-build probes against the crates (below) | R32.1.2, R32.1.8 |

The pedantic and nursery lints counted 1 750 warnings. Most are style (`must_use_candidate` 337, `missing_errors_doc` 242, `too_long_first_doc_paragraph` 219, `clone_on_ref_ptr` 167, …) and are left out. The `needless_collect` hits in `daemon/terminals.rs:30,277` and `states.rs:267` were read and are deliberate: each collect releases a lock or a borrow before the next call. They are not findings.

**Measurements** (release builds of throwaway probes linking `hive` and `hive-protocol` at this commit; the 1-minute load average is shown with each figure, because other agents were using the machine; each probe ran twice):

| Probe | Result | Load (1 min) |
|---|---|---|
| `Ring::push`, 3 MiB in 4 KiB writes into the 1 MiB ring | 136 µs (~22 GiB/s) | 8.3 |
| `Ring::since(start)`, the whole 1 MiB | 18–25 µs per call | 8.3 |
| `Ring::read(start, 512 KiB)` (a watcher's window) | 78–92 µs per call | 8.3 |
| The same 1 MiB copied from a `VecDeque` by `as_slices` + `extend_from_slice` | 13–14 µs per call | 8.3 |
| An `ack` control frame: encode / decode + parse | 54–59 ns / 110 ns | 8.3 |
| `Projects::list()`, cached, 10 repositories × 6 worktrees | 5.3–5.4 µs | 4.8–5.0 |
| `projects::place(list, cwd)`, same projects | 243–244 µs | 4.8–5.0 |
| `forget()` + `list()` (git runs), same projects | 32.8–33.1 ms | 4.8–5.0 |

## 3. Module sizes

Lines of code before each file's test module (total with tests in brackets):

| File | Code | Notes |
|---|---|---|
| `hive-protocol/src/lib.rs` | 4 118 (6 656) | `Control`: 265 variants, lines 160–2116 (R32.1.7) |
| `daemon/mod.rs` | 2 617 (3 403) | `State`: 64 fields (513–671); `impl State` 697–2382, 107 methods (R32.1.5) |
| `daemon/app.rs` | 1 514 (2 474) | `app_frame` 498–1415 (R32.1.4) |
| `terminal.rs` | 1 400 (1 827) | Unix and Windows shells in one file; Windows parts gated |
| `daemon/session.rs` | 996 | |
| `settings.rs` | 885 (2 380) | |
| `states.rs` | 833 (2 690) | `Agent::apply` 249–396 (148 lines, documented rule by rule) |
| `sessions.rs` | 813 (1 850) | |
| `daemon/terminals.rs` | 751 (1 425) | |

## 4. Findings

### R32.1.1 Slow requests run inline in the owner app's frame loop (P2)

- **Where:** `crates/hive/src/daemon/app.rs:446` (the loop awaits `app_frame` for each frame, one after another). The arms are `app.rs:830` (`GetDiagnostics`) and `app.rs:656` (`RemoveAccount`). The waits come from `daemon/mod.rs:878-886` (`users_path`), `wrapper.rs:190` (`SHELL_TIMEOUT` 5 s) and `settings.rs:273` (`remove_dir_all`).
- **What:** the owner app's frames are handled in order, in the connection's own task. Most slow requests are handed off (`work.spawn`, `state.projects(…)`, `change_worktrees`, `sessions(…)`), but a few are not:
  - `GetDiagnostics` awaits `user_claude()`. The first time in a service's life, that waits for the user's login shell to print its `PATH`, up to `SHELL_TIMEOUT` (5 s; the PATH is asked for lazily, never at start, 9.20). It then runs `git::current` in `block_in_place`, which waits for the start-up git resolution (up to 2 s, per the comment at `app.rs:836`).
  - `RemoveAccount` with `delete_folder` runs `std::fs::remove_dir_all` on the account's Claude folder (`block_in_place`, `app.rs:661`). That folder holds every session log of the account.
  - Smaller ones of the same kind: `CreateAccount`, `SetSettings`, `ListUninstall`, the theme requests and `DeleteSpace` (one or two `block_in_place` each, on small files).
- **Why it matters:** while one of these runs, the same app's later frames wait behind it. These include typed input, `ack`s (so a terminal's output stops once it has 512 KiB unacknowledged, 9.19), `resize` and `view`. Opening Settings (its Diagnostics section sends `get_diagnostics` on mount, `src/shell/SettingsDialog.tsx:1308`) for the first time after a service start can freeze typing in every terminal for as long as the user's shell config takes to load, at most 5 s. Removing an account with a large history freezes them for the whole delete.
- **Proposed change:** run these two arms through the session's `work.spawn`, as `AddProject`, `InitGit` and `RemoveProject` already do (`app.rs:858-889`), and reply from there. The small file requests can stay inline.
- **Risk:** low. The reply to these requests could then come after the reply to a later request from the same app. The app does not order on them: it waits for `diagnostics` or `settings` by type. **Effort:** S. **Behaviour:** same.

### R32.1.2 `projects::holder` canonicalizes every worktree on each call (P2)

- **Where:** `crates/hive/src/projects.rs:791-799` (`holder`, used by `place`). Callers: `sessions.rs:612` (once per log while listing, up to `LIST_LIMIT` 500 sessions, `sessions.rs:481`), `provenance.rs:560` and `:593` (each `ToolFinished`/`TurnFinished` hook event, and each edit recorded), `daemon/agents.rs:94` (a subagent's new cwd, under the agents lock), `daemon/terminals.rs:419`, `daemon/mod.rs:1545`, `daemon/code.rs:45`.
- **What:** `holder` calls `canonical` (`realpath`, a filesystem walk) on every worktree of every project each time it is asked where one path lies. The worktree paths do not change between two listings.
- **Evidence:** measured with 10 repositories of 6 worktrees each (§2): `place` takes **243–244 µs per call**, and the cached `list()` takes 5 µs. The cost grows with the worktree count. A Sessions list that reads 500 logs spends about **500 × 244 µs ≈ 0.12 s** in `realpath` alone (derived from the measured per-call figure). It is read again at most every 2 s while an agent writes its log and the list is shown (`session_watch::MAX_DELAY`). Each finished tool pays one call on the hook's path, before its state is applied (`daemon/app.rs:200-206` runs the provenance before `state.saw`).
- **Proposed change:** canonicalize each worktree's path once, when its project is listed (`Projects::listed`, which caches per project until `forget()`), and keep it beside the `Worktree` (a service-side field, not sent), or build a `Vec<(PathBuf, …)>` once per `Sessions::list` call. `holder` then canonicalizes only the `cwd` it is given.
- **Risk:** low. A worktree path that becomes a link to somewhere else between two listings would be matched by its old target until the next `forget()`. The listing itself is already cached that long. **Effort:** S. **Behaviour:** same.

### R32.1.3 A terminal's input queue has no bound (P2)

- **Where:** `crates/hive/src/daemon/terminals.rs:233-244` (`State::input`, `let _ = terminal.send(input)`), `terminal.rs:1362-1370` (`feed`: `write_all` per message), the queue type in `daemon/mod.rs:545` (`mpsc::UnboundedSender<Input>`). Teammates' input arrives at `daemon/share.rs:1008`.
- **What:** the app's typed and pasted bytes go into an unbounded queue per terminal. `feed` writes them to the PTY one message at a time. Once the program in the terminal stops reading stdin (a stopped job, a program busy or blocked, a full tty input buffer), `write_all` waits, and every later input frame stays queued in the service, each up to `MAX_PAYLOAD` (4 MiB).
- **Why it matters:** output has a bound per terminal (`HIGH_WATER`, 9.19), so a flooding program cannot grow the service. Input has none. A large paste into a terminal whose program does not read sits in memory, and so does a stuck app or bridge that keeps resending. On a shared service, a Collaborator may send up to `RATE_BYTES` (16 MiB) per second (`daemon/session.rs:39`), and all of it can pile up. A Collaborator can already run anything in their own terminal, so this is robustness, not a new privilege. The sharp-edges checklist's **Bounds** line ("unbounded means a DoS") applies.
- **Proposed change:** count the bytes queued per terminal (an `AtomicUsize` beside the sender, lowered by `feed` after each write) and refuse input past a cap (e.g. 4 MiB, one frame) with the terminal's existing error path. Alternatively, use a bounded channel and stop reading that session's frames while it is full. That is simpler, but it would also stop the session's `ack`s, so the first option is better.
- **Risk:** low, if the cap is above any paste the app sends in one go. **Effort:** M. **Behaviour:** the same below the cap. The cap and what the user sees past it are new, so the human decides them (sharp-edges: what 0 means, and the user sees the refusal rather than losing bytes silently).

### R32.1.4 `app_frame` is 917 lines (P2)

- **Where:** `crates/hive/src/daemon/app.rs:498-1415`.
- **What:** one `match` over 106 arms (some cover several variants) handles every owner request: terminals, files, settings, accounts, themes, plugins, uninstall, projects, spaces, worktrees, pull requests, comments, sharing, code intelligence. Each arm mixes decoding, threading choices (`block_in_place`, `work.spawn`, inline) and replying. clippy's `too_many_lines` puts it at 917/100. The next largest function in the core is `roles::rule` at 318 lines, and that one is a single table on purpose.
- **Why it matters:** it is the file every new request touches (the brief's "new service request" recipe), so it is a conflict hot spot for parallel tasks. R32.1.1 above went unseen because nothing groups the arms by how they run. A reader cannot see which requests block the frame loop without reading all 917 lines.
- **Proposed change:** keep `app_frame` as the dispatcher and move each area's arms into a function in the module that already owns that area's `impl State` (`terminals.rs`, `plugins.rs`, `code.rs`, `presence.rs`, plus new `settings`, `projects` and `pulls` modules under `daemon/`), each returning `Option<bool>` as today. The move is mechanical. Arm order does not matter in a `match` on distinct variants.
- **Risk:** low. The tests drive requests through the socket, so they do not change. The mutants of the moved lines are the same mutants. **Effort:** M. **Behaviour:** same.

### R32.1.5 `State` holds everything (P3)

- **Where:** `crates/hive/src/daemon/mod.rs:513-671` (64 fields), the lock order in its doc comment (`mod.rs:508-512`), and 19 `impl State` blocks in 11 files (`daemon/{agents,alerting,app,code,drive,mod,plugins,plugins/views,presence,share,terminals}.rs`).
- **What:** one struct holds the terminal registry (`terminals`, `inputs`, `kept`, `terminal_worktrees`, `listed`, `issued`, `foreign`, `in_scope`, `drives`), the agents, the plugins (`plugins`, `plugins_reload`, `plugin_changes`, `plugin_watches`, `plugins_poke`, `plugin_servers`, `plugins_read`, `plugin_hosts`, `plugins_off`, `plugin_shown`, `plugin_views`), the themes, usage, power, sharing and more. Twenty of the fields are std mutexes and nine are tokio ones; 14 accessor methods hand out the std guards. Any module can take any lock. The order `terminals → agents → a session's watching` is enforced only by review.
- **Why it matters:** the terminal registry alone is 8 maps keyed by the same terminal id, each with its own lock. A terminal's end has to remove it from each of them by hand, in two places: `pump`'s exit (`daemon/terminals.rs:665-670`: four maps) and `forget_terminal` (`daemon/terminals.rs:692-701`: two more, and the drives). A forgotten one is a leak. Grouping them would make "a terminal's entries" one value.
- **Proposed change:** in steps, each its own task: (1) a `Terminals` sub-struct for the per-terminal maps, with `open`/`forget` methods that keep them consistent; (2) a `Plugins` sub-struct for the eleven plugin fields; (3) a `Themes` one. `State` keeps the cross-cutting locks, and the lock order is written on the sub-structs' methods.
- **Risk:** medium (lock scopes move). **Effort:** L. **Behaviour:** same.

### R32.1.6 `Control` is 536 bytes (P3)

- **Where:** `crates/hive-protocol/src/lib.rs:160` (`enum Control`).
- **Evidence:** `-Zprint-type-sizes`: `Control` 536 bytes. The largest variants are `Settings` 536, `SetSettings` 520, `Pull` 392, `Run` 352 and `PluginReview` 352; the next is `WorktreeCreated` at 232. The frequent messages (`ack`, `agent_state`, `badge`, `terminal_exited`) need a few dozen bytes. Every `Control` value takes 536 bytes on the stack, in each `Cow<Control>`, `Vec<Control>` and future that holds one. clippy's `large_futures` found 33–35 KB futures (in plugin code, §5).
- **Proposed change:** box the payloads of those five variants (`Settings { settings: Box<Settings> }`, and so on), as `ResolvedTheme` (`lib.rs:1824`) and `LineEdit` (`lib.rs:3212`) already are. serde reads and writes a `Box<T>` exactly as a `T`, so the wire format does not change. `Control` would then be 232 bytes.
- **Risk:** low: the compiler finds every construction and match site. **Effort:** S. **Behaviour:** same (the JSON is byte-identical).

### R32.1.7 `hive-protocol/src/lib.rs` is one 4 118-line file (P3)

- **Where:** `crates/hive-protocol/src/lib.rs` (4 118 lines of code, plus 2 538 of tests).
- **What:** the frame codec, `Control` (1 950 lines), settings, spaces, pull requests and Actions runs, agents and events, files, changes and comments all live in one file. The crate already splits `keymap`, `multiplayer`, `plugin` and `theme` into modules.
- **Why it matters:** every new message edits this file, the same conflict hot spot as R32.1.4. Settings types (lines 2162–2700) and pull request types (2704–2900) have nothing to do with framing.
- **Proposed change:** move the payload types into modules by area (`settings`, `pulls`, `agents`, `files`, `changes`) and re-export them from the root (`pub use settings::*;`), so every `hive_protocol::X` path and the app's imports stay valid. `Control` itself can stay in `lib.rs`.
- **Risk:** low. **Effort:** M (mechanical). **Behaviour:** same.

### R32.1.8 Copies on the watched and replayed terminal output (P3)

- **Where:** `crates/hive/src/ring.rs:56` (`Ring::read`: `range(skip..).take(max).copied().collect()`), `ring.rs:49` (`since`), `terminal.rs:145-149` (`Watcher::send`), `terminal.rs:279-282` and `:310-313` (replays), and `terminal.rs:215` (each PTY read).
- **What and evidence:** a watcher's share of a terminal (29.14a) is read from the ring with `take(max)`. That stops `collect` from copying the `VecDeque`'s two slices in bulk, so it goes byte by byte: **78–92 µs per 512 KiB**, against **18–25 µs per 1 MiB** for `since` (no `take`) and 13–14 µs for an `as_slices` copy (§2). The `Vec` it returns is then copied again into a `Bytes` for each 64 KiB chunk (`Bytes::copy_from_slice`). Replays (`reattach`, `drive`) make the same second copy. A flooding terminal at 35 MiB/s (28.5) costs each watcher about 6 ms of copying per second, under the terminal's sink lock.
- **Proposed change:** `Ring::read`/`since` copy from `as_slices()` with `extend_from_slice`. `Out` and the replays turn their `Vec` into one `Bytes` (`Bytes::from(vec)`) and send `slice(..)`s of it, which copies nothing. Optionally, `copy` (`daemon/terminals.rs:707`) can read into a `BytesMut` and `split().freeze()` each read, which saves the copy in `Output::send`.
- **Risk:** low. The ring and fan-out tests cover offsets and resets. **Effort:** S. **Behaviour:** same.

### R32.1.9 Poison-tolerant locking written out ~120 times (P3)

- **Where:** 9 copies of `fn lock<T>(&Mutex<T>) -> MutexGuard<T>` (`code.rs:272`, `snapshot.rs:789`, `plugins/host.rs:272`, `plugins/calls.rs:187`, `code/server.rs:120`, `daemon/session.rs:44`, `daemon/share.rs:235`, `daemon/drive.rs:43`, and `hive-plugins/src/calls.rs:24`). There are also 37 functions in `crates/hive/src` that return a guard (14 of them `State` accessors in `daemon/`) and 76 inline `.unwrap_or_else(PoisonError::into_inner)` in 35 files.
- **What:** each one is the same line: take the lock, and ignore poisoning (a panic elsewhere must not stop the service, since `unwrap` is banned).
- **Proposed change:** one `pub(crate) trait LockExt { fn locked(&self) -> MutexGuard<'_, T>; }` in a small `sync` module, implemented for `std::sync::Mutex`. The 9 copies and the inline calls use it. The accessors become one-liners, or go away.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

### R32.1.10 `async fn`s that never await (P3)

- **Where:** `daemon/mod.rs:1172` (`to_app`), `:1254` (`send_settings`), `:1596` (`answer`), `:2285` (`rescript`), `daemon/agents.rs:353` (`expire_background`), `daemon/terminals.rs:48` (`terminals_changed`), `:298` (`attach`). Found by clippy's `unused_async`.
- **What:** `to_app` only queues frames (`Session::deliver` sends to an unbounded channel), but it is `async`, and about 30 call sites `.await` it, several while holding the `agents` or `terminals` tokio lock (e.g. `daemon/terminals.rs:676-679`, `app.rs:175-179`).
- **Why it matters:** the State doc's lock rules are phrased in terms of awaits ("never held across an await"). An `.await` that cannot yield makes those paths look as if they suspend under a lock when they do not. Every caller also builds a future it does not need. With the 7 made plain `fn`s, the places that really suspend under a lock are the ones left with `.await`.
- **Proposed change:** drop `async` from the 7 and their `.await`s. The compiler finds every site.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

### R32.1.11 `daemon.log`: no time, no bound within a run (P3)

- **Where:** 61 `eprintln!` sites in `crates/hive/src` (29 in the core files), written to `daemon.log` (`bridge.rs:168-176`). The log is rotated only when the service starts (`open_log`, `bridge.rs:191`). The repeating line is `daemon/claim.rs:61`, run every `CLAIM_CHECK` (2 s, `daemon/mod.rs:69`).
- **What:** no line carries a time, so a log covering days of one service cannot say when something happened, or in what order relative to the app's own log. Nothing bounds its size while the service runs. One path repeats forever: a runtime-folder check that keeps failing (`Problem::Passing`) logs one line every 2 s, 43 200 lines a day. Only the accept loop limits its own log rate (`log_due`, `mod.rs:291`).
- **Proposed change:** a `log!` macro (no new dependency) that prefixes each line with the UTC time and replaces `eprintln!` in the service. Rate-limit the claim warning as `log_due` does. Optionally, cap the file (e.g. rotate past 10 MB). The app's own logging is 32.3's.
- **Risk:** none. **Effort:** S. **Behaviour:** same (log format only).

### R32.1.12 A corrupt `usage.json` is dropped without a word (P3)

- **Where:** `crates/hive/src/daemon/usage.rs:136-142` (`Usage::load`: `.ok()` on the read, `.ok()` on the parse).
- **What:** an unreadable or invalid `usage.json` is treated as empty, without a line in the log, and the next report overwrites it. The settings file in the same situation is kept, and the user gets a warning (`settings.rs:50-64`). The usage windows are not precious, but a file that fails to load every start (a mode or ownership problem) cannot be diagnosed from the log.
- **Proposed change:** log one warning when the file exists but cannot be read or parsed (a missing file stays silent).
- **Risk:** none. **Effort:** S. **Behaviour:** same (one log line).

### R32.1.13 Test-only code built into the product (P3)

- **Where:** `crates/hive/src/states.rs:844` (`Agent::background_count`, "for other modules' tests"), with no `#[cfg(test)]`.
- **What:** only tests call it, but it is compiled into every build. `daemon/session.rs:636` (`sent_worktree`) shows the repository's own convention, `#[cfg(all(test, unix))]`.
- **Proposed change:** mark it `#[cfg(test)]`.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

## 5. For other areas

Observed while auditing the core. These are not findings of this report; they are for the area named.

- **32.2 (git, files):** `anchor.rs:117` (`old_len`) is called only by tests and is not `#[cfg(test)]`. `projects::holder` lives in `projects.rs`, but its cost is felt in the sessions list and the hook path, so it is reported here as R32.1.2; 32.2 should not report it twice. clippy's `significant_drop_in_scrutinee` points at `actions.rs:102` and `pulls.rs:163`, where a std guard in a `match` scrutinee lives to the end of the match: check that nothing slow runs inside. `wrapper::write_atomic` (`wrapper.rs:307`) uses a fixed `<name>.tmp` sibling, so two writers of one file rely on the callers' locks. The refresh's per-worktree git runs are 28.5's hot spot 1.
- **32.4 / themes:** `contrast.rs:81` (`passes_aa`) is called only by tests and is not `#[cfg(test)]`.
- **32.5 (security):** R32.1.3's Collaborator angle (input up to 16 MiB/s into a queue with no bound). The socket is bound and then `chmod`ed `0600` (`daemon/claim.rs:100-105`). The runtime folder is `0700` and checked to be ours, so the window looks closed, but confirm it.
- **Not owned by any audit (32.7 to assign):** the plugin code (`crates/hive/src/plugins/`, `crates/hive-plugins`) has futures of 16–35 KB (`plugins/calls.rs:209,414,449,457`, `plugins/host.rs:1013`, clippy `large_futures`), and R32.1.9's `fn lock` copies.
- **Already measured by 28.5, not repeated:** every `ack` is a JSON control frame (110 ns to decode and parse here, §2). It is small at today's rates.

## 6. Checked, with no finding

- **Panics:** no `unwrap`, `expect`, `panic!`, `todo!` or `unimplemented!` outside tests in `hive` or `hive-protocol` (§2). `Frame::control`'s `unwrap_or_default` (`hive-protocol/src/lib.rs:60`) cannot fail on today's types (strings, numbers, JSON values, string-keyed maps).
- **Bounds on input:** hook payloads (`MAX_INPUT` 512 KiB, `MAX_TOOL_INPUT` 32 MiB slimmed before sending, a marker past either), frames (`MAX_PAYLOAD` 4 MiB both ways, checked before any allocation), session logs and transcripts (`take` + `READ_LIMIT`), statusline input, `usage.json` (`FILE_LIMIT`), badges (clipped to 40). Every agent list is bounded: `MAX_SUBAGENTS`, `MAX_LAUNCHED`, `MAX_ID`, `MAX_PATH`.
- **Output flow control:** each terminal's queued output is bounded by `HIGH_WATER`, and watchers by their own window (`Fanout`). The per-session channels are unbounded on purpose, with that bound per terminal, and teammates' queues are capped (`QUEUE_FRAMES`, `QUEUE_BYTES`).
- **Files written:** settings, usage and open sessions all go through `write_atomic` (`0600`, temp file then rename). The socket and the lockfile are `0600`, in a `0700` runtime folder that `Claim` puts back if it is removed.
- **Locks:** std guards are dropped before awaits (the spawned tasks need `Send`, which a held `MutexGuard` would break at compile time). The tokio locks held across slow work (`agents` while git places an agent, `themes`, `plugins`) are named in `State`'s doc, and terminal input and output never take them (9.13).
- **Hook path order:** `sent_ns` is clamped (`present`, `app.rs:233-239`), stale events keep only what does not depend on order, and a hook connection carries exactly one message.
- **Ring buffer:** offsets are counted from the terminal's first byte, so `since`/`read` cannot return bytes that were dropped, and a write larger than the ring keeps its own last bytes. Its tests cover each edge.
- **Protocol messages:** each of the 265 `Control` variants is used. `AgentListed`/`AgentsListed` are the CLI's (`hive agents`), and `Hello`/`Bye`/`Ack`/`Resync` the Tauri side's. No pair of messages was found that one could replace without changing what the app shows. The `ack` cost is 28.5's.
- **Dependencies:** `cargo machete` found none unused.

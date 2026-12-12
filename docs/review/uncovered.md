# Review 32.20: plugins, code intelligence and the multiplayer daemon

Task 32.20 (`TODO.md`, Q38). The audit of the areas no Stage 32 audit covered (`docs/review/README.md` §7): 32.1 and 32.2 split the service between them, and these parts fell outside both; 32.5 read them for trust boundaries only. An audit (D31.1): nothing here changed product code, a test, a script or a workflow. Each finding is for the human to accept or refuse at this task's checkpoint (§11). Every proposed change keeps today's behaviour and tests (D31.2), unless its "Behaviour" line says otherwise.

- **Commit audited:** `a71d1d52` (`main`, 2026-12-12).
- **Machine:** Apple M5 (10 cores), 24 GB, macOS 27.2.1. rustc/cargo 1.99.1, clippy 0.1.99, the `wasm32-wasip2` target (already installed).
- **Scope:** (1) plugins: `crates/hive/src/plugins.rs`, `plugins/`, `daemon/plugins.rs`, `daemon/plugins/`, `crates/hive-plugins`, `crates/hive-plugin`; code intelligence: `crates/hive/src/code.rs`, `code/`, `daemon/code.rs`. (2) The multiplayer daemon, for structure and cost: `daemon/share*`, `daemon/presence*`, `daemon/roles*`, `sharing.rs`, `shared.rs`, `mentions.rs`, `presence.rs`. (3) A read-through of about an hour: `theme*`, `contrast.rs`, `provenance*`, `anchor.rs`, `alerts.rs`, `daemon/alerting*`, `uninstall.rs`, `legacy.rs`, `power.rs`, `background.rs`, `cli.rs`, `query.rs`, `locale.rs`, `mode.rs`. Trust verdicts stay 32.5's (`docs/review/security.md`): two findings here ask for one (R32.20.5, R32.20.9). Findings already in `docs/review/*.md` are cited, not repeated.
- **How:** the plugins were read by me; code intelligence, the multiplayer daemon and the small modules each by a reader agent with this report's questions, and every finding they returned was checked against the code before it went in (each `file:line` below was read at this commit).
- **Environment:** every measurement ran in throwaway folders under `/var/tmp/hive-32.20*` (their own `HOME`, `TMPDIR`, `XDG_*`, `HIVE_HOME`, `GIT_CONFIG_NOSYSTEM`), with their own target folder. Nothing read or wrote the real `HOME`, `~/.claude` or Hive's folders, no `claude` ran, no window opened, and no real language server ran (the fake one of `crates/hive/tests/fixtures/fake_lsp.c`). The probes and scripts stayed there; none is in the repository.

## 1. Summary

| Id | Finding | Priority | Effort |
|---|---|---|---|
| R32.20.1 | Past 100 host calls a second a plugin is ended as a crash: Hive's own example (TODOs) crashes on a save in a worktree with 50 root files, on one render with 100 (**run**) | P2 | S–M |
| R32.20.2 | Plugin switches, grants, installs and removals run in the owner app's frame loop and wait for `plugins_reload`, which a read stuck on a dead mount holds for good: that app's typing and acks wait too | P2 | S |
| R32.20.5 | A project's trust is not checked again after the (unlocked) server lookup: a server can start for a project the user just refused (32.5 to judge) | P2 | S |
| R32.20.6 | A `rust-analyzer` whose `--version` fails (rustup without the component) is reported as "not found on PATH" | P2 | S |
| R32.20.17 | Every teammate frame `realpath`s every followed worktree, even an `ack` that names no place (~244 µs at 60 worktrees, ~560 acks/s per watcher of a flood) | P2 | S |
| R32.20.27 | A full uninstall leaves `provenance/`, `snapshots/` (up to 1 GiB per repository of the user's files), `sharing.json` and `plugins-data/`, then `~/.hive`, and says "Hive is uninstalled." | P2 | S |
| R32.20.3 | Every plugin process's epoch ticker wakes 100 times a second for its whole life, idle or held | P3 | S |
| R32.20.4 | `run`: 16 KiB zeroed per read inside 16–35 KB futures, and each answer of up to 4 MiB serialized twice (3.6 ms each for 3 MiB) | P3 | S |
| R32.20.7 | Every code edit and query counts the whole file's lines again: a hover 0.38–0.50 ms on a 1 MiB file against 0.03 ms on 4 KiB, a keystroke 0.74–0.80 ms | P3 | M |
| R32.20.8 | A refused `code_edit` (a paste past 1 MiB) turns code intelligence off for the file silently, the status still "Ready" | P3 | S |
| R32.20.9 | A `--version` check's output is read with no time limit (R32.5.24's class) | P3 | S |
| R32.20.10 | The query plumbing written once per kind: five preambles, two LSP position readers, two decoders, ten reply spawns | P3 | M |
| R32.20.11 | References' `git grep` is a second runner and parser beside `search.rs` | P3 | M |
| R32.20.12 | `code.rs` does four jobs; references and definitions are built in the daemon | P3 | M |
| R32.20.13 | Diagnostics pulls in flight are never cancelled when typing supersedes them | P3 | S |
| R32.20.14 | A server that asks for no change sync (`TextDocumentSyncKind.None`) gets the whole text on every edit | P3 | S |
| R32.20.15 | Lowering `code.max_servers` stops nothing until another server starts | P3 | S |
| R32.20.16 | Settings' server list runs every `--version` in series (up to 5 s each) | P3 | S |
| R32.20.18 | A teammate's request is decoded twice and encoded once in between; a refusal becomes a JSON tree to read its name | P3 | S |
| R32.20.19 | A broadcast is cloned twice and serialized once per teammate; every reply to a teammate rebuilds its scope | P3 | S–M |
| R32.20.20 | Presence is worked out twice per change, each time O(N²) list clones | P3 | S |
| R32.20.21 | `daemon/share.rs` does seven jobs; mentions are split between it and `daemon/mod.rs` | P3 | M |
| R32.20.22 | GitHub answers are kept (up to 16 MiB) for teammates on the Mac, which can never be shared, and cloned twice when served | P3 | S |
| R32.20.23 | The teammates' health cache has no single flight: a reconnect wave runs git once per teammate | P3 | S |
| R32.20.24 | The shared socket's accept loop drops every error and retries every 100 ms without a log line | P3 | S |
| R32.20.25 | `apply_sharing` holds `share.applied` through a file write and two presence passes | P3 | S |
| R32.20.26 | `GetSharing`/`SetSharing` (user and group lookups, up to ~33) run in the owner app's frame loop | P3 | S |
| R32.20.28 | Provenance's one std mutex is held across file reads, whole-store writes and full scans, on the hook path | P3 | S–M |
| R32.20.29 | `agent_out` works out the held terminals twice and every session's alerts for one | P3 | S |
| R32.20.30 | The same small helpers again in each area: executable/`PATH` lookups (4), clip-and-clean text (2 identical `clip`s, 9 inline maps), rate windows (6) | P3 | M |
| R32.20.31 | Test-only and misplaced items, for 32.8ad (`Grace::reconnecting`, `theme::Catalog::read`, `LineMap::new_len`, `Doc::offset`, two doc comments on the wrong function, …) | P3 | S |

**In short.** 31 findings: no P1, 6 P2, 25 P3. These areas are in the same shape the earlier audits found the rest in: no `unwrap`/`expect`/`panic!` outside tests (§2), every untrusted input bounded (the server's messages, a plugin's frames, renders and host calls, a teammate's frames and queues), no unbounded buffer that grows with what a guest, a server or a plugin sends. The six P2s:
- two that change what the user sees: a well-behaved plugin killed by its call budget (R32.20.1, measured with Hive's own example), and an uninstall that leaves gigabytes behind while saying it is done (R32.20.27);
- two places where a slow or stuck operation freezes the owner app's input (R32.20.2, and R32.20.26 at P3), the class of R32.1.1;
- a trust-gate race (R32.20.5) and a misleading message on the commonest Rust setup (R32.20.6);
- a per-frame cost for every teammate that grows with the followed worktrees (R32.20.17).

The measured round trips are good: a plugin call costs 115–220 µs through its process (0.3 µs in-process), a host call 180–400 µs, a language server's hover 24–31 µs through the service (the fake server alone 15 µs), and a plugin compiles in 51–96 ms. The P3s are file-size-linear work (R32.20.7), copies, duplicated helpers and three files that do too much.

## 2. How the code was audited

| What | How | Result |
|---|---|---|
| `unwrap`/`expect`/`panic!`/`todo!` outside tests | `cargo clippy -p hive -p hive-plugins -p hive-plugin --lib --bins -- -W clippy::pedantic -W clippy::nursery -W clippy::unwrap_used -W clippy::expect_used -W clippy::panic -W clippy::todo -W clippy::unimplemented` (throwaway run, its own target folder) | **0** in these areas |
| Lints that matter here | the same run: `large_futures` (5, all plugins: R32.20.4), `significant_drop_tightening` (in `daemon/plugins*`, `plugins/host.rs`, `daemon/share.rs`, `provenance.rs`, `code/*`: read one by one; R32.20.25 and R32.20.28 are the two that hold a lock across slow work; the rest are short sync bodies), `too_many_lines` (none in code intelligence or multiplayer but `roles::rule`, a table on purpose per 32.1; `plugins/manifest.rs:216`, 114 lines) | the rest of the 1 695 warnings are style, left out |
| Unused items | scripts listing every `pub`/`pub(crate)`/`pub(super)` item of the areas and their uses in non-test code of `crates/` and `src-tauri/` | R32.20.31 |
| Locks, awaits, blocking calls | read: every `lock`, `.await`, `block_in_place`, `spawn_blocking` and `std::fs`/`std::process` call of the areas | R32.20.2, R32.20.9, R32.20.25, R32.20.26, R32.20.28; no std guard held across an await |
| Buffers and maps per guest, server, plugin | read: every `HashMap`, `Vec`, `VecDeque` and channel that grows with input, and where its entries go | all bounded and removed (§10) but `Share::logged` (bounded, never pruned, R32.20.30) |
| Round trips | throwaway probes (below), driving the release `hive` and `hive-plugins` of this commit the way the service and the app do | §2 measurements |

**Measurements.** Release builds of this commit (`lto` off and 16 codegen units, to build faster; the code is the same) in `/var/tmp/hive-32.20/target`, the example plugins built for `wasm32-wasip2` (`cargo build -p todos -p docker --target wasm32-wasip2 --release`). The probe for the service's side of the language servers is a copy of `crates/hive/benches/service_perf.rs`'s `Env`/`Service` with a code scenario added (the harness itself has none: adding one is for a later task, not this read-only one). Other agents loaded the machine: the 1-minute load average is shown with each figure, and each was run twice, the second time at a lower load.

| Probe | Result | Load (1 min) |
|---|---|---|
| `hive_plugins::runtime::Runtime::new` (compile and check): the committed fixture (5 KB) / TODOs (89 KB) / Docker (185 KB) | 4.8 / 51 / 96 ms (p50 of 5) | 14.9 |
| A plugin process's first call (spawn, compile, render), through `hive::plugins::host::Hosts` | 61–340 ms (the higher one cold, the first run) | 3–15 |
| `run-command` answered with an error, no host call (the round trip through the process) | p50 115–217 µs, p99 0.27–0.75 ms | 3.2–9.5 |
| The same in-process (`Instance::call`, no process) | p50 0.3 µs | 14.9 |
| TODOs' `render-status`, 0 / 5 files at the root (1 / 6 host calls), one render every 100 ms | p50 0.30–0.69 ms / 1.7–2.3 ms: 180–400 µs per host call | 3.1–9.5 |
| The same in-process, 20 files (21 host calls) | p50 81 µs: ~4 µs per host call | 14.9 |
| Two TODOs renders back to back, 49 / 50 root files; one render, 100 files | answered / crashed / crashed (R32.20.1) | 6–8 |
| `hive-plugins host` idle for 20 s after its start | 0.02 s of CPU (0.1%), `top`: 9–10 idle wakeups a second, 3 threads (R32.20.3) | 8–11 |
| `frame()` of a `run` answer with 3 MiB of output | 3.6 ms (p50 of 20) | 7.1 |
| `storage-get`'s parse of a full 1 MiB store | 0.19 ms | 7.1 |
| `Catalog::read`: 1 plugin / 64 copies of the example theme-and-grammar plugin | 0.44 ms / 22.4 ms (p50 of 10); cloning the 64-plugin catalog 0.15 ms | 6.6 |
| `Agent::listed` + the state's JSON (built for plugins on each hook event) | 41 ns | 7 |
| Through the service: `code_open` until `Ready` (fake server: start and `initialize`) | 34–73 ms | 2.7–3.5 |
| Through the service: hover / completion / keystroke until its diagnostics, 4 KiB file | p50 24–31 / 44–46 / 42–44 µs | 2.7–3.5 |
| The same, 1 MiB file (`CODE_TEXT_LIMIT`) | p50 375–501 / 730–778 / 740–805 µs (R32.20.7) | 2.7–3.5 |
| The fake server alone, driven directly (2 000 hovers) | 15 µs per round trip | 3–16 |
| A copy of `code/text.rs`' line counting (`-O`), 1 MiB | `starts` 0.79–0.80 ms; `apply_all` of one character 0.82–0.86 ms, 0.035–0.054 ms with the line starts kept | 15.6–17.7 |

## 3. Module sizes

Lines of code before each file's test module (with its tests in brackets where they are large).

| Area | File | Code | Notes |
|---|---|---|---|
| Plugins | `plugins.rs` | 1 207 | the catalog, checks, the install dialog's words, `hive plugin check` |
| | `plugins/manifest.rs` | 1 179 (+1 194) | |
| | `plugins/host.rs` | 1 030 (+1 190) | the processes (R32.20.1, R32.20.4) |
| | `plugins/install.rs` | 912 (+1 722) | |
| | `plugins/calls.rs` | 670 (+1 080) | the host calls |
| | `plugins/grammar.rs` (+ `grammar/ambiguity.rs`) | 642 (+173) | |
| | `daemon/plugins.rs` (+ `daemon/plugins/views.rs`) | 658 (+269) | |
| | `plugins/view.rs`, `layout.rs`, `shown.rs`, `store.rs`, `secrets.rs` | 518, 354, 196, 183, 142 | |
| | `hive-plugins`: `runtime.rs`, `net.rs`, `calls.rs`, `serve.rs`, `cli.rs` | 459, 452, 257, 152, 78 | |
| | `hive-plugin`: `testing.rs`, `view.rs`, `lib.rs`, `host.rs` | 314, 304, 234, 90 | the guest's side, for authors |
| | **Plugins in all** | **~10 500** | ~24 800 with tests |
| Code intelligence | `code.rs` | 1 391 (+2 716) | four jobs (R32.20.12); no function over 100 lines (`Manager::handle` 88) |
| | `code/server.rs`, `completion.rs`, `references.rs`, `discover.rs` | 590, 500, 493, 412 | |
| | `daemon/code.rs` | 414 | |
| | `code/diagnostics.rs`, `snippet.rs`, `outline.rs`, `text.rs`, `hover.rs`, `lsp.rs`, `queries.rs`, `occurrences.rs` | 287, 233, 213, 164, 139, 128, 91, 90 | |
| | **Code intelligence in all** | **5 145** | 10 681 with tests |
| Multiplayer | `daemon/share.rs` | 1 352 (+5 208 tests, 459 `testing.rs`, 693 `hostile.rs`) | seven jobs (R32.20.21) |
| | `daemon/roles.rs` | 562 (+1 164) | `roles::rule` 318 lines, a table |
| | `presence.rs`, `sharing.rs`, `mentions.rs`, `daemon/presence.rs`, `shared.rs` | 485, 438, 421, 289, 141 | `shared.rs` is the shared Claude plugin folder (21.9), not multiplayer |
| | **Multiplayer in all** | **3 688** | 13 762 with tests |
| Small modules | `provenance.rs`, `theme.rs` (+ `keys.rs`, `folder.rs`) | 1 344, 876 (+408, 253) | |
| | `cli.rs`, `uninstall.rs`, `anchor.rs`, `background.rs`, `query.rs`, `daemon/alerting.rs`, `legacy.rs`, `alerts.rs`, `contrast.rs`, `locale.rs`, `power.rs`, `mode.rs` | 392, 389, 348, 283, 249, 238, 172, 99, 87, 69, 55, 49 | |

## 4. Plugins

### R32.20.1 The host-call rate ends a plugin as a crash: Hive's own example plugin is turned off in an ordinary repository (P2)

- **Where:** `crates/hive/src/plugins/host.rs:54` (`CALL_RATE` 100), `:314-340` (`Rate::add`), `:992-996` (past the rate, `process.end(Some(why))`: a crash). Documented at `docs/plugins.md:268` ("Host calls: 100 a second; the process is ended: a crash") and `docs/architecture.md` "Plugins' code" item 4. The example: `plugins/example-todos/src/lib.rs:13-27` (`todos`: one `list-dir`, then one `read-file` per root file), `:43-67` (both `render_view` and `render_status` call it), `:76-82` (`on_event` on `file-saved` asks for both renders again).
- **What:** the cap counts every host call a process makes in a one-second window, and the first call past 100 kills the process as a crash. Three crashes in 10 minutes turn the plugin off. Nothing slows a plugin down before that: the plugin cannot know it is close.
  - Hive itself asks for the renders. After a save, the TODOs example (the worked example of `docs/plugins.md`) gets `render-view` and `render-status`, one after the other, each making `1 + N` host calls for `N` files at the worktree's root.
  - So with 50 root files a save makes 102 host calls within a second, and the process is ended. With 100 root files a single render does it.
- **Evidence (run):** a throwaway probe drove `hive::plugins::host::Hosts` with the release `hive-plugins` and the example built for `wasm32-wasip2` (`cargo build -p todos --target wasm32-wasip2 --release`), in a temporary worktree of `N` files (§2):
  - 49 files, two renders back to back: both answered.
  - 50 files, two renders back to back: the second is `Crashed("TODOs crashed: it made more than 100 host calls in a second")`.
  - 100 files, one render: the same crash.
  - Each host call costs the plugin 180–400 µs end to end (§2), so 100 of them take 20–40 ms: the cap is reached by a plugin doing ordinary work quickly, not by a flood.
- **Why it matters:** the per-second budget is there to stop a hostile plugin (31.2m). It also kills well-behaved plugins that read a folder file by file, which is the shape the API offers (there is no batch read). The plugin author's only defence is to count calls themselves. Users see a plugin crash, then turn off, after a few saves.
- **Proposed change** (the human decides, see Behaviour):
  - (a) Past the rate, slow the plugin down instead of ending it: the service answers the next host call only when the window has room (the guest is blocked in its host call anyway, and its call's deadline still bounds the whole call). Keep "the process is ended" for the byte rate and for a much higher call count (for example 10× the rate), where only a flood gets.
  - (b) At least, fix the example to read at most a bounded number of files (and say why in `docs/plugins.md`), and document in the limits table that renders Hive asks for count against the plugin's budget.
- **Risk:** low for (b). For (a), medium: a hostile plugin then holds its process longer, within its call deadline (30 s for a command, 2 s for a render); 32.5 should agree. **Effort:** S (b), M (a). **Behaviour:** (a) changes `docs/plugins.md:268` and architecture's "Plugins' code" item 4 (decided in 31.2f/31.2m); (b) changes only the example.

### R32.20.2 Plugin changes run in the owner app's frame loop, behind the lock a stuck plugin read holds (P2)

- **Where:** `crates/hive/src/daemon/app.rs:759-780` (`PluginConfirm`, `PluginCancel`, `PluginRemove`, `PluginEnable`, `PluginGrant`: `state.plugin_change(session, …).await`, inline); `daemon/plugins.rs:112-166` (`plugin_change` → `plugin_changed` → `reload_plugins().await`), `:220-233` (`plugin_removed`: `remove_dir_all` and one `security` process per secret key, `forget_secrets` `:246-263`, in `block_in_place`); `daemon/mod.rs:1328-1338` (`reload_plugins`: `plugins_reload.lock().await`, then `Catalog::read` in `spawn_blocking`, awaited under it); the frame loop, `app.rs:438-448`.
- **What:** these five requests are handled in the owner app's frame loop, one frame after another, "so changes are made in the order asked" (`daemon/plugins.rs:109-111`). Each one that succeeds ends by reading every plugin again, and waits for `plugins_reload` first.
  - `plugins_reload` is held across a whole catalog read. The design expects that read to hang: "a dev plugin's folder on a mount that no longer answers never keeps it from serving or ending" (`docs/architecture.md` Settings item 8; `daemon/mod.rs:364-365`). The background reload loop (`mod.rs:366-375`) holds the lock while it hangs.
  - Then a switch flipped in Settings → Plugins waits for that lock in the frame loop: the owner app's typing, `ack`s (so every terminal's output stops after 512 KiB), `resize` and `view` wait with it, with no end.
  - `plugin_turned_off` (`daemon/plugins.rs:643-656`) already guards the same wait with `PLUGINS_WAIT`; these five do not.
- **Evidence:**
  - Traced, not reproduced: a mount that stops answering could not be made without root.
  - The common case, measured (§2): `Catalog::read` takes 0.44 ms (p50) for one plugin and 22.4 ms for 64 copies of the example theme-and-grammar plugin. That is how long every switch holds that app's input today, plus the Keychain processes of a removal (one `security delete-generic-password` per secret key).
- **Proposed change:** keep the change itself in order (the `plugins.json` write under `plugin_changes` is quick), and run the reload (and a removal's Keychain deletions) through the session's `work.spawn`, as `plugin_fetch` already does (`daemon/plugins.rs:83-89`). The reloads stay ordered among themselves by `plugins_reload`, and the last one reads the file after the last change, so the result is the same. Or add these arms to R32.1.1's list (32.8n).
- **Risk:** low: every app gets `plugins` when the reload is done, whichever task runs it, and the app waits for `plugins`/`plugin_failed` by type. **Effort:** S. **Behaviour:** same.

### R32.20.3 Every plugin process wakes 100 times a second while idle (P3)

- **Where:** `crates/hive-plugins/src/runtime.rs:247-257` (`tick`: a thread that increments the engine's epoch and sleeps `TICK`, 10 ms, for as long as the engine lives), started in `Runtime::new` (`:288`); `crates/hive/src/plugins/host.rs:47` (`IDLE` 5 min) and `:745-757` (`hold`: a plugin with a view or status item in sight is never stopped).
- **What:** the epoch only matters while a guest runs (it is how a call's deadline interrupts the guest). The ticker runs from the plugin's first call to the end of its process. A plugin with a panel view or status item shown is held for as long as it is shown, and the example `docker` plugin's 30 s timer keeps its process alive for good, so these processes tick 100 times a second for hours. At most 8 plugin processes run, so up to 800 timer wakeups a second.
- **Evidence (measured):** `hive-plugins host todos todos.wasm` started and left idle (its input held open, no call): 0.02 s of CPU in 20 s (0.1%), and `top` counted 9–10 idle wakeups a second on a loaded machine (load 8–11), with 3 threads. The 100 sleeps a second are in the code (`TICK`). The CPU is small; the cost is energy (wakeups keep a core out of its deepest idle state, which `scripts/energy.sh` and macOS's Energy Impact count).
- **Proposed change:** tick only while a call runs: `serve` (`hive-plugins/src/serve.rs:118-128`) sets a flag (or unparks the ticker) before `Instance::call` and clears it after; the ticker parks while the flag is clear. The deadline check is by the clock already (`runtime.rs:301-310`), so a late first tick never stretches a call.
- **Risk:** low: the existing deadline tests (`a_guest_asleep_in_wasi_is_stopped_at_its_deadline`, the hostile suite) cover it. **Effort:** S. **Behaviour:** same.

### R32.20.4 The `run` host call: 16 KiB zeroed per read, futures of 16–35 KB, and each answer serialized twice (P3)

- **Where:** `crates/hive/src/plugins/calls.rs:427-447` (`ran`: `let (mut one, mut two) = ([0; 8192], [0; 8192])` inside the loop, held across the `select!`'s await); the futures clippy's `large_futures` flags, which come from those buffers: `calls.rs:209` (34 152 B), `:414` (33 856 B), `:449` (16 520 B), `:457` (33 168 B) and `plugins/host.rs:1013` (34 656 B, `calls::answer` awaited inline in the process's reader task); `host.rs:916-926` (`fitted`: `frame(&message)` only to measure it, then `write`, `:906-907`, serializes it again); `host.rs:390-396` (`call_at` serializes each call to measure it, then `write` again).
- **What:**
  - Two 8 KiB arrays are zero-filled on every pass of the read loop (about 1 000 passes for 4 MiB of output) and live inside the future, so every plugin process's reader task carries a ~35 KB future whether or not the plugin ever runs a program.
  - A `run` answer of up to 4 MiB (`OUTPUT_LIMIT`) is serialized once by `fitted` to see if it fits a frame, then again by `write`. This is two more of R32.2.16's "serialize to measure" places.
- **Evidence (measured, §2):** `frame()` of a `run` answer holding 3 MiB of output with quotes and backslashes takes 3.6 ms (p50), so every such answer costs ~3.6 ms more than it needs to. The future sizes are clippy's (§2).
- **Proposed change:** read with `read_buf` straight into the two `Vec`s (capped by `OUTPUT_LIMIT`), so there is no fixed buffer in the future; `fitted` returns the `Frame` it built and the writer's channel carries frames, so nothing is serialized twice. `call_at`'s and `fitted`'s measurements can use R32.2.16's `json_len` (32.8r).
- **Risk:** none. **Effort:** S. **Behaviour:** same.

## 5. Code intelligence

### R32.20.5 A project's trust is not checked again after the server is looked for: a server can start for a project just refused (P2)

- **Where:** `crates/hive/src/code.rs:522-559` (`ensure`: after `discover::find`, outside the lock, it re-checks only that the server's settings entry is the same, `discover::own`, and that no server was started meanwhile; never `gate()`); the gate is checked before, in `wanted` (`code.rs:505-507`), and then `code_open` waits for the login `PATH` (`daemon/code.rs:93-95`, `users_path().await`, up to `SHELL_TIMEOUT` 5 s the first time) and `discover::find` (a `--version` of up to 5 s, `discover.rs:117`); `settings_changed` (`code.rs:887-931`) stops only servers already in the map (`:902-908`).
- **What:** if the user refuses the project's trust (or turns the language off in `code.off`) while a file's server is being looked for, `settings_changed` finds nothing to stop, and `ensure` then starts the server anyway. Nothing stops it later: `tick` and `take` never look at the gate, so it runs, its status "starting…" then "ready", while Settings says the project is not trusted, until the next settings change.
  - A second, less certain variant: two `code_settings` tasks (`daemon/code.rs:144-151`, spawned by `SetSettings`, `trust_project` and every plugin reload, `daemon/mod.rs:1374`) each read `code_view()` and apply it, unordered, so an older view can be applied last.
- **Evidence:** traced (the lines above), not run. The window is the first `PATH` lookup plus a version check: seconds, on a service's first file.
- **Proposed change:** in `ensure`, once the lock is taken again, `if gate(&state.settings, project, &key.1).is_some() { self.publish(&mut state, key, project); return; }`. Optionally, apply `code_settings` in order (one task, or a generation number that drops a stale view).
- **Risk:** low. **Effort:** S. **Behaviour:** same, but the race now ends with no server. The trust gate is the human's decision (30.2a, Q4): **32.5 should give its verdict** (`security.md` §7 says a server "starts only after the per-project trust answer").

### R32.20.6 A `rust-analyzer` whose `--version` fails is reported as "not found on PATH" (P2)

- **Where:** `crates/hive/src/code/discover.rs:236-243` (`candidate.check && version(&program).is_none()` → `None`: the reason is dropped); `code.rs:1294-1301` (no server entry → `"No {name} server: {program} not found on PATH"`); Settings' list says the right thing (`discover.rs:392`, "Its --version failed").
- **What:** rustup puts a `rust-analyzer` proxy on the `PATH` of every install; without the component (not in rustup's default profile) its `--version` fails. The file's status line then tells the user it is not on the `PATH`, which `which rust-analyzer` contradicts.
- **Proposed change:** `find` keeps why each candidate was refused (not found, `--version` failed, timed out); the status says "rust-analyzer on PATH failed its --version (is the rustup component installed?)".
- **Risk:** low. **Effort:** S. **Behaviour:** the message only.

### R32.20.7 Every edit and query counts the whole file's lines again, under the manager's one lock (P3)

- **Where:** `crates/hive/src/code/text.rs:39-41` (`position` → `starts`), `:61-62` (`offsets` → `starts`), `:101-102` (`apply_all` → `starts`), `:131-137` (`starts`: a scan of every unit and a new `Vec`); called per edit (`code.rs:785`), twice per completion (`completion.rs:368`, `:408`), twice per hover (`hover.rs:49`, `:66`), by occurrences (`occurrences.rs:63`, `:86`), references (`references.rs:123`) and each diagnostics push or pull (`diagnostics.rs:71`). Also: every answer and every pushed diagnostics message deep-cloned (`code/server.rs:367` `message.get("result").cloned()` on an owned `message`, `:350` `message["params"].clone()`), and the capabilities deep-cloned on every edit, sync and query (`code.rs:824`, `:702`, `:951-954`).
- **What:** `apply_all` already keeps the line starts up to date while it applies a batch (`moved`, `text.rs:142-154`), then throws them away; the next request counts them again from the first unit.
- **Evidence (measured, §2):** through the service with the fake server, a 1 MiB file against a 4 KiB one: a hover's round trip 375–501 µs against 24–31 µs, a completion's 730–778 µs against 44–46 µs, a keystroke until its diagnostics 740–805 µs against 42–44 µs. A copy of `text.rs`' counting (built `-O`): `starts` 0.79–0.80 ms for 1 MiB, `apply_all` of one character 0.82–0.86 ms, and 0.035–0.054 ms with the line starts kept. The edit runs in the owner app's frame loop (`app.rs:1290-1297`, `block_in_place`) and takes `Inner.state`, so a query on a large file delays another file's edit by about a millisecond.
- **Proposed change:** keep the line starts in `text::Doc` (`Vec<u32>`, updated by `moved`); take `result`/`params` out of the owned message (`Value::take`); keep the capabilities as `Arc<Value>` (set once, `server.rs:499`).
- **Risk:** low: a new invariant, covered by the existing `apply_all`/`offsets` property tests. Memory: 4 bytes a line (up to 4 MiB for a 1 MiB file of empty lines). **Effort:** M. **Behaviour:** same.

### R32.20.8 A refused `code_edit` turns code intelligence off for the file without a word (P3)

- **Where:** `daemon/app.rs:1290-1297` (`let _ = block_in_place(edit)`, "one that does not fit is the editor's bug"), `code.rs:794-805` (on an error: `doc.text = None`, `didClose`, `Err`; no status, no log), `code/text.rs:113-114` ("the text grew past 1 MiB").
- **What:** pasting into a file near 1 MiB is enough; it is not only the editor's bug. Afterwards the status line still says Ready, hover, completion and occurrences answer nothing, the diagnostics go away, for every session that has the file open, and the server's `idle_since` is not set, so it stays up.
- **Proposed change:** publish a status for the file ("too large for code intelligence"), log one line, and set `idle_since` as `forget_doc` does.
- **Risk:** low. **Effort:** S. **Behaviour:** the user sees why; otherwise the same.

### R32.20.9 A `--version` check's output is read with no time limit (P3)

- **Where:** `crates/hive/src/code/discover.rs:321-337` (the poll bounds the process's exit, then `read_limited(stdout)` reads to its end; on a timeout `child.kill()` kills only the child, not its group).
- **What:** a `--version` that exits but leaves a child holding its output blocks the read for good, inside `ensure` (`block_in_place`): the `code_open` answer, a restart or a settings change never returns, and a runtime worker stays taken. The class of R32.5.24 (a deadline that a child holding the pipes defeats).
- **Proposed change:** read on a thread joined within the time left, or poll a non-blocking pipe; start the check in its own process group and kill the group, as `server.rs:153` does for servers.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.20.10 The query plumbing is written once per query kind (P3)

- **Where:**
  - The preamble (`cancelled_early` → `with_text(position, language)` → capabilities + `provides` → `request(.., Some(id))` → `with_text(offsets)`), five times: `hover.rs:24-54`, `occurrences.rs:55-87`, `references.rs:117-153`, `completion.rs:355-411`, `outline.rs:146-181`; each takes the state lock four times and clones the capabilities once.
  - LSP `{line, character}` read: `hover.rs:76-82` = `occurrences.rs:14-20`, a lenient variant at `diagnostics.rs:29-35` (deliberate) and an inline one at `outline.rs:121-125`.
  - A byte clip on a character boundary: `hover.rs:135-138` = `completion.rs:322-326` but for the constant.
  - Two percent-decoders of different strictness: `lsp.rs:106-127` (`path`) and `diagnostics.rs:128-151` (`decoded`).
  - The document URI `lsp::uri(&PathBuf::from(w).join(p).to_string_lossy())` inline five times (`code.rs:694-696`, `:718`, `:735`, `:787`, `:1041`), with a helper already at `diagnostics.rs:122-124`.
  - The `work.spawn` reply pattern, ten times in `daemon/code.rs` (`:107`, `:161`, `:180`, `:200`, `:278`, `:321`, `:337`, `:358`, `:379`, `:401`).
- **Proposed change:** `Manager::prepare(id, place, at, provider)` under one lock; `Position::from_lsp(&Value)` in `text.rs`; one `clip_bytes`; one decoder; `fn doc_uri`; a `State::answer_off_loop(session, f)`.
- **Risk:** low (each kind is driven by the tests). **Effort:** M. **Behaviour:** same.

### R32.20.11 The references' text search is a second `git grep` runner beside `search.rs` (P3)

- **Where:** `code/references.rs:432-435` (`split_once`) = `search.rs:99`; `references.rs:337-346` (`check_symbol`) has `search.rs:32-35`'s limit and message; `references.rs:440-492` (`parse`) follows `search.rs:67-97`; `OUTPUT_LIMIT` 16 MiB in both (`references.rs:33`, `search.rs:22`), the line limit 300 in both (`references.rs:28`, `search.rs:20`).
- **What:** two runners and parsers of `git grep -z`. The references' one is the better one (async, `kill_on_drop`, cancellable, cut rather than failed past 16 MiB), which is what R32.2.7 asks of `search.rs`.
- **Proposed change:** one `search::grep(dir, plain, query, flags, limit)` for both, with R32.2.7's streaming and cancelling.
- **Risk:** low. **Effort:** M. **Behaviour:** same. With R32.2.7 (32.2's area).

### R32.20.12 `code.rs` does four jobs, and references and definitions are built in the daemon (P3)

- **Where:** `code.rs` (1 391 lines of code): the servers' lifecycle (`503-676`, `1119-1276`), the documents (`423-481`, `678-861`), the query plumbing (`987-1117`), statuses and gates (`283-304`, `1288-1347`). `daemon/code.rs:211-310` builds `References` and `Definition` itself (the server-else-`git grep` fallback, `within_budget`, `reference_files`, `definitions`), while hover, occurrences, completion and outline build their `Control` in `code/`; `daemon/code.rs:49-53` (`seen`, which texts are taken) belongs in `Manager::open`; `outline::ask` (`outline.rs:139`) is a free function taking `&Manager` where the other kinds are methods.
- **Proposed change:** `code/docs.rs` and `code/lifecycle.rs` as `impl Manager` blocks (as `diagnostics.rs` already is); references and definitions into `code/references.rs`, returning `Control`; `seen` into `open`; `outline::ask` a method.
- **Risk:** low (moves). **Effort:** M. **Behaviour:** same.

### R32.20.13 Requests nobody waits for any more keep the server busy (P3)

- **Where:** `code/diagnostics.rs:257-271` (a pull is sent with `id: None`, so it cannot be cancelled; a newer edit only skips pulls not yet sent, `pull_later`; a stale answer is dropped at `:279` after up to `query_time`, 30 s, `code.rs:106`); `code/server.rs:88` (`pending`) and `code.rs:1052-1063` (only the cancel and timeout paths call `running.cancel`).
- **What:** with a server that serves diagnostics pulls (TypeScript 7), each pause in typing past 300 ms starts a pull, and the pulls still running when typing resumes are computed for nothing. A query whose task is dropped sends no `$/cancelRequest` and leaves its `pending` entry until the server answers.
- **Proposed change:** keep each document's pull in flight (`Arc<Running>`, its LSP id) and cancel it when a newer change comes; optionally a drop guard in `ask` that cancels.
- **Risk:** low. **Effort:** S. **Behaviour:** same answers; the server does less.

### R32.20.14 A server that asks for no change sync gets the whole text on every edit (P3)

- **Where:** `crates/hive/src/code/server.rs:497-500` (`kind == Some(2)` is incremental; anything else, `0` (`None`) and an absent `textDocumentSync` included, is taken as whole-text sync), `code.rs:815-817`; `code.rs:788-793` builds the incremental ranges (`sent`) even when they are not used.
- **What:** LSP's `TextDocumentSyncKind.None` means "send no `didChange`". Hive sends the whole buffer on every 100 ms batch instead: for a 1 MiB file ~0.8 ms of `Doc::text`, 1–2 ms of escaping and 1–2 MiB through the pipe each time.
- **Proposed change:** keep the kind (0, 1, 2); send no `didChange` for 0; build `sent` only for 2.
- **Risk:** low. **Effort:** S. **Behaviour:** changes for such servers (a server that wrongly says 0 would go stale): the human decides.

### R32.20.15 Lowering `code.max_servers` stops nothing until another server starts (P3)

- **Where:** `code.rs:563-582` (the limit is applied only in `spawn`); `settings_changed` (`code.rs:887-931`) does not apply it, while `memory_mib` and `idle_minutes` apply at the next tick (`code.rs:1221`, `:1254`).
- **Proposed change:** `settings_changed` stops the least recently used servers past the new limit, with the same message.
- **Risk:** low. **Effort:** S. **Behaviour:** changes (it applies at once), within architecture's wording; the human decides.

### R32.20.16 Settings' list of servers runs every `--version` one after another (P3)

- **Where:** `code/discover.rs:348-381` → `info` → `version` (`:389`), up to `VERSION_TIME` (5 s) each.
- **What:** the user's servers, the plugins' and six of Hive's table run in turn, so Settings → Code waits for their sum (Node-based servers take 0.1–0.5 s each). Estimated from the code, not run: running the real servers would read the real `HOME`.
- **Proposed change:** run the checks in parallel (`std::thread::scope`, each its own process).
- **Risk:** low. **Effort:** S. **Behaviour:** same.

## 6. The multiplayer daemon

Read for structure and cost; trust is 32.5's (R32.5.3–R32.5.5, R32.5.9, R32.5.10), and the fixes 32.14 and 32.17 are in the commit audited. 32.19 and 32.8i change `daemon/share.rs` in parallel; the lines below are this commit's.

### R32.20.17 Every teammate frame resolves every followed worktree, even one that names no place (P2)

- **Where:** `crates/hive/src/daemon/share.rs:1048-1051` (`Rule::Serve(need, places) if may(role, need) && block_in_place(|| state.in_shared(&places))`, for every request a teammate may make); `share.rs:1266-1281` (`in_shared`); `share.rs:1211-1220` (`Resolved::new`: one `canonical` per worktree of every followed project, shared or not). The rules with no place: `daemon/roles.rs:94-108` (`ListProjects`, `View`, `Resync`, `ReadMention`, `AlertFor`, `Ack`, `UnwatchTerminal`, …).
- **What:** before looking at `places`, `in_shared` builds the shared scope (cloning every space and the `Sharing` settings), lists the projects and `realpath`s every worktree. With no place, `places.iter().all(…)` is `true` whatever that work found.
- **Evidence:** `Resolved::new` is the loop of `projects::holder`, which 32.1 measured at 243–244 µs per call with 60 worktrees (R32.1.2). A teammate watching a flooding terminal sends an `ack` every 64 KiB (`src/terminals.ts`, `ACK_BYTES`): at 28.5's 35 MiB/s that is ~560 acks a second, about 0.14 s of the owner's CPU per second per watcher (derived from the two measured figures), all in `block_in_place` on runtime workers. At D29.10's rate cap (1 000 frames a second) it is ~0.24 s per second per teammate.
- **Proposed change:** return `true` at once when `places` is empty, without `block_in_place`; build `Resolved` only when a `Folder`, `In` or `Token` place is there, and list the projects only for the places that need them. After 32.8o, `Resolved::new` can take the worktrees' canonical paths it caches (that last step needs 32.5's agreement: it is a teammate's confinement check).
- **Risk:** low for the early return. **Effort:** S. **Behaviour:** same.

### R32.20.18 A teammate's request is decoded twice and encoded once in between; a refusal is turned into a JSON tree to read its name (P3)

- **Where:** `daemon/share.rs:1045` (`frame.to_control()`), `:1172` (`Frame::control(channel, &unforced(request))`), then `daemon/app.rs:514` (decoded again in `app_frame`); `daemon/roles.rs:558-561` (`name`: `serde_json::to_value(message)` for `"type"`), called for every refusal (`share.rs:1062`) before `log_now` decides whether to log.
- **What:** an allowed `save_file` of 4 MiB is parsed twice and serialized once more on its way; a Viewer's refused `stage_files` with thousands of paths is copied into a `Value` tree only to read one string.
- **Proposed change:** split `app_frame` into decoding and an `app_request(state, session, channel, Control)` so `serve` passes the `Control` on (with 32.8aa, which splits `app_frame`); read a refusal's name from the payload with a borrowed `#[derive(Deserialize)] struct Tag<'a> { r#type: &'a str }`.
- **Risk:** low. **Effort:** S (inside 32.8aa). **Behaviour:** same. Bounded today by D29.10's 16 MiB a second per teammate: waste, not a hazard.

### R32.20.19 A broadcast is cloned twice and serialized once per teammate, and every reply to a teammate rebuilds its scope (P3)

- **Where:** `daemon/mod.rs:1172-1183` (`to_app`) → `:1209-1223` (`with_rights`: the message cloned for every session, the owner's too) → `daemon/session.rs:769-781` (`deliver`) → `:748-758` (`reply`) → `:668-744` (`for_guest`: cloned again, e.g. `:673`, `:686`) → `:577-609` (`remember`: every sent project's worktrees cloned on each `projects`) → `hive-protocol/src/lib.rs:59-67` (one `serde_json::to_vec` per session). `State::reply` (`mod.rs:1226-1232`) builds a `Scope` (`session.rs:118-130`, which clones `every_space()` and the whole `Sharing` through `Store::get`, `sharing.rs:148-153`) for every message to a teammate, presence included (`daemon/presence.rs:263`).
- **What:** a changed `comments` list (up to `LIST_LIMIT`, 3 MiB, the list R32.5.4 floods) costs each teammate two deep copies and one serialization, and each owner app one copy and one serialization: with 2 owner apps and 8 teammates, ~18 copies and 10 serializations of 3 MiB on one runtime worker, the bytes identical for every session that gets the message unchanged.
- **Proposed change:** pass `with_rights`' `Cow` on to `for_guest` without a second clone; serialize a borrowed message once per `to_app` and share the `Bytes` (a `Frame`'s payload is refcounted); build the `Scope` once per `send_presence`, and give `sharing::Store` a `spaces()` that copies only the ids. Measure a 3 MiB `comments` broadcast to 10 sessions before and after. R32.5.4's coalescing (32.8i) cuts how many; this cuts the cost of each.
- **Risk:** low. **Effort:** S–M. **Behaviour:** same.

### R32.20.20 Presence is worked out twice per change, each time rebuilding every list (P3)

- **Where:** `crates/hive/src/daemon/presence.rs:241-244` (`represence`: `send_presence()`, then `wake.notify_one()`), `:271-287` (`tick`: woken, it calls `send_presence()` again); `crates/hive/src/presence.rs:331-371` (`people`), `:378-430` (`Room::due`).
- **What:** each join, leave, `view` or reshow runs `Room::due` twice. Each run clones every app, builds a person (~5 strings) per session, then for each member a list of the N−1 others, compares it with the last sent and clones it again when it changed: O(N²) clones, twice, with N up to 2 owner apps, 8 teammates and 64 grace entries. `view`s are allowed at 20 a second per teammate.
- **Proposed change:** a wake only recomputes when the room is next due (`room.next(now)`); `represence` has already sent. Optionally a change counter in `Room` lets `due` skip building lists when nothing changed and no throttle or grace is due.
- **Risk:** low (the presence tests drive a fake clock). **Effort:** S. **Behaviour:** same.

### R32.20.21 `daemon/share.rs` does seven jobs, and mentions are split between it and `daemon/mod.rs` (P3)

- **Where:** `daemon/share.rs` (1 352 lines of code): per-person budgets and caches `69-412`, `1313-1351`; the Sharing settings and the socket `414-510`, `578-724`; the mention scope `511-576`; accept and handshake `726-951`; the teammate's frame loop and filters `953-1195`; place checks `1197-1282`; `welcome_guest` `1290-1311`. `Share` has 20 fields, 13 of them mutexes. The other half of mentions is `daemon/mod.rs:1985-2105` (`forget_mentions`, `send_mentions`, `welcome_mentions`, `read_mention`, `mentioned`). Three names are close: `shared.rs` (the shared Claude plugin folder, 21.9), `sharing.rs` (the Sharing settings) and `daemon/share.rs`.
- **What and why:** every multiplayer fix of Stage 32 (32.14, 32.17, 32.19, 32.8i) edits this one file: it is a conflict hot spot, like `app_frame` (R32.1.4). `presence.rs` (pure, with an injected clock) plus `daemon/presence.rs` (glue) is the shape the rest could follow.
- **Proposed change:** after 32.19 and 32.8i: `daemon/share/{mod.rs (Share, apply/reopen/end), accept.rs, guest.rs (served, guest_frame, served_as, serve), places.rs (relative, Resolved, in_shared), budgets.rs}` (the tests are already in `share/`); the mention functions of both files into `daemon/mentions.rs`; optionally `shared.rs` → `shared_plugin.rs`.
- **Risk:** low (a move). **Effort:** M. **Behaviour:** same.

### R32.20.22 GitHub answers are kept for teammates on a service that can never be shared, and cloned twice when served (P3)

- **Where:** `daemon/mod.rs:1832`, `:1866` (`#[cfg(unix)]` `keep_opened` on every open, the owner's included); `daemon/share.rs:1184-1189` (`keep_opened`: `replies.to_vec()`), `:348-366` (`keep_answers`), `:165-167` (`answer_bytes`: a whole `serde_json::to_vec` only to count bytes, another R32.2.16 site); `:1087` (`answered(..).is_some()` clones the kept `Vec<Control>` to test it) and `:1165` (cloned again to serve it); `:254` (`unavailable`: set on a service that cannot be shared, the local macOS one).
- **What:** on the Mac, which no teammate can join, every pull request, run or job log the owner opens is cloned, serialized to be measured and kept (up to `ANSWER_BYTES`, 16 MiB) for nobody. A kept answer outlives `GH_KEPT` (120 s): stale entries are dropped only when a new one is kept (`:351`).
- **Proposed change:** keep only when `share.unavailable.is_none()`; a `has_answer` that does not clone; count bytes with `json_len`; drop stale entries in `answered` too.
- **Risk:** low. **Effort:** S. **Behaviour:** same (a service that cannot be shared has no teammate to read them).

### R32.20.23 The teammates' health cache has no single flight (P3)

- **Where:** `daemon/share.rs:1332-1350` (`Share::health`: look, miss, `health::of` runs git, insert; the lock taken three times per worktree), called by `welcome_guest` (`:1305`) on each join, `ListProjects` and `SelectSpace`; the comment at `:1299-1300` ("git at most once per worktree in that time").
- **What:** two teammates who miss at once both run git for the same worktrees. After a service restart the teammates reconnect together with an empty cache: 8 joins × 20 shared worktrees × ~19 ms of git per worktree (28.5 §5.1) is ~3 s of git instead of ~0.4 s (derived, not measured).
- **Proposed change:** one flight per path (an in-progress marker later callers wait on). 32.8d's one-pass health makes each flight cheaper either way.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.20.24 The shared socket's accept loop drops every error and retries every 100 ms without a word (P3)

- **Where:** `daemon/share.rs:727` (`ACCEPT_RETRY`), `:738-745` (`Err(_) => sleep(ACCEPT_RETRY)`); the owner socket's loop for comparison, `daemon/mod.rs:260` (the same constant written again), `:268-297` (`taken`: only `EMFILE`, `ENFILE`, `ECONNABORTED` pass, logged at most once a minute by `log_due`, anything else ends the loop).
- **What:** a shared socket that breaks for good spins every 100 ms with nothing in `daemon.log`, while Settings → Sharing shows sharing on and nobody can join.
- **Proposed change:** use `taken`/`log_due` in `accept_guests`; on a failure that does not pass, set `share.error` and end the task.
- **Risk:** low. **Effort:** S. **Behaviour:** the log line keeps it the same; showing the error in Settings → Sharing changes what the owner sees (the human's call).

### R32.20.25 `apply_sharing` holds `share.applied` through a file write and two presence passes (P3)

- **Where:** `daemon/share.rs:620-628` (clippy `significant_drop_tightening` at `:620`); the same lock taken by a teammate's handshake: `listed()` (`:310`) from the async `guest` task (`:808`) and from `seat` (`:914`).
- **What:** the guard must cover `floor_all()` (someone newly listed never reads below the floor), but it is also held through `prune_mentions()` (lists the projects, writes `mentions.json`, sends mentions) and `reshow_presence()` (two `Room::due`, R32.20.20). Meanwhile a joining teammate's task blocks a runtime worker on this std mutex. No lock cycle was found (the share locks' order: `guests` → `apps`/`open`/`applied`/`store`; `applying` → `open` → `error`; `applied` → `inputs`/`mentions`/`room` → `apps`/`open`).
- **Proposed change:** end the guard's scope after `*applied = now;` and call `prune_mentions()` and `reshow_presence()` after it.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.20.26 The Sharing requests' user and group lookups run in the owner app's frame loop (P3)

- **Where:** `daemon/app.rs:588-596` (`GetSharing`, `SetSharing`: `block_in_place`, inline); `daemon/share.rs:274-280` (`group_names` → `getgroups` and `getgrgid` per group, `sharing.rs:62-74`); `sharing.rs:262` (`getpwnam` per person, up to 32); `set_sharing` → `apply_sharing` (`share.rs:582-628`, writes and rescopes).
- **What:** only a remote Linux service is shared, and those often resolve users through sssd or LDAP, where a lookup can take seconds. Up to ~33 lookups plus file writes run while that owner app's typing, acks and resizes wait: R32.1.1's mechanism.
- **Proposed change:** add both to 32.8n's `work.spawn` list.
- **Risk:** low (the app waits for `sharing` by type). **Effort:** S. **Behaviour:** same.

## 7. Themes, provenance and the small modules

A read-through of about an hour, as the task asks: `theme*`, `contrast.rs`, `provenance*`, `anchor.rs`, `alerts.rs`, `daemon/alerting*`, `uninstall.rs`, `legacy.rs`, `power.rs`, `background.rs`, `cli.rs`, `query.rs`, `locale.rs`, `mode.rs`.

### R32.20.27 A full uninstall leaves `provenance/`, `snapshots/`, `sharing.json` and `plugins-data/`, and so `~/.hive` itself (P2)

- **Where:** `crates/hive/src/uninstall.rs:33-49` (`DATA`, the names an uninstall removes), `:52-64` (`named`: the name, or the name then `.`), `:287-288` (`remove_dir(&paths.data)` only when empty, its failure ignored). Where the four are made: `daemon/mod.rs:188` (`paths.data.join("provenance")`), `daemon/mod.rs:192` (`sharing.json`), `paths.rs:181-183` (`snapshots`), `daemon/plugins.rs:414-416` (`plugins-data`, beside `plugins`). Both ways of uninstalling use the list: `hive uninstall` (`cli.rs:329`) and the app's dialog (`daemon/mod.rs:808`, `:815`).
- **What:** none of the four is in `DATA`, and `plugins-data` is not taken as `plugins`' own (the rule wants a `.` after the name). A full uninstall leaves the provenance stores (up to 64 MiB), the snapshot stores (bare git stores of the user's files, up to `SIZE_CAP`, 1 GiB per repository, `snapshot.rs:36`), the plugins' stores and the Sharing list. Then `remove_dir(~/.hive)` fails without a word, and the user reads "Hive is uninstalled." (`uninstall.rs:338`). None of them is in the list the dialog shows before confirming.
- **Evidence:** every name joined under `paths.data` (grep) against `DATA`. 30.5c added `themes` to `DATA` for this very reason ("would otherwise keep `~/.hive` from going", `TODO.md`). The integration test `the_app_uninstalls_hive_after_its_terminals_ended` (`tests/integration/uninstall.rs:133-170`) makes none of the four, so the gap is untested.
- **Proposed change:** add the four to `DATA`; give `provenance`, `sharing.json` and `plugins-data` `Paths` methods, as the other data files have, so the layout lives in one place; a test that every `Paths` data entry is `named` by `DATA` or `PROGRAM`.
- **Risk:** low (Hive's own names; the `hives()` guard still applies). **Effort:** S. **Behaviour:** changes: an uninstall removes four more things, then `~/.hive`. The human decides whether `--keep-data` keeps snapshots and provenance (as data) or removes them (as cache).

### R32.20.28 Provenance's one std mutex is held across file reads, whole-store writes and full scans (P3)

- **Where:** `crates/hive/src/provenance.rs`: `resync` `:698-703` (`look()` reads up to 2 MiB and hashes it under `inner`), `touch` `:744-763` (a `stat` per followed file under the lock), `repo()` → `load` `:770-830` (the first use reads and parses up to 16 MiB under it), `flush_within` `:838-874` (`fit` serializes, several passes past `REPO_BYTES`, `:1134-1166`, then `write_atomic` and `evict_files`, all under it), `stored` `:1169-1187` (clones up to 20 000 records on each flush). clippy `significant_drop_tightening` flags the same scopes (`:622`, `:745`, `:888`, `:941`, `:984`, `:1018`, `:1071`).
- **What:** one mutex serves the hook path (`saw`, run before `state.saw`, `daemon/app.rs:201-208`, so the agent's state waits), `who_wrote`, the Sessions list and the 2 s flush. While agents edit, each flush rewrites the whole repository file (up to 8 MiB) under the lock, and hooks wait behind it: the cost grows with the store, not the change.
- **Evidence:** code reading; not measured (most stores are far below their caps).
- **Proposed change:** read and stat before locking in `resync` and `touch`, as `record` already does (`look` at `:610`, lock at `:622`); in a flush, serialize under the lock and write after it, with a write mutex so flushes stay in order (re-check `project_removed` before writing); `Stored` borrows the records instead of cloning them.
- **Risk:** low; medium for the flush (a removal racing a write). **Effort:** S–M. **Behaviour:** same.

### R32.20.29 `agent_out` repeats its work on every agent message (P3)

- **Where:** `crates/hive/src/daemon/alerting.rs:118` and `:64` (`held_terminals` worked out twice for the same sessions, in `agent_out` and again in `sent_to`), `:117` (`scope()` clones every shared space with its projects whenever a teammate is connected), `:123` (`realert(Some(id))` works out every session's alerts for every agent, then keeps one session).
- **What:** this runs on each `agent_state` (each hook that changes a state) and on each follow or alert-for change. Cheap with today's few sessions; not measured.
- **Proposed change:** pass `taken` into `sent_to`; filter the sessions by `only` before `alerted`.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

## 8. Across these areas

### R32.20.30 The same small helpers, written again in each area (P3)

- **"An executable file" and "a program on the `PATH`":** `plugins/host.rs:117-128` (`runnable`) and `plugins/calls.rs:333-344` (`executable`) are the same function, and `code/discover.rs:295-305` (`executable`) a third copy; `mode.rs:47-49` (`mode::executable`) exists and `git.rs:64-70` and `wrapper.rs:179-186` use it. The `PATH` walk (absolute folders, first executable of that name) is `plugins/calls.rs:326-331` (`find`), `code/discover.rs:283-290` (`which`), `git.rs:63-70` and `wrapper.rs:179-186` (with a filter of its own). R32.2.17 lists the process runners, not these.
- **A text shown to people, each invisible character a space, clipped:** `plugins.rs:107-112` (`clip`) and `theme.rs:549-554` (`clip`) are byte for byte the same (both `QUOTE_LIMIT` 80); `plugins/host.rs:278-282` (`clipped`), `plugins/calls.rs:485-489` (`shown`), `plugins/view.rs:104-141` (`line`, `clipped`, `lines`, `markdown`'s map), `daemon/plugins.rs:328-334` (`shown`), `plugins.rs:1160-1163` and `:1199-1202`, and `hive-plugins/src/runtime.rs:212-218` (`one_line`, its own crate) map or clip the same way: 9 inline `invisible(c) { ' ' }` maps in `crates/hive/src`.
- **"At most N in a window":** `presence.rs:80-93` (`Views::take`), `daemon/share.rs:392-406` (`comment_due`, which 32.8i changes) and `plugins/calls.rs:148-158` (`room`); "at most once per interval per key": `daemon/share.rs:325-335` (`github_due`, pruned), `:368-377` (`log_now`, its map `Share::logged` never pruned, bounded by uids and people × request names) and `daemon/mod.rs:291-297` (`log_due`).
- **Smaller:** `query.rs:84-102` (`ask`) and `:135-149` (`request`) repeat the same handshake (`hello`, `Welcome`, `VersionMismatch`); `legacy.rs:148-154` (`remove`) is `uninstall.rs:263-270` (`delete`).
- **Proposed change:** `paths::which(name, path)` and `mode::is_program(path)`; one `text::shown(text, most, keep: &[char])` for the clip-and-clean family (with 32.8t's one invisible set, R32.3.5 = R32.5.30); a `limit` module with `Window { most, span }` and `Once<K>` (pruned), after 32.8i; a `handshake()` in `query.rs`; one remove helper.
- **Risk:** none (mechanical, covered by each module's tests). **Effort:** M in all, each part S. **Behaviour:** same.

### R32.20.31 Test-only and misplaced items, for 32.8ad (P3)

An addendum to R32.2.23 (which has `anchor::old_len` and `contrast::passes_aa`):

- `presence.rs:136` (`Grace::reconnecting`, `pub`): only its tests call it; `Room::people` (`presence.rs:350-352`) checks the same its own way.
- `theme.rs:151-155` (`theme::Catalog::read`): only tests call it; the service uses `read_with`.
- `anchor.rs:121-124` (`LineMap::new_len`) and its field (`:82`, set at `:153`): test-only, like `old_len`. Marking only the method `#[cfg(test)]` leaves the field dead, which `-D warnings` refuses, so the field goes with it.
- `contrast.rs:13-38` (`parse_hex`, `js_space`): reached only through `passes_aa`, so they go behind `#[cfg(test)]` with it; the product's colours are parsed by `theme::color` (`theme.rs:708-725`, which also takes `#rgba`), so `contrast_vectors.json` checks a parser the product does not use.
- `code/text.rs:55` (`Doc::offset`; its tests at `:284`, `:404-407`, `:487-492`, and `docs/architecture.md` names it) and `code/outline.rs:45` (`outline::symbols`; `ask` uses `found`/`positions`/`placed`): test-only. `code/server.rs:125` (`clipped`) and `:159` (`signal_group`) are `pub` but used only in their module (and its tests).
- Doc comments on the wrong function: `daemon/share.rs:320-324` (`log_now`'s text sits on `github_due`; `log_now`, `:368`, has none) and `:430-435` (`set_sharing`'s text sits on `pruned`; `set_sharing`, `:471`, has none).
- **Proposed change:** `#[cfg(test)]` (or use `reconnecting` in `people`); move the two doc paragraphs. **Risk:** none. **Effort:** S. **Behaviour:** same.

## 9. For other areas

Seen while auditing these areas. Not findings of this report; for the area named.

- **32.5 (security):**
  - R32.20.5 (the trust gate's race) and R32.20.9 (a `--version` read with no deadline, R32.5.24's class) need its verdict.
  - R32.20.1's option (a) keeps a hostile plugin's process alive longer, within its call deadline.
  - R32.20.17's last step (a cached worktree `realpath` in a teammate's confinement check).
  - A language server's text is cleaned of `char::is_control` only (`code/server.rs:125-130`, progress lines and "The language server failed: …"; `code/diagnostics.rs:23-26`), so bidi and zero-width characters pass where labels use `adapter::clip`; and theme problem lines quote JSON keys raw (`theme.rs:500`, `:518`), a plugin's theme included. Both are R32.5.30's family (32.8t); two more invisible-character sets for it: `presence.rs:482` (`is_bidi`) and `shared.rs:107` (`fair`).
  - `references::text_matches` (`code/references.rs:386-430`) has a cancel but no time limit (R32.5.25's class).
- **32.1 / 32.8n (the frame loop):** `code_open` waits in the owner app's frame loop for `plugins_settled` (≤ 1 s, once), `place()` (R32.1.2) and, for 1 MiB, ~0.8 ms of `Doc::new` plus the `didOpen` serialization (`daemon/code.rs:70-96`); `code_edit` runs there too (`app.rs:1290-1297`). R32.20.2 and R32.20.26 are more of R32.1.1's arms.
- **32.2:** R32.20.11 overlaps `search.rs` and R32.2.7. Two more "serialize to measure" sites for R32.2.16 (32.8r): `plugins/host.rs:390-396`, `:916-926` (R32.20.4) and `daemon/share.rs:165-167` (R32.20.22).
- **32.8o / R32.1.2:** `provenance.rs:592` clones every non-group project on each recorded edit only to leave out the groups before `place`; fix it with `holder`. `daemon/share.rs`' `Resolved::new` is the same loop (R32.20.17).
- **32.8aa (`app_frame`):** R32.20.18's `app_request` split.
- **32.8d:** each flight of R32.20.23 gets cheaper with the one-pass health.
- **32.8i:** R32.20.21 and R32.20.30's rate windows touch `daemon/share.rs` and `comment_due`: after it.
- **32.4 (frontend):** a hover never cancels its query (`src/viewer/hover.tsx:44`, `:82`; no `cancelQuery`, unlike occurrences, completion and references), so each superseded hover keeps a server request open for up to 30 s.
- **Tests (32.8b, R31.1.x):**
  - The flake at `tests/integration/code.rs:118` (tooling §4): the test's `status()` (`:51-58`) takes the first `CodeStatus` of any kind, while the `code_open` answer comes from a task after `users_path().await` and background `code_settings` tasks run unordered with it (R32.20.5's second variant). No path that publishes another status first was found; the likeliest mismatch is a field of the answer itself. Waiting for the status with `path == Some("a.fk")` (as `reaches` does for a state) and printing the unexpected message would show it in CI.
  - `floods_of_everything_a_teammate_may_send…` (14–15 s, `daemon/share/hostile.rs:313-339`): no sleep in the test; in about 8 of its 10 floods the service replies, the hostile peer never reads, `Rate` trips and the writer's last `limit` waits `LAST_WAIT` (2 s, `daemon/app.rs:1505`, `:1614`) for a peer that never reads: 8 × 2 s is about the time measured (a hypothesis from the code, not timed). One test per flood (a macro over `floods()`) lets nextest run them in parallel with the same assertions; or `Limits` carries `last_wait` beside `cap` so a test may shorten it.
  - `a_plugin_that_hangs_anywhere…` (30.4 s, tooling §3) waits out real deadlines on purpose (hostile plugins, 31.2m); not looked at further.
  - R31.1.14's plugin `Service` fake: still 5 copies; the probe of this task needed a sixth.
- **Windows (frozen, D17.0, no new work):** `lsp::uri` (`code/lsp.rs:90-101`) would turn `C:\x` into `file://C%3A%5Cx`.

## 10. Checked, with no finding

- **Panics:** none outside tests in these areas (§2).
- **Plugins:**
  - Every frame of a plugin process is bounded (`MAX_PAYLOAD` both ways, calls measured before they are sent, answers fitted), its rates counted from the first thing it sends, its memory looked at every second off the runtime (`Hosts::watch` → `spawn_blocking`), its log a 64 KiB ring never in `daemon.log`.
  - Calls to one process go one at a time (`turn`), at most `WAITING` (16) waiting; `pending` holds at most one entry. `call_at`'s `busy` count is not cancellation-safe (a dropped future would leave it raised), but no caller drops one: every plugin call runs in a plain `tokio::spawn`, never aborted.
  - Events are coalesced per plugin and kind (`Hosts::event`), renders per place (`Shown`: one running, one waiting, 16 in a row, 10 a second per view), installs waiting for an answer capped (`REVIEW_LIMIT`).
  - Compiling is cheap enough not to cache: 51–96 ms for the examples (§2), once per process; an instance is kept between calls and rebuilt only after a trap or a timeout.
  - `storage-get` parses the whole store on each call, but a full 1 MiB store parses in 0.19 ms, so even 100 calls a second cost 2% of a core.
  - The hook path's plugin work (`plugin_agent` twice per event, `daemon/agents.rs:91`, `:124`) costs 41 ns each.
  - `wasmtime`: epoch interruption checked by the clock (`runtime.rs:301-310`), memories and tables capped together (`Budget`), no guard pages and 16 MiB reserved to grow, host-call fuel at 4 MiB; WASI with an empty context and a clamped clock.
  - `https-request` builds a client per request (`hive-plugins/src/net.rs:267-291`): that is what pins the connection to the addresses checked (`resolve_to_addrs`), at most 10 a second; not worth caching.
- **Code intelligence:** a server's message is capped at 16 MiB and its headers at 8 KiB (`code/lsp.rs:13-15`, checked before buffering), its write queue at 32 MiB (`code/server.rs:35`), its error output in a 64 KiB ring. Every list is capped: diagnostics 500, occurrences 1 000, references 2 000 and 3.5 MiB, definitions 100, symbols 5 000, completion 200 items and 1 MiB, hover and completion docs 32 KiB, progress 64 tokens, `workspace/configuration` 100 items, the snippet parser's steps and depth. Pending requests are removed on the answer, a timeout, a cancel (with `$/cancelRequest`), the server's end and a send to a dead server; a session's queries are cancelled when it goes. Documents: at most 256, each at most 1 Mi UTF-16 units. Each server runs in its own process group at nice 10, is stopped by `shutdown` → `exit` → SIGTERM → SIGKILL, has 120 s to `initialize`, restarts after a crash at once, then after 10 s and 60 s, then stays stopped. No project program runs before the project is trusted (project candidates are only `stat`ed). UTF-16 conversion lives in one place (`code/text.rs`).
- **Multiplayer:** every per-teammate queue and map is bounded and goes with the session: the output queues (`QUEUE_FRAMES` 1 024, `QUEUE_BYTES` 64 MiB), `Rate`, `work.tasks` (aborted in `unseat`), the session's lists, `Share.guests`, `pending`/`refusing` (on drop), `asked`/`written`/`git` (pruned on each call), `health` (pruned on each read), `answers` (256 entries, 16 MiB), presence (`apps` on leave, grace 64 entries and 4 per person, `Views` 20), mentions (100 per person, 256 KiB). The presence task does not poll when nothing is due. No std guard is held across an await in `daemon/share.rs` or `daemon/presence.rs`, and no cycle was found among the share module's locks (R32.20.25). The three path checks differ on purpose (`share::relative`, `file::relative`, `presence::check_tab`). `roles.rs`' tables have no wildcard.
- **Small modules:** themes bound every input and refuse links and FIFOs, read the folder off the runtime, and take the themes lock before the plugins' (no inversion with `plugins_changed`); `contrast` and `alerts` are pure; `anchor`'s diff and relocation have work bounds; provenance checks every payload field, runs git outside its lock and sets a corrupt store aside; uninstall refuses a `HIVE_HOME` that is or holds the home folder; legacy's move puts back what moved on a failure; `power` changes its assertion only when it must; `background`, `query` and `locale` are bounded. `hive hook Stop` with no service: 13.1–13.6 ms per call with one runtime worker or ten (the multi-thread runtime of `cli.rs:384-391` costs nothing measurable).

## 11. For the human (⏸ checkpoint)

The findings that would become tasks, with a recommendation each. The rest (R32.20.9–16, R32.20.18–25, R32.20.28–29) are P3s to leave for Stage 33's code passes (D33.5) unless a later task touches their file anyway.

1. **R32.20.1 (P2, behaviour):** a plugin past its host-call rate is slowed down instead of ended, and ended only far past it (option a), with the example bounded too (option b)? *Recommend yes to both*, 32.5 agreeing on (a): `docs/plugins.md:268` and architecture's "Plugins' code" item 4 change. About 2 points; with 32.8h (plugin consent, same files) or right after it.
2. **R32.20.2 + R32.20.26 (P2 + P3):** plugin changes' reload and the Sharing requests leave the owner app's frame loop? *Recommend yes*, added to 32.8n (1 point → 2).
3. **R32.20.5 (P2):** the trust gate checked again in `ensure`? *Recommend yes*, after 32.5's verdict; with R32.20.6 (the `--version` message) and R32.20.8 (a refused edit says why): one small code-intelligence task, about 2 points.
4. **R32.20.27 (P2, behaviour):** a full uninstall removes `provenance/`, `snapshots/`, `sharing.json` and `plugins-data/`, then `~/.hive`; and `--keep-data` keeps snapshots and provenance? *Recommend yes* (keeping them, as data), 1 point.
5. **R32.20.17 (P2):** an early return in `in_shared` for frames with no place? *Recommend yes*, 1 point, after 32.19 and 32.8i (the same file); R32.20.24's log line can go with it.
6. **R32.20.7 (P3, measured):** the line starts kept in `text::Doc`? *Recommend yes* in Stage 33's code passes: under a millisecond today, but on every keystroke and query.
7. **R32.20.3 (P3):** the plugin ticker only while a call runs? *Recommend yes*, small, with item 1.
8. **R32.20.14 and R32.20.15 (P3, behaviour):** no `didChange` for a server that asks for none; a lowered `max_servers` applied at once? *Recommend yes to both*, in Stage 33.
9. **R32.20.31 (P3):** add to 32.8ad's dead-code list. *Recommend yes.*
10. **R32.20.21, R32.20.12 (P3, structure):** split `daemon/share.rs` and `code.rs`? *Recommend later* (Stage 33), after the Stage 32 fixes that edit them, as R32.1.4/R32.1.5's splits.

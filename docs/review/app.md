# Review 32.3: the Tauri app

Task 32.3 (`TODO.md`). An audit (D31.1): nothing here changed product code, a test, a script or a workflow. Each finding is for the human to accept or refuse at 32.7. None of them removes or loosens a gate (rule 6, D31.2).

- **Commit audited:** `508f8696` (`main`, 2026-12-11), `src-tauri/` (Hive 0.36.0).
- **Machine:** Apple M5 (10 cores), 24 GB, macOS 27.2.1 (26B131). rustc 1.99.1, Apple clang 21.0.0. Other agents ran Stage 32's audits at the same time: the 1-minute load average is given next to every timing (2.8–10.3 during these runs), and each timing was run at least twice.
- **What ran:** no window was opened and the app was never launched. Measurements are throwaway harnesses (session scratchpad, not in the repository) and commands under a throwaway `HOME`/`TMPDIR`/`XDG_*` in `/var/tmp/hive-323`; `/Applications/Hive.app` was only read (file sizes, and its `hive` and `hive-plugins` copied to `/var/tmp`). Nothing ran the real `claude`.
- **Earlier reports:** 28.5's `docs/review/performance.md` (service and webview baselines, the cold-start procedure) and 31.1's `docs/review/tooling.md` (tests, scripts, CI). Their findings are cited, not repeated.

## 1. Summary

| Id | Finding | Priority | Effort |
|---|---|---|---|
| R32.3.1 | `main.rs` holds ~250 lines of logic (menus, tray, notifier choice, menu-key adapters) under an exclusion granted for "pure wiring": no coverage, no mutants | P1 | M |
| R32.3.2 | Sync commands run on the main thread; five of them wait for a process there (`defaults`, `open`, `afplay`'s spawn), and the large-payload ones decode and re-encode it there | P2 | S |
| R32.3.3 | The bridge script `cmp`s the 23 MB `hive` and 23.7 MB `hive-plugins` against the installed copies on every connect: 45–80 ms before `hive bridge` even starts | P2 | S |
| R32.3.4 | `lib.rs` is 5 107 lines doing seven jobs; 110 one-line `Host` forwards plus 142 one-line commands are ~2 300 of them | P2 | M |
| R32.3.5 | A teammate's name is cleaned of invisible characters with two different sets in the same crate (`limits::bidi` vs `remote::invisible`), and a third copy lives in the service | P2 | S |
| R32.3.6 | `pump` parses and re-serializes every control message while holding the link's mutex, which every command on the main thread takes: 2.8–5.7 ms for a 3 MiB `files` | P3 | S |
| R32.3.7 | Blocking file work on the async runtime: saving, reading and installing an update, reading and copying a 13 MB Linux build for an upload | P3 | S |
| R32.3.8 | `whole_file` grows a `hive-file:` answer (up to 100 MiB) from 1 MiB reads without reserving its known size: 6–18 ms and up to ~192 MiB at the peak, instead of ~1.5 ms | P3 | S |
| R32.3.9 | `guard_ipc` scans the runtime's ~25 700 classes on the main thread at start (11–13 ms the first time) | P3 | S |
| R32.3.10 | `macos.rs` repeats the `objc_msgSend` transmute inline 7 times beside its own checked helper `message`, and builds an `NSString` in 3 places | P3 | S |
| R32.3.11 | The app's own messages to the UI (17 types) are ad-hoc `json!`; `terminal_kept`, `terminal_exited` and `update_ready` are each built twice | P3 | M |
| R32.3.12 | `src-tauri/Cargo.toml` still says `description = "A Tauri App"`, `authors = ["you"]` | P3 | S |

**In short.** The app is sound: no `unwrap`/`expect`/`panic!` outside tests, no lock held across an `.await`, one consistent lock order, and every value from a remote capped. What needs work is structure and the main thread. `main.rs` has grown real logic under a coverage and mutants exclusion meant for wiring (R32.3.1). Every IPC command is sync, so it runs on the main thread, and a few of them wait on processes there (R32.3.2). On the startup path, the bridge script compares two ~23 MB files on every launch before it starts `hive bridge`: 2–3× the 26.5 ms the bridge itself takes to `welcome` (R32.3.3). `lib.rs` mixes seven jobs in one file, as the service's daemon did before 9.20 split it by job (R32.3.4).

## 2. Startup and the main thread

### What runs before the first frame

Everything in `main.rs`'s `setup` runs on the main thread, before the event loop draws anything. In order:

| Step | Where | Cost |
|---|---|---|
| Panic hook, descriptor limit raised | `main.rs:16–19`, `fds.rs:65–84` | two system calls |
| Plugins: single instance (a socket in `/tmp`; a second launch exits here), window state, opener, notification, updater | `main.rs:23–35` | not measured |
| Log opened and rotated, stderr sent to it | `log.rs:51–61` | a rename and an open |
| App menu (5 menus, ~30 items) | `main.rs:490–532` | not measured |
| Bridge command (one `stat` of the bundled `hive`), `current_exe` read four times | `main.rs:59–68, 95, 440`, `lib.rs:137–158` | microseconds |
| Notification center delegate, authorization asked (asynchronous) | `macos.rs:241–254, 323–361` | not measured (XPC to `usernoted`) |
| Wake observer, `applicationShouldTerminate:` added | `macos.rs:1283–1319, 433–452` | class registration |
| Traffic lights: a deferred `NSWindow` is made, measured and released (never shown) | `macos.rs:536–596` | not measured (it would need a real `NSWindow`) |
| The window and its `WKWebView` built; WebContent starts loading `index.html` | `main.rs:152–161` | the big one; not measurable without a window |
| `with_webview`: drops, IPC guard, frame guard, WebRTC off | `main.rs:172–198`, `macos.rs:681–1013` | the IPC guard's class scan: **11–13 ms** (R32.3.9) |

Then the page loads (28.5: ~0.1 s to the project rows in a browser) and calls `connect`, on the main thread too: it spawns `/bin/sh -c BRIDGE_SCRIPT`. The script compares two files byte by byte before it `exec`s `hive bridge` (**45–80 ms**, R32.3.3). Then the bridge reaches `welcome` (28.5: 26.5 ms p50), the app asks for `list_projects`, and the projects arrive (28.5: 14 ms for one worktree, 0.4 s for 21, its hot spot 1).

**Measured here, without a window:**

| What | Command / harness | Result | Load (1 min) |
|---|---|---|---|
| The bridge script's two `cmp -s` (identical files: the installed 0.36.0's `hive`, 23 160 368 B, universal, and `hive-plugins`, 23 735 760 B, against copies; warm page cache) | `/bin/sh -c 'cmp -s …; cmp -s …'`, 20–30 runs × 3 | p50 **53.1 / 85.8 / 53.6 ms** (min 46.8) | 2.85 / 5.65 / 6.44 |
| The same shell running `true` (the baseline) | 30 runs × 2 | p50 3.7 / 7.6 ms | 6.44 / 5.65 |
| `objc_copyClassList` + a name scan, AppKit and WebKit loaded (C, `-O2`; no `NSApplication`, no window) | 3 processes × 5 calls | first call **11.4 / 13.1 / 12.1 ms** (the copy alone 9.2–9.8 ms); later calls ~2 ms; 25 673 classes | 7.3–7.9 |

**For the human at 32.9.** The app's cold start needs a window, so it is not measured here. 28.5 §6a's QuickTime procedure still applies. One addition gives the main thread's own profile up to the first frame: `xcrun xctrace record --template 'App Launch' --launch /Applications/Hive.app --output /tmp/hive-launch.trace`. Then, in Instruments, the main thread's samples before the first frame show the steps above that are marked "not measured". Run it before and after R32.3.3 and R32.3.9 to see their gain.

### What the main thread does once running

- **Every IPC call.** All 142 commands are sync (`lib.rs:3746–3747`: an `async` command left a macro line uncovered). Tauri runs a sync command inline in its `ipc://` scheme handler (`tauri-macros` 2.7.4, `command/wrapper.rs:398–432`, `body_blocking`). WebKit calls that handler on the main thread. The code says so itself (`lib.rs:4569–4570`, `5076–5077`). Most commands take the link's mutex, encode one frame and queue it on an unbounded channel: microseconds. The exceptions are R32.3.2.
- **Every message to the UI.** Tauri's `Channel::send` either evaluates the message as script (JSON under 8 KiB, raw bytes under 1 KiB) or stores it for the page to fetch (`tauri` 2.12.5, `ipc/channel.rs:36–38, 293–330`). Both go through the main thread. This happens for every control message and every terminal output burst (19.9's joining keeps the bursts few). 28.5 §6c's pending "Tauri leg" measurement covers this cost.
- **Deliberate waits:** `bye_hosts` blocks for at most 2 s before the window closes (`lib.rs:3792–3797`), and the `Exit` event blocks at most 2 s on the bridge's end and then installs a pending update (`lib.rs:3729–3739`). Both happen while quitting.
- **AppKit's own:** menus, the tray, drops (`macos.rs:709–763`), paste (`lib.rs:5076–5081`), the navigation checks of every frame (`macos.rs:1068–1121`), and notification clicks.

### Build cost (no finding)

`cargo build -p hive-app --timings` (debug, a fresh target folder): **36.3 s**, 447 units, 247 s of CPU (load 6.5 at the start, 10.3 at the end). The slowest units are `objc2-foundation` 15.5 s, `tauri-utils` 10.2 + 7.7 s and `hive-protocol` 9.6 s. `hive-app` itself takes 2.1 s (lib) and 2.9 s (bin). After `touch src-tauri/src/lib.rs`, the rebuild takes **3.4 s** (load 7.6). Nothing here needs a task.

## 3. Module size and boundaries

| File | Lines | Of which tests | Jobs |
|---|---|---|---|
| `lib.rs` | 5 107 | 0 (`tests.rs`: 5 591) | bridge script and WSL modes (1–316); navigation and IPC URL checks (317–402); `Hive` and its 20 injected OS hooks (403–1012 with notifications, the tone's WAV, `afplay`, `open`, `defaults`); `Link`, the per-connection state (867–1245, 27 fields); `Hive`'s requests and the `hive-file:` reader (1342–2072); 110 `Host` forwards (2074–3052); updates (3053–3138); the connection: `start`, `speak`, `burst`, `pump`, allowlists (3140–3740); 142 commands (3742–5095) |
| `macos.rs` | 2 702 | ~1 380 | notification center, quit, traffic lights, drops, IPC/frame guards, paste, wake: all through the Objective-C runtime |
| `remote.rs` | 829 | (5 files: 3 639) | ssh links, install, backoff, supervision |
| `main.rs` | 626 | — (excluded) | wiring, plus R32.3.1 |
| `limits.rs` | 553 | (715) | a remote's caps |
| `menu.rs`, `tray.rs`, `scheme.rs`, `quote.rs`, `download.rs`, `log.rs`, `fds.rs` | 324, 313, 295, 186, 146, 188, 192 | small | one job each; no finding |

`Link` mixes three kinds of state. Thirteen of its fields are used only on the local link: `crashed`, `remotes`, `menu_keys`, `accelerators`, `update`, `approved`, `translocation_told`, `bundled`, `mode`, `confirm_close`, `asked`, `reads`, `last_read`. Four are used only on a remote link: `host`, `refused`, `owner`, `status`. The rest are shared. The comments ("on the local link only") carry the invariant that the type does not. This is part of R32.3.4.

## 4. Findings

### R32.3.1 `main.rs`: logic under a "pure wiring" exclusion (P1)

- **Where:** `src-tauri/src/main.rs:370–626`: `list_wsl`, `disable_browser_keys`, three `notifier`s and `plugin_notifier` (`438–473`: the choice between the notification center and the plugin depends on `in_app_bundle`), two `open_file`s, `app_menu` (`489–532`: a loop over `MENUS`, a 14-arm `Native` → predefined-item mapping, the roles), `AppMenu`/`AppSubmenu` (`534–563`), `tray`/`tray_menu`/`update_tray`/`create_tray` (`565–626`). The doc comment of `app_menu` sits on `open_file` (`475–477`).
- **What:** `COVERAGE_EXCLUSIONS.md` allows `main.rs` because it is "pure wiring … It may only contain `tauri::Builder` setup; commands and any logic live in `src-tauri/src/lib.rs`". `.cargo/mutants.toml` excludes it from mutants too. `CLAUDE.md`: "only whole files that are pure wiring with no logic … 'Hard to test' is never a reason". Since 17.13 (menus), 17.19 (notifier), 17.22 (tray) and 28.7 (menu keys), about 250 of its 626 lines are logic that no test runs and no mutant checks. Swapping `Native::Zoom => P::maximize` for another item, or inverting the bundle check, passes every gate.
- **Proposed change:** follow the pattern the file already uses for menu keys (`menu::MenuKeys` and `Submenu`: traits in `lib.rs`, one-call adapters in `main.rs`). Add a small menu-building trait (`item`, `separator`, `native(Native)`, `submenu(title, role)`) driven by a tested `menu::build(&dyn MenuBuilder)`. Have `tray::place` also decide `update`/`create` from a `View` (it already decides half). Pick the notifier in `lib.rs` from `in_app_bundle`. `main.rs` keeps only the Tauri calls. If a piece cannot move, the human decides whether the exclusion's wording should grow.
- **Risk:** muda builds menus on the main thread only, so the adapters themselves stay untested. Only the decisions move. **Effort:** M. **Behaviour:** same.

### R32.3.2 Process waits and payload work on the main thread (P2)

- **Where:** `title_bar_action` (`lib.rs:1382–1391`, command `5018–5024`), `open_path` (`1554–1566` → `mac_open` `719–744`, command `4569–4574`), `open_url` / `open_notification_settings` / `open_privacy_settings` (`1571–1576`, `1510–1513`, `1494–1498` → `tauri_plugin_opener::open_url`, `main.rs:81–83`), `play_tone` (`1527–1533` → `afplay` `694–709`), and the commands carrying a whole buffer: `save_file` (`4489`), `code_open` (`4125`), `write_terminal` for a paste (`3869`).
- **What:** these sync commands run on the main thread (§2).
  - `title_bar_action` starts `/usr/bin/defaults` on every double click on the title bar and polls it every 10 ms (`output_within`, `LIST_POLL`). That takes at least 10 ms, up to `DEFAULTS_WAIT` = 2 s.
  - `open_path` waits for `/usr/bin/open`, twice when the first one fails (D21.1).
  - On macOS the opener plugin's `open_url` is `open::that`, which waits for `open` too (`open` 5.4.5, `lib.rs:388–392`).
  - `play_tone` writes the tone's file the first time and spawns `afplay` plus a waiting thread.
  - A 1 MiB `save_file` or `code_open` is decoded from the IPC JSON and re-encoded as a frame on that thread.
- **Evidence:** load 3.5, 20 runs each: `defaults read -g AppleActionOnDoubleClick` p50 8.8 ms (5.5 ms at load 6.4). `open -- <missing file>` p50 6.1 ms, `open -t -- <missing file>` 12.4 ms: the failing path only, since a real `open` would open a window and was not run. A 1 MiB JSON round trip takes 1.3–2.3 ms (R32.3.6's harness). While any of these runs, the window and every other IPC call wait.
- **Proposed change:** `#[tauri::command(async)]` on these commands. Tauri then runs them on its async runtime. The function stays sync, so its tests and coverage stay as they are; commands with a `State<'_>` argument must return a `Result`, so `title_bar_action` becomes `Result<&'static str, String>`. For `title_bar_action`, reading the global domain in process (`NSUserDefaults` `stringForKey:`, through `macos.rs`) removes the process altogether. `pasted_files` and `set_tray` stay on the main thread (AppKit).
- **Risk:** check that the `async` attribute's expansion adds no uncovered line (the reason the commands are sync). `open` and `afplay` are separate processes, so any thread may start them. **Effort:** S. **Behaviour:** same.

### R32.3.3 The bridge script compares 47 MB on every launch (P2)

- **Where:** `BRIDGE_SCRIPT`, `lib.rs:64–87`: `cmp -s "$src" "$hive"` (line 75) and `cmp -s "$plugins" "$hive-plugins"` (line 81).
- **What:** the script makes sure `~/.hive/bin/hive` (and `hive-plugins`) match the app's bundled ones. Each launch (and each Windows mode switch) first reads both pairs completely, about 94 MB, before it `exec`s `hive bridge`. Its only purpose is to notice an app update, which changes the files only on a new version.
- **Evidence:** §2: p50 53–86 ms (min 47) for the two compares on a warm cache, against 3.7–7.6 ms for the bare shell (load 2.9–6.4). 28.5 timed `hive bridge` from start to `welcome` at 26.5 ms, without the script. So the compare is 2–3× the bridge's own start, and it delays the first `welcome` and project list by that much. A cold cache (just after login) or WSL's 9P path (Windows, frozen by D17.0) costs more; neither was measured.
- **Proposed change:** compare cheaply first. After copying, the script writes a stamp beside the copy that names what it copied (the source's size and modification time, from `ls -ln`/`stat`, or the app's version and the size). A later run copies only when the stamp differs, and so skips `cmp` on every launch but the first after an update. Alternatively, the app checks the stamp in Rust before spawning and passes a flag.
- **Risk:** a copy altered in place under an unchanged stamp is no longer replaced at launch. `~/.hive/bin` is 0700 and the user's own; 32.5 weighs this. **Effort:** S. **Behaviour:** same (the copy is still made whenever the bundled build changes).

### R32.3.4 `lib.rs`: seven jobs and ~2 300 lines of forwarding (P2)

- **Where:** `lib.rs` (§3); `Link` (`867–935`); `Host`'s 110 forwards (`2074–3052`, each `self.link().send(0, &Control::X { … })`); the 142 commands (`3742–5095`, 109 of them `hive.on(host.as_deref())?.x(…)`); the list of 142 in `main.rs:204–347`.
- **What:** one file holds the bridge script, the URL guards, the OS integrations, the connection state machine, the `hive-file:` reader, updates and the IPC surface. Each new service request touches a `Host` method, a command and `main.rs`'s list (the task brief's "New service request" path), all one-line forwards. `Link`'s local-only and remote-only fields are told apart by comments only.
- **Evidence:** 5 107 lines; `tests.rs` is 5 591 more in one file; the daemon got the same split by job at 9.20 (`docs/architecture.md`, `hive::daemon`).
- **Proposed change:** (a) split by job, moving code without changing it: `bridge.rs` (script, `bridge_command`, `Modes`), `guards.rs` (`app_url`, `dev_server_url`, `frame_navigation`, `ipc_from_app`), `platform.rs` (notifications, tone, `afplay`, `mac_open`, `defaults`), `link.rs` (`Link`, `Term`, `start`, `speak`, `burst`, `pump`, `End`, the allowlists), `requests.rs` (the `Host` forwards), `update.rs`, `commands.rs`, with `tests.rs` split the same way. (b) Optionally, then, give `Link` a local-only part (`Option<Local>`) so the invariant is in the type. (c) Optionally, replace the 110 forwards with one `Host::request(&self, message: Control)` called from the commands.
- **Risk:** (a) changes only `use` lines in the tests. (c) changes about 300 test call sites (`hive.list_branches(…)` → a request); no assertion changes, but under D31.2 it is the human's call. Keep the commands typed: a generic "send any `Control`" command would widen the IPC surface (32.5). **Effort:** M. **Behaviour:** same.

### R32.3.5 Invisible characters in names: two sets, three copies (P2)

- **Where:** `limits.rs:507–508` with `bidi` (`533–542`); `remote.rs:718–744` (`shown_name`, `invisible`); `crates/hive/src/adapter.rs:124–142` (`invisible`).
- **What:** a teammate's name from a shared service is cleaned in two ways in this crate.
  - The presence chips, comment authors, mention authors and `welcome`'s `you` go through `remote::shown_name`, whose set is the service's `adapter::invisible`, copied character for character.
  - `driving`'s `driver_name`, `drive_asked`'s `by_name` and `terminals`' `opener_name` and `driver_name` (`NAMES`) go through `limits::walk`, which removes only C0/C1 controls and `bidi`'s narrower set.
  - So U+00AD, U+034F, U+180B–U+180F, U+2028–U+2029, U+2060–U+206F, U+3164, U+FE00–U+FE0F, U+FFA0, U+FFF9–U+FFFB and the tag characters U+E0000–U+E007F survive in a driver's name but not in a presence chip. The same person can look different in two places, or two people the same.
- **Proposed change:** one `invisible` in `hive-protocol` (beside `check_login` and `DISPLAY_LIMIT`, which both sides link), used by the service's `adapter`, by `shown_name` and by `limits::walk`'s `NAMES` arm.
- **Risk:** low. **Effort:** S. **Behaviour:** changes for the `NAMES` fields, which lose more characters (no `docs/hive.md` rule moves). For the human, with 32.5's verdict on the spoofing side.

### R32.3.6 `pump` parses under the link's mutex (P3)

- **Where:** `lib.rs:3341–3483`: `let mut link = lock(link)` comes before `serde_json::from_slice::<Value>` (3344), before `limits::check`/`limits::typed` for a remote (3351–3390, a `Value` → `Control` → `Value` round trip), and before `link.to_ui(value)` (3483, where `Channel<Value>::send` serializes it).
- **What:** every sync command on the main thread takes the same mutex (`Host::link`), so a keystroke arriving while a large message is parsed waits for it. Large messages are frequent: `files` is resent whole (up to `LIST_BUDGET` = 3 MiB) whenever the file list changes, and `file` carries up to 1 MiB of text.
- **Evidence:** release build with `lto`, one codegen unit, 50 runs. "Today" means parse to `Value`, set `channel`, `to_string`. "Type + splice" means reading only `type` through a borrowed struct and splicing `channel` into the service's bytes.

  | Message | Today p50 | Type + splice p50 | Load |
  |---|---|---|---|
  | `files`, 3 MiB | 2.8–5.7 ms | 0.8–1.3 ms | 6.8–8.8 |
  | `file`, 1 MiB of text | 1.3–2.3 ms | 0.7–1.1 ms | 6.8–8.8 |
  | `projects`, 20 worktrees | 18 µs | 4 µs | 8.8 |

- **Proposed change:** (a) parse (and, for a remote, check and type) before taking the lock: the work needs no link state. (b) Optionally, on the local link, forward the service's bytes with `channel` spliced in, sent as `InvokeResponseBody::Json` instead of a `Value`. That saves the re-serialization too. A remote's messages keep the typed round trip (26.19).
- **Risk:** (b) must keep `type` checked and `host` added as today. **Effort:** S (a), M (b). **Behaviour:** same.

### R32.3.7 Blocking file work on the async runtime (P3)

- **Where:**
  - `Hive::downloaded` → `download::save` (`lib.rs:3097`), from `check_update`'s spawned task.
  - `install_update` → `install_pending` (`3119–3126`): `Saved::read` plus a SHA-256 of the whole update, then the updater's `install`, which unpacks and replaces the app.
  - `Remotes::upload` (`remote.rs:619–621`): `std::fs::read` of the 11.4–13.4 MB `hive-linux-<cpu>`, then `upload_input` (`344–350`) copies it once more behind its header line.
- **What:** synchronous disk work, hashing and unpacking inside `async` tasks on Tauri's Tokio runtime, which also runs every link's `pump` and writer. The work is rare (an update, an upload per host version), but each run holds a worker for its whole length.
- **Proposed change:** `tokio::task::spawn_blocking` around the save, the read and the install; `tokio::fs::read` for the build; write the header line and then the bytes, without concatenating them.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.3.8 `whole_file` does not reserve the size it knows (P3)

- **Where:** `lib.rs:2006–2020` (`body.extend(bytes)` per 1 MiB read), and `frame.payload.to_vec()` for each data frame (`3301`).
- **What:** the first `file_range` gives the size (at most 100 MiB, a PDF), but the answer grows by doubling: 7 reallocations for 100 MiB, each copying what was read so far. During the last one, 64 MiB and 128 MiB are both held, and `SERVING` lets 4 answers run at once.
- **Evidence:** release harness, 100 × 1 MiB, 15 runs: `extend` p50 6.3 / 18.3 ms against 1.4 / 1.5 ms with the size reserved (load 7.5).
- **Proposed change:** `Vec::with_capacity` of the reported size, capped at `(READS + 1) × READ_LIMIT`, after the first read.
- **Risk:** none (the cap bounds a lying size). **Effort:** S. **Behaviour:** same.

### R32.3.9 The IPC guard scans every class at start (P3)

- **Where:** `macos.rs:841–857` (`class_named`), called by `guard_ipc` (`794–838`) from `main.rs:180`, on the main thread while the page loads.
- **What:** to find wry's script-message class (named `WryWebViewDelegate` plus a version suffix that objc2 generates), it copies the runtime's whole class list and checks every name.
- **Evidence:** §2: 25 673 classes with AppKit and WebKit loaded; the first call takes 11–13 ms (9.2–9.8 ms of it in `objc_copyClassList`), later calls ~2 ms. The app's real scan stops at the class when it finds it, so the copy is the part that always costs.
- **Proposed change:** measure it in 32.9's launch trace first. If it shows, there are two options. One: build the exact name objc2 gives the class, fragile across wry updates. Two: always take the fallback the function already has, removing the `ipc` message handler, which loses Tauri's `postMessage` fallback. That is a 24.14 security design point for 32.5.
- **Risk:** see above. **Effort:** S. **Behaviour:** same (the first option); changes the IPC fallback (the second).

### R32.3.10 `macos.rs`: the unsafe call pattern written out seven times (P3)

- **Where:** inline `std::mem::transmute::<unsafe extern "C" fn(), …>(objc_msgSend)` at `macos.rs:169, 184, 207, 229, 563, 566, 570`, while `message::<F>()` (`487–491`) does the same with a compile-time size check. `NSString` from a C string at `280–284` and `1225–1230` besides the helper `ns_string` (`1127–1137`).
- **What:** the older functions (notification center, traffic lights) predate the helpers. Every inline copy repeats an unsafe signature cast that the helper already checks.
- **Proposed change:** use `message` and `ns_string` throughout. The two `NSRect` calls (`574`, `619`) need a `message_rect` for `objc_msgSend_stret` on x86_64.
- **Risk:** low (tested by `macos.yml`'s coverage and mutants). **Effort:** S. **Behaviour:** same.

### R32.3.11 The app's own UI messages have no type (P3)

- **Where:** `json!({"type": …})` for `terminal_kept` (`lib.rs:1100`, `1174`), `terminal_exited` (`1121`, `1195`), `update_ready` (`3066`, `3102`), and 14 more types (`translocated`, `app_mode`, `files_dropped`, `quit_requested`, `disconnected`, `notification_clicked`, `notification_permission`, `terminal_permissions`, `terminal_reattached`, `update_checked`, `update_failed`, `menu`, `tray_clicked`, `host_link` in `remote.rs:686–699`).
- **What:** the shape of each message lives in a `json!` literal, two of them twice, and in `src/protocol` on the UI side. Nothing ties the two sides: a renamed field passes the Rust tests and the UI's own tests.
- **Proposed change:** one serde enum, tagged by `type`, for the messages the app itself sends (in `src-tauri`, or in `hive-protocol` beside `Control`), built through it in every place.
- **Risk:** low. **Effort:** M. **Behaviour:** same.

### R32.3.12 Template text in the app's manifest (P3)

- **Where:** `src-tauri/Cargo.toml:4–5` (`description = "A Tauri App"`, `authors = ["you"]`), `9`, `12–14` (template comments).
- **What:** these are the leftovers of `create-tauri-app`. No effect on the macOS bundle was found, but any tool that reads the crate's metadata shows them.
- **Proposed change:** the real description and author, or remove both lines.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

## 5. Reviewed with no finding

- **`unwrap`/`expect`/`panic!`:** none outside tests in any product file (`clippy::unwrap_used`/`expect_used` deny them). `app.state::<Hive>()` (which panics when unmanaged) is reached only after `setup`'s `manage`. A second launch exits inside the single-instance plugin (`std::process::exit`, `platform_impl/macos.rs:39`) before any `RunEvent::Exit`.
- **Locks and `.await`:** no `std` guard lives across an `.await`. `read_file`, `bye_hosts`, `shutdown` and `check_update` drop theirs first. `reconnect` holds a Tokio mutex across its awaits on purpose.
- **Lock order:** it is the same everywhere: the local link, then `Remotes::hosts`, then a remote link. The paths that take more than one lock are `Link::follow` → `Remotes::sync` and `Hive::connect` → `Remotes::connect`. `Remotes::terminal` and `Remotes::at_risk` take the hosts lock first, holding no link. A remote link's pump never reaches `hosts`, since its `settings` are dropped by the allowlist.
- **Unbounded buffers:** the local link's write queue is unbounded by design (a trusted local service; a remote's is capped by `limits::Queue`). `app.log` grows within a launch, but its writers are one-off setup lines and per-message lines only for unreadable input. The bridge's stderr is read only after its stdout ends, but `hive bridge` writes nothing there while running: the daemon's stderr goes to `daemon.log` (`crates/hive/src/bridge.rs:179`), so the pipe cannot fill.
- **Hot paths:** terminal output takes one copy per frame (`burst`). The `unacked` sum over all terminals is computed for the local link too, though only a remote's is checked; that is 900 additions per round with 30 terminals. `Hive::terminal` scans the terminals by UI id on every keystroke. All three are negligible next to Tauri's channel delivery.
- **Tray and menu keys:** the UI sends the tray only when it changes (`src/tray.ts`, `sameTray`), the icon is redrawn only when the urgent state changes, and the menu's accelerators are recomputed per `settings` message (3 items).
- **Duplications already explained in the code:** `log::open` vs the service's `bridge::open_log`, and `fds.rs` vs `hive::fds`. Both say why: the app does not link the service.
- **Dead code:** every `pub` item of the product files is used outside tests, except `Hive::with_defaults`, the test seam for `defaults` (kept by design: inject, don't exclude).
- **`download.rs`, `log.rs`, `fds.rs`, `quote.rs`, `scheme.rs`, `menu.rs`, `tray.rs`:** small, one job each, bounded inputs.

## 6. For other areas

- **32.5 (security).** R32.3.5's two name sets (which characters a teammate's name may keep). R32.3.3's stamp in place of `cmp` (the integrity of `~/.hive/bin/hive`). R32.3.9's second option (dropping Tauri's `postMessage` fallback, 24.14). R32.3.4(c)'s warning against a generic request command. The local link's unbounded write queue (§5). Also: the local crates index reports `serde` 1.0.229, the version in `Cargo.lock`, as yanked (a scratch build refused it). `deny.toml` sets no `yanked` policy; worth a look with `cargo deny check advisories`.
- **32.2 (service: files).** `files` is resent whole, up to 3 MiB, on every change of the list. The app parses it each time (R32.3.6), and the webview parses it again. A diff or a smaller message would cut both.
- **32.4 (frontend).** `title_bar_action` is invoked per double click (R32.3.2). Every large message is also `JSON.parse`d by the page after Tauri's fetch.
- **The human.** `COVERAGE_EXCLUSIONS.md` still lists `src-tauri/src/macos.rs` as approved "pending". R32.3.1 asks whether `main.rs`'s exclusion should be narrowed back to its stated wording (move the logic) or widened.

*Done: `docs/review/app.md`, 12 findings (R32.3.1–12: 1 P1, 4 P2, 7 P3) for 32.7, nothing changed. No window was opened: startup was measured in parts. The bridge script's two `cmp`s cost 45–80 ms on every connect, 2–3× the bridge's own 26.5 ms to `welcome`. The IPC guard's class scan costs 11–13 ms on the main thread. The full cold start is left to 32.9, with 28.5 §6a's procedure plus an `xctrace` App Launch trace. The main structural issues are `main.rs`'s logic under its wiring-only exclusion, sync commands waiting on processes on the main thread, and `lib.rs` at 5 107 lines; a clean debug build of the app takes 36 s, an incremental one 3.4 s.*

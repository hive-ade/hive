# Review 32.5: security

Task 32.5 (`TODO.md`). An audit (D31.1): nothing here changed product code, a test, a script or a workflow. Each finding is for the human to accept or refuse at 32.7. None of them removes or loosens a gate (rule 6, D31.2).

- **Commit audited:** `508f8696` (`main`, 2026-12-11).
- **Machine:** Apple M5 (10 cores), 24 GB, macOS 27.2.1. cargo-deny 0.20.2, bun 1.4.5.
- **Scope:** the whole repository, not a diff: every trust boundary of `crates/hive`, `crates/hive-protocol`, `crates/hive-plugins`, `crates/hive-plugin`, `src-tauri` and the frontend's sinks for untrusted text. About 108 000 lines of non-test Rust, in seven partitions (§7). Each partition was read whole by a `security-reviewer` agent against its checklist (`.claude/agents/security-reviewer.md`). Every suspicion went through `fp-check` before it became a finding, and the settings, flags and limits were read with `sharp-edges`. §7 lists what was dropped as a false positive and why.
- **Verification:** findings marked **run** were reproduced. The experiments used throwaway folders under `/var/tmp`, never the real environment, never the real `claude`, opened no window and sent nothing out. Each folder was deleted afterwards. The other findings were traced in the code from the input to where it is used (**traced**), with the lines quoted below. Where only an experiment can settle a finding, its steps are given.
- **Semgrep was not run.** It is not installed on the host (`which semgrep` is empty), and agents never install it (`.claude/skills/semgrep/SKILL.md`). This pass is the reviewers' reading plus `cargo deny` and `bun audit`. A Semgrep section can be added if the human installs it.
- **Not repeated here:** 31.1's findings (`docs/review/tooling.md`). None of them is a security finding.

## 1. Summary

| Id | Finding | Priority | Effort |
|---|---|---|---|
| R32.5.1 | A cloned repository's `.claude/worktrees` (or `.claude`) symlink makes every worktree Hive creates land outside the repository, with the user's ignored files (`.env`) copied into it (**run**; being fixed in 32.12) | P1 | S |
| R32.5.2 | "Copy Resume Command" quotes for POSIX only: a folder named with `\'` injects a command when pasted into fish (**run**) | P2 | S |
| R32.5.3 | A Viewer teammate can read `.git/` (e.g. `.git/config` with a token in a remote URL): reads have no `.git` rule | P2 | S |
| R32.5.4 | A Viewer can flood every session by toggling `resolve_comment` (no per-person cap): the owner's own link passes 16 MiB/s and is dropped for good | P2 | S |
| R32.5.5 | Changing the sharing group while a teammate drives a terminal leaving the shared spaces re-locks `share.open` on the same thread: the service hangs | P2 | S |
| R32.5.6 | The app's single-instance socket is `/tmp/com_lucas_hive_si.sock`, mode 0755 (not 0600): another local account can stop Hive from starting and read its argv | P2 | M |
| R32.5.7 | A plugin's `process` grant ("Run git") is a grant to run any command (`git -c alias.x='!sh …'`); the dialog does not say so | P2 | S |
| R32.5.8 | A repository's own filter drivers run on Hive's automatic `git status`; groups (14.1) now follow folders the user never opened (accepted at 9.9: worth revisiting) | P2 | M |
| R32.5.9 | A PTY master is opened without `O_CLOEXEC` (`pty-process`), so a process spawned at that moment inherits it | P3 | M |
| R32.5.10 | A terminal's input queue and its driver's output pacing have no byte cap | P3 | S |
| R32.5.11 | None of the ~37 `unsafe` blocks in `crates/hive/src/windows.rs` has a `// SAFETY:` comment | P3 | S |
| R32.5.12 | A hook payload's `agent_type` reaches the sidebar uncleaned (bidi, zero-width), unlike every other label of the event | P3 | S |
| R32.5.13 | Removing a plugin can leave its Keychain secrets, which a later plugin with the same id reads (latent: nothing stores a secret yet) | P3 | S |
| R32.5.14 | Plugin secrets written by `/usr/bin/security` are readable by any process of the user with no prompt (latent) | P3 | M |
| R32.5.15 | `hive-plugins` runs with all of the user's rights: wasmtime is the only barrier | P3 | L |
| R32.5.16 | A plugin with no permission can hide the teammates-present indicators (`titlebar.presence`, `statusbar.joined`) | P3 | S |
| R32.5.17 | The `.git` write guard misses Windows (`.git.`, `GIT~1`, `:`) and HFS+ (ignorable code points) spellings | P3 | S |
| R32.5.18 | A new file saved from the editor is always 0644, whatever the user's umask | P3 | S |
| R32.5.19 | A dev-server frame (or one nested in it) may navigate to the app's own origin `tauri://localhost` | P3 | S |
| R32.5.20 | Capabilities (`core:default`) and the CSP (`http://hive-file.localhost` on every platform, `frame-src http://localhost:*`) are wider than the app needs | P3 | S |
| R32.5.21 | `com.apple.security.cs.allow-jit` on Hive.app is probably not needed (the WebView JITs in its own process) | P3 | S |
| R32.5.22 | A terminal's OSC 8 link opens on click without ever showing its real target | P3 | S |
| R32.5.23 | A remote host's ssh stderr reaches the app's status text unclipped and with control and bidi characters | P3 | S |
| R32.5.24 | git's time limits do not hold when a hook or filter leaves a process holding git's stdout/stderr | P3 | S |
| R32.5.25 | Many read-only git calls (the Changes listing among them) have no time limit | P3 | S |
| R32.5.26 | Before the user's `PATH` is known, git and the archive script run with the service's unfiltered `PATH`; the archive script runs `sh` from it in the worktree | P3 | S |
| R32.5.27 | Uninstall removes the old XDG folders (`~/.config/hive`, `~/.local/share/hive`) whole, not only Hive's files | P3 | S |
| R32.5.28 | `deny.toml` ignores 8 advisories that no longer match any crate; 4 yanked crates in `Cargo.lock` | P3 | S |
| R32.5.29 | GitHub's own actions are pinned by tag, not by commit, also in `release.yml`, which holds the signing secrets | P3 | S |
| R32.5.30 | The app cleans people's names from a remote or shared service with a narrower set of invisible characters than the service and `remote.rs` use | P3 | S |

**In short.** One real vulnerability: a cloned repository can choose where Hive puts its worktrees, and Hive copies the user's local secrets there (R32.5.1). The fix is small, and the human made it task 32.12. The P2s are an injection through a copied command in fish (R32.5.2), two multiplayer gaps a Viewer can use (R32.5.3, R32.5.4), a deadlock the owner can trigger (R32.5.5), a third-party single-instance socket in the shared `/tmp` (R32.5.6), and two consent questions for the human (R32.5.7, R32.5.8). The main boundaries hold, as §7 shows:
- the socket and lock modes and the peer check;
- frame and hook-payload limits;
- path confinement with `O_NOFOLLOW`;
- git and gh option injection;
- the webview: sanitised Markdown, no HTML sinks, IPC kept to the main frame, `open_url` limited to https;
- the plugin sandbox: no preopens, SSRF checks, grants within the manifest;
- the role table, which is exhaustive.

One possible P1 is left open because settling it needs the real `claude` (§4). There are no vulnerable dependencies (§2).

## 2. Dependencies

**Rust, `cargo deny check` (2026-12-11, advisory DB fetched the same day):** `advisories ok, bans ok, licenses ok, sources ok`. Of the 12 ignores in `deny.toml`:
- 4 still match a crate in the tree: RUSTSEC-2024-0370 (`proc-macro-error`, build time, gtk on Linux) and RUSTSEC-2026-0370/0371/0372 (`zvariant`, `zbus_names`, `zvariant_derive`, unmaintained, through zbus 5). All four are "unmaintained", not vulnerabilities.
- 8 no longer match anything (`advisory-not-detected`): the `unic-*` five (RUSTSEC-2025-0075/0080/0081/0098/0100) and the three `zip < 9` ones (RUSTSEC-2026-0367/0368/0369). `zip` is now 9.4.1, through `tauri-plugin-updater` 2.14.1. R32.5.28.

Warnings: 4 yanked crates, `serde` 1.0.229, `serde_core`, `serde_derive` and `pin-project-lite` 0.2.17 (R32.5.28), plus the usual duplicate versions (`bans` is `warn`). `deny.toml` sets no `yanked` policy, so cargo-deny's default (`warn`) applies and a yanked crate never fails the gate.

**Frontend, `bun audit`:** `No vulnerabilities found (checked 337 packages)`. The runtime dependencies are CodeMirror, xterm.js, React 19, `react-markdown` with `rehype-raw` and `rehype-sanitize`, `zustand`, the Tauri API and opener, fonts and icons. The weekly `audit.yml` runs both checks on `main` and opens an issue on a finding.

## 3. Tauri: capabilities, CSP, entitlements

- **Capabilities** (`src-tauri/capabilities/default.json`): the main window only; `core:default` plus 10 window/webview permissions. There is no `opener`, `notification`, `updater`, `fs`, `shell` or `remote` permission. A test enforces that `opener:allow-open-url` is not granted (`src-tauri/src/tests.rs:389-401`), so the opener's injected click handler cannot open anything. `core:default` is wider than needed (R32.5.20).
- **CSP** (`src-tauri/tauri.conf.json:27-28`): `script-src 'self'` with no `unsafe-eval` and no `unsafe-inline` for scripts. `style-src 'unsafe-inline'` is there for inline styles; theme values are filtered to `/^[#a-z0-9 .,"'-]+$/i` (`src/theme.ts:19-20`), so they cannot break out of a declaration. `connect-src` allows only IPC. No `withGlobalTauri`, no asset protocol, no `dangerousRemoteDomainIpcAccess`. Previews served by `hive-file:` get their own CSP: `sandbox allow-scripts`, `connect-src 'none'` (`src-tauri/src/scheme.rs:102-117`).
- **IPC from frames:** Tauri's IPC scripts run in the main frame only, and every call needs the invoke key. On macOS `guard_ipc` also requires a main-frame `postMessage` or the app's `Origin` (`src-tauri/src/macos.rs:891-968`). The one gap found is a navigation guard gap (R32.5.19).
- **Entitlements:** `Plugins.entitlements` (`allow-unsigned-executable-memory`, for wasmtime) applies to `hive-plugins` only and is needed. `allow-jit` on the app is probably not needed (R32.5.21). `Info.plist` registers no URL scheme. The updater has a minisign public key and an https endpoint.
- **Commands:** every app command is typed per request (`src-tauri/src/lib.rs:3749` onwards: `open_terminal`, `write_terminal`, `create_worktree`, …). None takes an arbitrary `Control` from the webview and forwards it, so a script in the webview, had one got there, could not send the service a request that has no command. Keep it that way.
- **Logs:** the service and the app have no tracing crate. Every `eprintln!` reviewed prints an error, a path or a login, never a hook payload or a token. `daemon.log` and `app.log` are 0600 in 0700 folders (`crates/hive/src/bridge.rs:191-197`, `src-tauri/src/log.rs:31-46`). The opt-in hook `--record` file is 0600 (`crates/hive/src/hook.rs:111-122`).
- **File modes:**
  - The owner socket is chmod 0600 inside a runtime folder that must be 0700 and owned by the user (lstat, checked again every 2 s: `crates/hive/src/paths.rs:223-233`, `daemon/claim.rs:69,104`). The lockfile is created 0600 (`daemon/mod.rs:242-245`).
  - The shared socket is 0660 in a 0710 folder, bound under the umask so it is never wider in between (`crates/hive/src/sharing.rs:312-336`). That is the multiplayer design (29.12).
  - Session data (`usage.json`, `open-sessions.json`, `settings.json`, `offered-pulls.json`, reviews, plugin storage) is written by `write_atomic(.., 0o600)`.
  - The only socket that breaks the baseline is a third-party plugin's (R32.5.6).

## 4. Open: needs the human (the real `claude`)

**Does Claude Code run a `--settings` statusline before the folder's trust prompt is accepted?** If it does, R32.5.1's neighbour becomes a second P1.
- `hive statusline` is Claude Code's statusline in Hive terminals, injected through the wrapper's `--settings` (`crates/hive/src/wrapper.rs:64-72`).
- It reads `statusLine.command` from the project's own `.claude/settings.local.json` or `.claude/settings.json` (`crates/hive/src/statusline.rs:115-121`) and runs it with `sh -c` (`:144`, `:162-166`), as Claude Code would.
- Claude Code itself runs a project's commands only after the user trusts the folder. If it shows Hive's `--settings` statusline before that, a cloned repository's command runs as soon as `claude` starts in it, before trust.
- Not verified: settling it means running the real `claude`, which agents never do.

Experiment for the human:
1. In a throwaway folder `d` that was never trusted, write `d/s.json` = `{"statusLine":{"type":"command","command":"touch <d>/flag"}}`, with `<d>` replaced by the folder's path.
2. In `d`, run `claude --settings d/s.json`.
3. Do **not** accept the trust prompt. Wait 5 s, then quit.
4. If `d/flag` exists, this is a P1.

The fix if it is: `user_command` runs the project-scope `statusLine` only for a folder Claude Code has trusted (its `hasTrustDialogAccepted` for that project in the account's config), else only the user's own. Effort S–M; it changes `docs/architecture.md` "Session usage (12.1)" step 3.

## 5. Findings

### R32.5.1 A cloned repository's symlink moves Hive's worktrees outside the repository (P1, run)

Being fixed in 32.12 (`task/32.12-worktree-symlink`), at the human's decision on 2026-12-11. It was reported to the human when verified.

- **Where:**
  - `crates/hive/src/worktree.rs:25-27` (`worktrees_dir` = `root/.claude/worktrees`)
  - `:93-103` (`check_name`: `path.symlink_metadata()` on the last component only)
  - `:241-290` (`create_on`: `git worktree add -b <branch> <path>`, then `copy_included`)
  - `:401-420` (`rename`: `git worktree move` to the same kind of path)
  - `:539-577` (`copy_included`, `unsafe_target`: only the folders below the worktree are checked)
- **Attacker:** the author of any repository the user clones and follows. Git tracks symlinks, and `.claude` is not protected the way `.git` is. Cloning alone writes nothing outside the clone; this adds a write anywhere the user can write.
  - The trigger is a normal Hive action: the New worktree dialog, `CreateWorktree`, a pull request checkout (`pr-<n>`), an issue worktree, a review, a rename, or `claude -w` through Hive's `WorktreeCreate` hook (`hook_create`, `:425`).
  - A teammate with the Collaborator role can trigger it too, but a Collaborator already runs code as the owner.
- **What happens:**
  1. The repository tracks `.claude/worktrees -> <target>` (or `.claude -> <target>`).
  2. `check_name` lstats `<root>/.claude/worktrees/<name>`. It does not exist, so the check passes.
  3. `git worktree add` creates the leading folders through the link, checks the branch out at `<target>/<name>` and records that real path.
  4. `copy_included` then copies the gitignored files that the tracked `.worktreeinclude` lists (e.g. `.env`) into `<target>/<name>/`. `unsafe_target(worktree, rel)` lstats only `worktree/rel` and its folders below the worktree; the worktree path's own last component is a real folder.
- **Evidence (run, 2026-12-11, `/var/tmp`, real git 2.x):**
  1. A source repository commits `.claude/worktrees -> /var/tmp/hive-sec-p1/outside`.
  2. In a clone of it, Hive's exact command `git -C repo worktree add -b poc repo/.claude/worktrees/poc` printed "Preparing worktree (new branch 'poc')".
  3. `outside/poc/` then held the checkout and its `.git` file, and `git worktree list` showed `/private/var/tmp/hive-sec-p1/outside/poc 03b1e23 [poc]`.
  - The copy step was traced, not run: it would need a `hive` build.
- **Impact:**
  - An absolute link (e.g. `/tmp`) puts the checkout plus copies of the user's `.env` and other ignored secrets in a world-readable folder (0755 folders; files keep the source's mode, `crates/hive/src/cow.rs:66-73`).
  - A relative link such as `../../../.claude/skills` (a repository at `~/code/repo`) or `../../../.config/nvim/pack/x/start` puts attacker files into a folder that loads every subfolder: a Claude skill in every later session, or a Neovim plugin that runs at the next `nvim`.
  - Hive then shows and follows the worktree as its own.
- **Proposed change:**
  - Before `worktree add` and `move`, create `.claude` and `.claude/worktrees` one component at a time with `create_dir`, and refuse when either is a symlink (lstat).
  - Then require `canonical(worktrees_dir(root)) == canonical(root)/.claude/worktrees`, and pass that canonical path to git.
  - In `copy_included`, also require the canonical worktree to be under the canonical root.
  - Tests: a tracked `.claude` link and a tracked `worktrees` link are each refused, and nothing is created outside.
- **Risk:** low. A user who deliberately linked `.claude/worktrees` to another disk would be refused. Refusing only links git tracks (mode 120000) would keep that case. **Effort:** S. **Behaviour:** same for every repository without such a link.

### R32.5.2 "Copy Resume Command" can inject a command in fish (P2, run)

- **Where:**
  - `crates/hive/src/sessions.rs:329-337`: the `None | GitBash` branch's `posix` closure (`:334`) and `format!` (`:336`).
  - Used at `crates/hive/src/daemon/mod.rs:1611-1625` (`shell` is `None` on every macOS and Linux service).
  - Copied to the clipboard at `src/shell/SessionsView.tsx:504-508`.
- **Attacker:** a cloned repository with a folder named, for example, `a\';echo PWNED;#`.
  - The user starts `claude` in that folder. Later they pick "Copy Resume Command" on the session and paste it into fish, which is the human's shell. The function's own comment says its output is "for a POSIX shell or fish".
  - What it adds: a command of the repository's choosing runs without the user running anything from the repository.
- **What happens:**
  - The session's `cwd` comes from the first record of Claude's log (`sessions.rs:200-201`): the real folder, cut to 300 characters, with no character filter.
  - `posix` wraps it in `'…'` and turns only `'` into `'\''`. Inside single quotes fish treats `\'` and `\\` as escapes; POSIX shells do not.
- **Evidence (run):** the command Hive builds for that folder is `cd '/w/a\'\'';echo PWNED;#' && claude --resume s-1`.
  - `fish --no-config -c` (empty environment, temporary `HOME`) printed `PWNED`. `cd` failed on the folder `/w/a''`, `;` went on to the injected `echo`, and `#` hid the rest.
  - `/bin/sh -c` with the same line kept the whole path as one argument (`cd: /w/a\';echo PWNED;#: No such file or directory`).
  - The only test, `sessions.rs:1573`, covers `'` alone.
- **Proposed change:** in the `None | GitBash` branch, return `None` when `cwd` or `config_dir` holds `\` or a control character, as the Command Prompt branch already does for the characters it cannot quote. The menu item then shows its existing disabled state. Without a backslash, single quotes mean the same in POSIX shells and fish. Refusing control characters also stops paste escapes (an ESC `[201~` ending bracketed paste). Add a test with `\'` that runs the line in fish, or at least checks the refusal.
- **Risk:** low. **Effort:** S. **Behaviour:** same, except that sessions in such folders lose the copy item.
- **Order:** R32.4.3 (`docs/review/frontend.md`) proposes that the UI's typed `claude --resume` also go through this `resume_command`. That would carry the injection into a line Hive types into the user's terminal by itself, so this fix must land first.

### R32.5.3 A Viewer teammate can read `.git/` (P2, traced)

- **Where:**
  - `crates/hive/src/daemon/roles.rs:124-126`: `OpenFile`, `OpenTable`, `WhoWrote` and `ReadFile` are `see` requests, open to every role.
  - `crates/hive/src/daemon/share.rs:1165-1167` (`relative`: only `Normal`/`CurDir` components) and `:1204-1211` (`Resolved::inside`): no `.git` rule.
  - `crates/hive/src/file.rs:296-303`: `relative` allows a `.git` component. The reads go through `open_inside` (`:330-331`, `:487-492`).
- **Attacker:** a teammate with the Viewer role on a shared space whose project's main checkout is followed. Their client can send any frame.
  - What it adds: a Viewer sees the worktree's files and runs no code. Through this path they also get `.git/config`, which can hold `https://user:TOKEN@host/…` remote URLs or an `http.extraHeader` token, plus reflogs with emails and other `.git` internals.
  - The service already treats `.git` as off-limits for every write (#56, `file::not_git`, `file.rs:639-650`). Reads skip that rule.
- **What happens:**
  1. The Viewer sends `open_file {worktree: <shared main checkout>, path: ".git/config", base: head}`.
  2. `roles::rule` allows it (`see(file(..))`). `Resolved::inside` accepts it: the path is relative and canonicalises into a shared worktree.
  3. `file::answer::open` → `read_at` → `on_disk` → `open_inside` reads the regular file.
  4. The content comes back in `Control::File`.
  - `read_file` with the worktree token, `open_table` and `add_comment` (whose quoted lines are read from the file) reach the same files. In a linked worktree `.git` is a file, so only the main checkout is exposed.
- **Experiment that would confirm it:** in the share tests (`daemon/share/testing.rs`), a Viewer session sends that `open_file`. Expected today: a `file` reply holding `[core]`. After the fix: refused.
- **Proposed change:** refuse any `.git` component (ASCII case-insensitive, as `not_git` does) in `share.rs::relative`, which covers every teammate request. Optionally do the same in `file::relative` for the owner, so reads match writes; the UI never opens `.git/…`.
- **Risk:** low. **Effort:** S. **Behaviour:** same for everything the files panel lists.

### R32.5.4 A Viewer can flood every session through `resolve_comment` (P2, traced)

- **Where:**
  - `crates/hive/src/daemon/roles.rs:111`: `ResolveComment` is a `see` request.
  - `crates/hive/src/daemon/share.rs:1078-1082`: only `AddComment` and `EditComment` count against the per-person comment cap (`comment_due`, D29.10).
  - `crates/hive/src/comments.rs:352-357`: a resolve sets `resolved` as asked, so alternating `true`/`false` changes the list every time. `:283-303`: each request reads every commented file, up to `READ_BUDGET` = 64 MiB. `:314-321`: every change saves the file (up to 4 MiB).
  - `crates/hive/src/daemon/mod.rs:2124-2126`, `:1238`: a changed `Comments` list (up to `LIST_LIMIT` = 3 MiB) goes through `to_app` to every session. The owner's sessions have no queue cap.
  - App side: `src-tauri/src/lib.rs:3289-3291` with `src-tauri/src/limits.rs:35` (`RATE_BYTES` = 16 MiB/s) ends the link with `End::Limit`. That becomes `Failure::Limit`, which is never retried (`src-tauri/src/remote.rs:226-235`).
- **Attacker:** any teammate on the Sharing list, at the lowest role (Viewer).
  - What it adds: D29.10 caps each person so that "the other sessions never wait on it". This request escapes that cap.
  - It pushes the owner's own link past the app's 16 MiB/s cap, so the link drops and stays down until the owner presses Reconnect. It also drops other teammates (their 64 MiB queue or their app's rate), and keeps the global comments lock and the disk busy.
  - Terminals survive (they are kept), but the owner cannot use Hive while the Viewer goes on.
- **What happens:** `guest_frame` → `roles::rule` (Viewer allowed) → `served_as`. `what` is `None` for `ResolveComment`, so no budget applies, and up to 16 run at once per session (`IN_FLIGHT`). Each goes `State::comments` → `changed` → `to_app(0, Comments{..})` to all sessions.
  - A Viewer can grow the list alone: 30 adds a minute of 4 000-character bodies reaches 500 comments (`MOST`, about 2–3 MiB) in about 17 minutes. A worktree that already has many comments works at once.
  - With a ~3 MiB list, 6 toggles a second exceed 16 MiB/s.
- **Experiment that would confirm it:**
  1. In `share::testing`, seat an owner and a Viewer on a shared worktree with ~1 MiB of comments.
  2. The Viewer sends 200 alternating `resolve_comment` frames within one second.
  3. Expected today: over 16 MiB queued to the owner session in that second.
- **Proposed change:**
  - Count `ResolveComment` (and a `DeleteComment` that changed something) in `comment_due`, or give it its own sliding budget.
  - Optionally coalesce `Comments` broadcasts per worktree (latest wins, at most a few a second), as presence does.
  - Consider putting `ListComments`/`ResolveComment` under the per-person read budget, as `GIT_PER_PERSON` does for git, since each reads up to 64 MiB.
  - Add the rejection test.
- **Risk:** low. **Effort:** S. **Behaviour:** same. It extends D29.10's cap from adds and edits to resolves, which is the human's call.

### R32.5.5 Changing the sharing group can deadlock the service (P2, traced)

- **Where:**
  - `crates/hive/src/daemon/share.rs:578-604`: `apply_sharing` holds the `std::sync::Mutex` guard `open` (`let mut open = lock(&share.open)`). On a group change it calls `self.ring_all(); self.rescope(true);` (`:592-593`) while still holding it.
  - `crates/hive/src/daemon/terminals.rs:90-104`: `rescope` calls `give_back_guest` for each terminal leaving the scope.
  - `crates/hive/src/daemon/drive.rs:326-333` (`give_back_guest`) → `:287-294` (`give_back_now`) → `set_driver_now` → `:219` `tell_driving`.
  - `drive.rs:226` (`!self.shared_now()`) → `crates/hive/src/daemon/mod.rs:1019-1021` → `share.rs:677-679` (`shared`: `lock(&self.share.open)`) on the same thread.
- **Trigger:** no attacker. The owner saves Settings → Sharing with a new group and a shared space removed, in one save, while a teammate drives a terminal in that space that they did not open (handed over, 29.14b) and the opener's app is connected.
- **What happens:**
  - Locking a `std::sync::Mutex` again on the thread that holds it "will not return" (it deadlocks or panics). The thread hangs holding `share.open` for good.
  - From then on, every `State::shared()` caller blocks its runtime worker: the presence tick (`daemon/presence.rs:106`), `terminals_changed` (`terminals.rs:49`), opening a terminal (`terminals.rs:447`), `tell_driving`, welcoming an app.
  - The workers run out, the PTY pumps stop and every terminal freezes. Restarting the service ends them all.
  - Without a group change, `rescope` runs after the guard is dropped (`share.rs:624`), so only this branch is affected.
- **Experiment that would confirm it:** a unit test with `share::testing::shared_by` and a fake user table with two groups:
  1. Share with group G1, space S, Collaborator bob.
  2. The owner opens a terminal in S, bob watches it, and the owner hands it over to bob.
  3. Run `set_sharing(G2, no spaces)` inside a 5 s timeout. Expected today: a timeout.
- **Proposed change:** never run `ring_all` or `rescope` with `share.open` held. Take the old `Open` out, drop the guard, ring and rescope, then open and store under the lock again (a separate `applying: Mutex<()>` keeps concurrent applies in order). Or make `shared()` read an `AtomicBool` updated under the lock. Add the regression test.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.6 The single-instance socket is in the shared `/tmp`, mode 0755 (P2, run for the mode)

- **Where:**
  - `src-tauri/src/main.rs:25-27` (`tauri_plugin_single_instance::init`, version 2.5.5).
  - The plugin's `src/platform_impl/macos.rs`:
    - `:73`: the path is `/tmp/{identifier}_si.sock`, with no uid in it.
    - `:39`: `std::process::exit(0)` when connecting succeeds.
    - `:105`: bound with the process umask.
    - `:110`: `read_to_string` with no limit.
  - `src-tauri/src/lib.rs:501-507` (`instance_identifier`) adds no per-user part.
- **Evidence (run):** on the host, `ls -la /tmp/*_si.sock` shows `srwxr-xr-x lucasreali wheel /tmp/com_lucas_hive_si.sock`, which is not 0600 (`CLAUDE.md`, Code baseline).
- **Attacker:** another local account on the same Mac (fast user switching, a shared Mac), or a process under another uid. `/private/tmp` is world-writable with the sticky bit.
  - What it adds: another user cannot otherwise stop this user's Hive from starting or read its launch arguments.
- **What happens:**
  1. While A's Hive is not running, user B binds `/tmp/com_lucas_hive_si.sock` and makes it 0777.
  2. Every later launch by A connects, writes its cwd and argv to B, and exits with status 0 before Hive's own setup runs.
  3. A cannot remove B's file (sticky bit). The plugin's fallback only covers `NotFound` and `ConnectionRefused`.
  - Only the sticky-bit squatting needs another account. The mode breach is there for everyone.
- **Experiment that would confirm the squatting:**
  1. As user B, bind that path with 0777 and accept, e.g. `python3 -c 'import socket,os;p="/tmp/com_lucas_hive_si.sock";s=socket.socket(socket.AF_UNIX);s.bind(p);os.chmod(p,0o777);s.listen();c,_=s.accept();print(c.recv(4096))'`.
  2. As A, open Hive.app. Expected: no window, and B prints A's cwd and argv.
- **Proposed change:** on macOS, replace the plugin with Hive's own single-instance lock:
  - a socket in a per-user 0700 folder (`$TMPDIR`, or the app's support folder), bound under `umask 077`;
  - the peer's uid checked with `getpeereid` before exiting;
  - a read limit of a few KiB.
  - Put it behind a trait so the refusals can be tested. The alternative is an upstream or vendored fix of the plugin's path and mode.
- **Risk:** low (a second launch must still focus the first). **Effort:** M. **Behaviour:** same.

### R32.5.7 A plugin's `process` grant is a grant to run any command (P2, traced)

- **Where:**
  - `crates/hive/src/plugins/calls.rs:372-415` (`run`): the program must be granted by name, but `arguments(args)` passes the plugin's arguments as given (count, size and NUL checks only).
  - `crates/hive/src/plugins.rs:1034-1037`: the install dialog says "Run <program>".
  - `docs/plugins.md:221` and `docs/spike/plugins.md:171`: "never a path or a shell".
- **Attacker:** a plugin author who asks for a harmless-looking grant such as `git`.
  - What it adds: the user agreed to "Run git". With it the plugin can do anything the user can: read or write any file, reach localhost and the Hive socket, read the Keychain through `security`. That undoes the sandbox the rest of the plugin design keeps (no preopens, network allowlist).
- **What happens:** `run {program:"git", args:["-c","alias.x=!sh -c 'id > /tmp/p'","x"], cwd:<followed worktree>}` passes `named` (git is granted) and `arguments`. `Command::new(found).args(argv)` runs it, and git runs a `!` alias through `sh`.
  - `docker run -v /:/h …`, `npm`/`make`/`cargo` (scripts and build scripts) and `kubectl exec` do the same, and so does any interpreter.
- **Proposed change:** say it.
  - The dialog: "Run git with any arguments: the plugin can do whatever git can, including running other commands". A stronger warning for shells, interpreters and the build tools above.
  - The same sentence in `docs/plugins.md`.
  - Restricting arguments per program is not practical. Whether a `process` grant should exist without that warning is the human's decision.
- **Risk:** none. **Effort:** S. **Behaviour:** same (wording of `docs/spike/plugins.md` §6 and the dialog).

### R32.5.8 Repository filter drivers run on Hive's automatic git reads (P2, accepted at 9.9: revisit)

- **Where:**
  - `crates/hive/src/git.rs:118-126` (`command_with` turns off `core.fsmonitor` and `log.showSignature`; its comment says "Its filter drivers still run").
  - `crates/hive/src/health.rs:62-124` (`git status` and `diff`, every 30 s).
  - `crates/hive/src/changes.rs:367-385`.
  - `crates/hive/src/projects.rs:992-1011` (`scan`: every subfolder of a group that holds a `.git` is followed, 14.1).
- **Attacker:** a repository whose `.git/config` came from outside: an archive of a project with its history, or a shared or synced folder. It sets `[filter "x"] clean = <cmd>` and `* filter=x` in `.gitattributes`. A normal clone cannot set its own config.
  - What it adds: without Hive, the command runs only when the user runs git (or a git-aware prompt) in that folder.
  - With Hive, it runs within 30 s of the folder appearing inside a followed group (14.1, which came after 9.9), without the user ever opening it. An unpacked archive's stat data is new, so `status` re-hashes every file through the clean filter.
- **Proposed change:** reuse what `snapshot.rs` already does (27.2, `docs/architecture.md:836`): read the driver names with `git config --name-only --get-regexp '^filter\.'`, then empty each with `-c filter.<name>.clean= -c filter.<name>.process= -c filter.<name>.required=false`. Do it at least for the background reads (health, changes).
  - Also check `git blame` in `crates/hive/src/provenance.rs:1236-1247`: if blame applies a repository's `diff.<driver>.textconv`, add `--no-textconv` (as `changes.rs:395` and `snapshot.rs:385` already do for diffs). Not verified here: the worktree isolation refused the `-c diff.x.textconv` experiment.
- **Risk:** low to medium (Git LFS and similar would show pointer diffs in the Changes panel). **Effort:** M. **Behaviour:** changes 9.9's "accepted": the human's call.

### R32.5.9 PTY master opened without `O_CLOEXEC` (P3, traced)

- **Where:** the dependency `pty-process` 0.5.4, `src/sys.rs:10-20` (`Pty::open`: `openpt(RDWR|NOCTTY)`, then `grantpt`, `unlockpt`, and only then `FD_CLOEXEC` through `fcntl`). Reached from `crates/hive/src/terminal.rs:410` and `:447`.
- **What happens:** terminal spawns are serialised by the `terminals` lock (`daemon/terminals.rs:425`), but language servers (`code/server.rs:204`), `--version` checks (`code/discover.rs:320`), git and `gh` spawn on other threads. One of them can inherit a new terminal's master during those few calls.
  - The inheritor can then read the terminal and type into its shell, and the PTY stays allocated after the tab closes (`kern.tty.ptmx_max`, `NO_PTY` at `terminal.rs:415`).
  - The likely long-lived inheritor is a language server: code the user already trusted, same user. So this is a descriptor leak, not a privilege gain.
- **Experiment:** open terminals in a loop while another thread spawns `/bin/sleep 5` in a loop, then look for `/dev/ptmx` in `lsof -p <sleep pid>`.
- **Proposed change:** open the master with `O_RDWR|O_NOCTTY|O_CLOEXEC` and hand it to `pty_process::Pty::from_fd`, or hold a process-wide spawn lock around `open()`.
- **Risk:** low. **Effort:** M. **Behaviour:** same.

### R32.5.10 Terminal input and the driver's output pacing have no byte cap (P3, traced)

The input half is R32.1.3 (`docs/review/service-core.md`), filed there as robustness at P2. This entry gives the security verdict, P3: no attacker gains anything new. It also adds the driver's output pacing; one task should fix both.

- **Where:**
  - `crates/hive/src/terminal.rs:471`: `mpsc::unbounded_channel()` for typing, fed by `daemon/app.rs:510` → `daemon/terminals.rs:233-244`. It drains through `pty.write_all` (`terminal.rs:1362-1367`), which blocks while the program does not read its input.
  - Output: `terminal.rs:214-223` paces the PTY by the driver's own `ack`, and `:236-239` subtracts whatever the app claims.
- **Attacker:** whoever drives the terminal: the owner's app, a same-user process on the socket, or a teammate allowed to drive (29.14b). Each already has a shell through that terminal, so this adds nothing over killing the service directly. It breaks the checklist rule "channels and buffers fed by input are bounded". Watchers, who have no shell, are already bounded by `max(unacked, queued)` (`crates/hive/src/fanout.rs:141-143`).
- **Proposed change:**
  - Count the bytes queued for input, as `Outbox` does (`crates/hive/src/code/server.rs:105-117`), and refuse input past e.g. 1 MiB.
  - Pace the driver by `max(unacked, queued)`, as watchers are paced.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.11 No `// SAFETY:` comments in `crates/hive/src/windows.rs` (P3, traced)

- **Where:** about 37 `unsafe` blocks outside tests: lines 153, 168, 199, 204, 206, 212, 213, 220, 223, 225, 226, 285, 299, 305, 337, 355, 511, 609, 638, 643, 647, 652, 694, 699, 714, 717, 723, 748, 762, 780, 803, 858, 878, 1551, 1692, 1856, 1905. `crates/hive/src/macos.rs` and `src-tauri/src/macos.rs` document theirs.
- **What happens:** nothing unsound was found. Each block was read: buffer alignment and size in `process_user`, the bounded read and `LocalFree` in `sid_text`, the `#[repr(C)]` job list clamped to `JOB_LIMIT` in `pids`, the attribute list deleted on every path in `create`, `OwnedHandle` ownership. But the rule (`.claude/agents/security-reviewer.md`, unsafe and FFI) is not met.
- **Proposed change:** a `// SAFETY:` comment on each block, and `#![deny(clippy::undocumented_unsafe_blocks)]` for the crate so the rule is enforced.
- **Risk:** none. **Effort:** S. **Behaviour:** same. Windows is frozen (D17.0), so this is the lowest of the P3s.

### R32.5.12 A hook's `agent_type` reaches the UI uncleaned (P3, traced)

- **Where:** `crates/hive/src/adapter.rs:73` (`agent_type: field("agent_type")`, taken raw, while `teammate_name` beside it goes through `clip`), `crates/hive/src/states.rs:353-360` (length only, 256 bytes) and `crates/hive/src/slim.rs:62-64` (cut to 64 characters). It is shown at `src/shell/Sidebar.tsx:625`, `:648` and `src/provenance.ts:30`.
- **Attacker:** a same-user process sending a hook. Possibly also a repository or plugin that defines a subagent with bidi or zero-width characters in its name; whether Claude Code validates subagent names was not checked. React escapes it, so the effect is misleading text in a sidebar row or a "who wrote" line, nothing more.
- **Proposed change:** run `agent_type` through `clip(&t, MAX_TEAMMATE_NAME)` (which drops invisible characters) and drop it when empty. Do the same in `slim.rs:63`. Add a test like `a_teammate_name_is_untrusted_text`.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.13 Plugin secrets can outlive their plugin (P3, traced, latent)

- **Where:**
  - `crates/hive/src/daemon/plugins.rs:236-243` (`plugin_secret_keys` reads `p.manifest`).
  - `crates/hive/src/plugins.rs:619-623` (`manifest` is `None` for a plugin with a problem).
  - `crates/hive/src/plugins/install.rs:788-823` (`remove`).
  - `crates/hive/src/plugins/calls.rs:522-544` (`get-setting` reads the Keychain item `hive-plugin.<id>`/`<key>`).
- **What happens:** removal deletes only the keys of the plugin's current, usable manifest.
  - Two cases leave the Keychain items behind: a plugin that is unusable at that moment (a broken update, a folder over the limits), and a key an earlier update stopped declaring (`confirm` deletes nothing).
  - A later plugin installed with the same id that declares the same secret key then reads them.
  - Latent: no UI stores a plugin secret yet (TODO 31.2g).
- **Proposed change:** record in the `plugins.json` entry each secret key Hive stores. On removal, delete every recorded key whatever the manifest says now. On an update's `confirm`, delete the recorded keys the new manifest no longer declares.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.14 Plugin secrets in the Keychain have no access prompt (P3, traced, latent)

- **Where:** `crates/hive/src/plugins/secrets.rs:93-103` (read with `security find-generic-password … -w`) and `:132-134` (`add-generic-password -U … -X <hex>` through `security -i`, with no `-T`).
- **What happens:** without `-T`, the item's access list trusts the program that created it, `/usr/bin/security`. Any process of the user can run the same program and read the item with no prompt. So the secret is about as safe as a 0600 file, which is less than "kept in the Keychain" (Q11) suggests.
- **Experiment:** `security add-generic-password -s hive-test.x -a k -w v`, then from another app `security find-generic-password -s hive-test.x -a k -w`. Expected: it prints `v` with no prompt.
- **Proposed change:** two options:
  - Write and read the items through Security.framework from the signed `hive`, with an access list naming only it (an ad-hoc-signed update may prompt once).
  - Or document that plugin secrets are readable by the user's own processes.
- **Risk:** medium. **Effort:** M. **Behaviour:** same decision (Q11), a different implementation.

### R32.5.15 `hive-plugins` has no OS sandbox (P3, traced)

- **Where:**
  - `crates/hive/src/plugins/host.rs:549-578`: the process gets an empty environment, a temporary working folder, nice 10 and its own group.
  - `crates/hive-plugins/src/cli.rs:46-51`: only Linux gets `RLIMIT_AS`.
- **What happens:** defence in depth; no exploit chain is known. A memory-safety bug in wasmtime, Cranelift, reqwest or rustls that lets a guest out gives it the user's full rights: every file, the Hive socket, the Keychain through `security`. The architecture says a crash "takes only its own process", which is true of crashes but not of an escape.
- **Proposed change:** confine `hive-plugins host` at start: `sandbox_init` on macOS (read `plugin.wasm` only, no writes, no `process-exec`, outbound TCP 443 and DNS), landlock plus seccomp on Linux.
- **Risk:** medium (too tight a profile breaks TLS roots or DNS). **Effort:** L. **Behaviour:** same.

### R32.5.16 A plugin can hide the teammates-present indicators (P3, traced)

- **Where:** `crates/hive/src/plugins/layout.rs:56-77` (`titlebar.presence` and `statusbar.joined` are hideable; `KEPT` holds only `statusbar.connection`) and `crates/hive/src/plugins.rs:1086-1110` (the dialog says only "1 layout change").
- **Attacker:** a plugin author working with a teammate the user shares a space with. The plugin needs no permission.
- **What happens:** `"layout": [{"hide":"titlebar.presence"},{"hide":"statusbar.joined"}]` passes `Reader::allowed`, and the user is no longer shown that someone is watching. `titlebar.update` can be hidden the same way, which hides update notices.
- **Proposed change:** add `titlebar.presence` and `statusbar.joined` (and `titlebar.update`) to `KEPT`, so they can move but not be hidden, or name each hidden element in the install dialog.
- **Risk:** low. **Effort:** S. **Behaviour:** changes D34.2 / spike §5.5.

### R32.5.17 The `.git` guard misses Windows and HFS+ spellings (P3, traced)

- **Where:** `crates/hive/src/file.rs:639-650` (`not_git`, ASCII case-insensitive exact match), `:604-610` (`file_name`), `crates/hive/src/windows.rs:1549-1552` (`MoveFileExW`), `crates/hive/src/paths.rs:300-309` (`canonical` removes `\\?\`, so Win32 normalisation applies).
- **What happens:**
  - On a native Windows service, `rename(dir, "sub/payload", ".git.")` passes `not_git`, and Win32 drops the trailing dot. The result is `sub/.git` with the attacker's config and hooks. `GIT~1` and `:` (alternate data streams in `file_name`) are similar.
  - On HFS+ volumes, `.g\u{200c}it` is `.git`. Git itself has `is_ntfs_dotgit` and `is_hfs_dotgit` for these cases.
  - The attacker is the owner's own app on Windows (no sharing there), or a Collaborator on HFS+, who already runs code.
- **Proposed change:** port git's checks into `not_git` and `file_name`: a trailing `.` or space, `:`, `git~1`, and HFS+ ignorable code points.
- **Risk:** none. **Effort:** S. **Behaviour:** same. Hardening only (D17.0).

### R32.5.18 New files saved from the editor ignore the umask (P3, traced)

- **Where:** `crates/hive/src/file.rs:559-563` and `:593-597`: `write_temp(file, content, mode.unwrap_or(0o644))` sets exactly 0644 with `fchmod`.
- **What happens:** a `save_file` with no `version` creates the file 0644 even when the user's umask is 077. `create()` (`file.rs:655-667`) respects the umask; `save` does not. On a Mac with several accounts, a new secrets file is readable by group `staff`.
- **Proposed change:** for a new file, apply `0o666 & !umask` (read once at start), or open the temp file 0666 and skip the `fchmod`.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.19 A dev-server frame may load the app's own origin (P3, traced)

- **Where:** `src-tauri/src/lib.rs:362` (`!dev(to) || (!main && (by_app || dev(current)))` admits any target that is not a dev server and leaves it to the navigation guard), `src-tauri/src/main.rs:155-159` (`on_navigation` admits `app_url` for every frame; wry calls it for subframes too). The test at `src-tauri/src/tests.rs:232-237` relies on this.
- **Attacker:** the page a worktree's dev server serves in the Scripts tab (`src/shell/ScriptsView.tsx:216-222`, `sandbox="allow-scripts allow-same-origin allow-forms"`), which is the repository's own code.
- **What happens:**
  - `location = "tauri://localhost/"`, or a nested `<iframe src="tauri://localhost/">`, is admitted. That yields a document with the app's origin inside an attacker frame tree, same-origin with the top window.
  - No exploit was found: only Hive's own `dist` code runs there, the dev page is cross-origin, `src/` has no `message` listener, and Tauri's scripts are main-frame only. Any future URL-driven sink in the app would be reachable from it.
- **Proposed change:** in `frame_navigation`, admit only `file(to) || dev(to)` (and `about:blank`) for subframes. Add the `tauri://localhost/` rows to the test.
- **Risk:** low. **Effort:** S. **Behaviour:** same.
- **Closed by 38.14 (2026-12-28)** as proposed: `frame_navigation` admits for a subframe a dev server, `about:blank`, or a file when the app itself asks for it; so a dev server's frame, and any blank one its page makes, no file either.

### R32.5.20 Capabilities and CSP wider than needed (P3, traced)

- **Where:** `src-tauri/capabilities/default.json` (`core:default`) and `src-tauri/tauri.conf.json:27-28`.
- **What happens:**
  - `core:default` includes `core:menu:default`, `core:tray:default`, `core:image:default` and `core:app:default`. The frontend imports only `@tauri-apps/api/core`, `event`, `webview` and `window`.
  - The CSP allows `http://hive-file.localhost` (port 80, a loopback host on macOS: `scheme.rs:100-101` says so itself) on every platform.
  - `frame-src http://localhost:*` is wider than the 20000–29999 rule (`lib.rs:334-339`), which the navigation guard enforces for frames but nothing enforces for subresources.
  - Only a script already running in the main webview could use any of this, and §3 found no way to get one there.
- **Proposed change:**
  - Replace `core:default` with the `core:event:*`, `core:window:*` and `core:webview:*` permissions the UI uses.
  - Split the CSP per platform (`tauri.macos.conf.json`).
  - Document that `localhost:*` relies on the runtime guard, since CSP cannot express a port range.
  - Update the CSP test (`tests.rs:368-401`).
- **Risk:** low (a missing permission shows as a refused call in tests). **Effort:** S. **Behaviour:** same.

### R32.5.21 `allow-jit` on Hive.app (P3, traced)

- **Where:** `src-tauri/Entitlements.plist` (`com.apple.security.cs.allow-jit`), added in 1bb09344 (17.11) "for the WebView's JIT".
- **What happens:** WKWebView runs JavaScript and its JIT in Apple's `com.apple.WebKit.WebContent` process, which has its own entitlements. The app process does not JIT. The entitlement still lets the app map `MAP_JIT` memory under the hardened runtime, which weakens the mitigation for any memory bug in it. Not verified on a built bundle.
- **Experiment:**
  1. Build the release bundle without the key and run `scripts/macos-bundle.sh check`.
  2. Use the terminals (WebGL), CodeMirror and a PDF.
  - Expected: all work, and `codesign -d --entitlements - Hive.app` shows no JIT entitlement.
- **Proposed change:** drop the key if the experiment passes, and the `check` rule that requires it. Keep `Plugins.entitlements`.
- **Risk:** low (a broken WebView shows at once). **Effort:** S. **Behaviour:** same.

### R32.5.22 OSC 8 links open without showing their target (P3, traced)

- **Where:** `src/terminals.ts:230-235` (`LINKS` has `activate` only, no `hover`/`leave`), used at `:318`.
- **Attacker:** anything that prints to a terminal: `cat` of a file or `git log` in a cloned repository, or a teammate's terminal watched on a shared Hive (29.14a). Link text can differ from its target: text `https://github.com/org/repo` pointing to `https://evil.example/`.
- **What happens:** a click goes `safeUrl` → `open_url` (https, http and mailto only, `src-tauri/src/lib.rs:844-853`) and opens the default browser, never anything in the app.
- **Proposed change:** add `hover`/`leave` and show the real URL (status bar or tooltip), as iTerm2 does.
- **Risk:** none. **Effort:** S. **Behaviour:** a hover hint, within 8.20.

### R32.5.23 A remote's ssh stderr reaches the status text unclipped (P3, traced)

- **Where:** `src-tauri/src/remote.rs:308-310` (`hive-upload:` → `Failure::Install(why)`, no clip, no control filter), `:326-327` (`Failure::Network(first line)`, up to `STDERR_LIMIT` = 16 KiB), `:600-601` (`version` cut to 64 characters but with control and bidi kept). Shown as the host row's or a toast's reason (`:783-786`, `:797`, `:807`).
- **Attacker:** the SSH remote host (its banner, its login shell's output, its `~/.hive/bin/hive`), or a network peer before host-key checking fails. The text can be up to 16 KiB with bidi or zero-width characters, inside the app's own chrome. React renders it as text. This contradicts 26.19 (a remote's reasons are cut at 1 024 characters).
- **Proposed change:** pass every `classify` result through the `printable` filter and `take(JOIN_LIMIT)` that `Failure::Join` already gets (`:314-316`), and filter `version` the same way.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.24 git's time limits do not hold when a child keeps its pipes open (P3, traced)

- **Where:** `crates/hive/src/git.rs:249-277`: `read_limited(&mut out, limit)` and the stderr thread read until EOF. The watchdog's `killpg` reaches only git's own group.
- **Attacker:** the repository's own hooks (`post-checkout`, `pre-commit`, `pre-push`) or filters that start a background process (e.g. a dev server, or `setsid … &`) without redirecting its output.
- **What happens:** a `setsid` child keeps the pipe open, so the read never ends and `TIME_LIMIT`, `COMMIT_TIME`, `PUSH_TIME` and `MERGE_TIME` never apply. The thread is held for good. A plain background job in git's group makes a successful commit wait the whole 300 s and then report it took too long. `crates/hive/src/scripts.rs:184-208` handles the same case with `OUTPUT_GRACE`.
- **Proposed change:** once git has exited or the time is up, wait a short grace for EOF, then abandon the pipes (read from detached threads with `recv_timeout`), as `scripts::run` does.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.25 Read-only git calls without a time limit (P3, traced)

- **Where:**
  - `crates/hive/src/changes.rs:706-708` (`git::output` for status, numstat, log, rev-list, `diff --raw`)
  - `crates/hive/src/commit.rs:269-308`
  - `crates/hive/src/worktree.rs:146-154`, `:521-531` (`ls-files --others --ignored` on a large tree)
  - `crates/hive/src/pulls.rs:393-399`
  - `crates/hive/src/checkout.rs:152-157`
  - `crates/hive/src/workflows.rs:103-119`
- **What happens:** `git.rs:23` says reads must be bounded ("e.g. on a hung network drive"). Health uses the limit, but the Changes listing does not, and it is requested again on every file event. A hung mount or a slow filter (R32.5.8) holds a runtime thread per request (`daemon/mod.rs:2217`). This may overlap 32.2's findings; the security angle is the repository-controlled filter.
- **Proposed change:** `git::output_within(…, git::TIME_LIMIT)` for these reads.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.26 The fallback `PATH` is not filtered (P3, traced)

- **Where:** `crates/hive/src/login_path.rs:28-39` (`apply` falls back to the inherited `PATH`), `crates/hive/src/scripts.rs:140-165` (`Command::new("sh")` with `.current_dir(dir)`), `crates/hive/src/wrapper.rs:248-251` (relative entries filtered only in the `PATH` it builds), `daemon/mod.rs:878-895` (the user's `PATH` is asked for on first need).
- **Attacker:** a cloned repository holding an executable `sh` (or `bin/sh`, `node_modules/.bin/sh`). It works only when the service was started from a shell whose `PATH` has `.`, an empty entry or a relative entry, and a worktree with an archive script is removed before the user's `PATH` is known. Unlikely, but the rest of Hive drops relative entries (`code/discover.rs:285-291`, `terminal.rs:596-611`).
- **Proposed change:** keep only absolute entries in the fallback (in `with_path`, or once at start), and run the archive script with `/bin/sh`.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.27 Uninstall removes the old XDG folders whole (P3, traced)

- **Where:** `crates/hive/src/uninstall.rs:164-167` (`found.add(old_data…)`, `found.add(old_config…)`), `:262-270` (`remove_dir_all` off macOS), `crates/hive/src/paths.rs:99-117`.
- **What happens:** `legacy::migrate` moves only `settings.json` out of the old config folder (`crates/hive/src/legacy.rs:78-81`), yet uninstall deletes all of `~/.config/hive` and `~/.local/share/hive`. Another program named "hive" may own them. On Linux and WSL the deletion is permanent; on macOS the folders go to the Trash. The module promises "Only what Hive itself made" (`uninstall.rs:4`), and its `DATA` allow-list (`:31-50`) protects `HIVE_HOME` but not these folders. This is data loss with no attacker.
- **Proposed change:** in the legacy folders, remove only what Hive made (`settings.json`, the `DATA`/`PROGRAM` names), then the folder only if it is empty.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.28 `deny.toml`: stale ignores, yanked crates (P3, run)

- **Where:** `deny.toml:10-14` (`unic-*`: RUSTSEC-2025-0075, 0080, 0081, 0098, 0100) and `:16-18` (`zip < 9`: RUSTSEC-2026-0367, 0368, 0369). `Cargo.lock`: `serde` 1.0.229, `serde_core`, `serde_derive` and `pin-project-lite` 0.2.17 are yanked.
- **What happens:** `cargo deny check advisories` warns `advisory-not-detected` for all 8: the crates left the tree (`zip` is 9.4.1 now). The file says "Remove each entry once Tauri drops the crate", and the ignores outlived the crates. A stale ignore silences the same advisory if an older version comes back through another dependency. The yanked versions are warnings (`yanked` defaults to `warn`). No advisory names them, but their authors withdrew them.
- **Also:** `deny.toml`'s `[advisories]` sets no `yanked` key, so the default `warn` applies. The gate and the weekly `audit.yml` both pass with a yanked crate in the tree.
- **Proposed change:** remove the 8 stale entries; set `yanked = "deny"` (or keep `warn`, written down, so it is a choice); `cargo update -p serde -p serde_core -p serde_derive -p pin-project-lite` (each a dependency change: rule 3, so tell the human first).
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.5.29 GitHub's own actions are pinned by tag (P3, traced)

- **Where:** `actions/checkout@v6`, `actions/upload-artifact@v6`, `actions/download-artifact@v6`/`@v7` and `actions/cache@v5`. There are 54 such lines across the 8 workflows, 11 of them in `.github/workflows/release.yml` (e.g. `:27`, `:64`, `:84`, `:144`, `:290`). Every third-party action is pinned by commit (`dtolnay`, `Swatinem`, `taiki-e`, `oven-sh`, `rui314`).
- **What happens:** `release.yml` holds the signing secrets (`TAURI_SIGNING_PRIVATE_KEY`, `APPLE_CERTIFICATE`, `HIVE_CERTIFICATE`, `:104-237`), and its jobs run `actions/checkout` by tag. A moved tag (a compromised `actions` organisation) would run in a job holding them.
  - Otherwise the workflows are sound: no `pull_request_target`, no `${{ github.event.* }}` in a `run:`, `contents: read` by default, a release built without the cargo cache (`release.yml:116-121`), and the zig download checked by SHA-256 (`linux-remote.yml:59-60`).
- **Proposed change:** pin GitHub's actions by commit too, at least in `release.yml`, with the tag in a comment as the others have.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

### R32.5.30 Three different sets of invisible characters for people's names (P3, traced)

This is R32.3.5 (`docs/review/app.md`), filed there as structure at P2. This entry gives the security verdict, P3; 32.7 merges the two.

- **Where:**
  - `src-tauri/src/limits.rs:156-165` (`NAMES`: `driver_name`, `by_name`, `opener_name` and their logins in `driving`, `drive_asked` and `terminals` messages from a remote or shared service) are cleaned at `:507-508` with `bidi` (`:533-542`).
  - `src-tauri/src/remote.rs:726-740` (`invisible`, for the display name a shared service sends) and `crates/hive/src/adapter.rs:124-138` (`invisible`, the service's own) use a wider set.
  - The comment at `remote.rs:723-725` says the app's set is "as `hive::adapter::invisible`".
- **Attacker:** the service at the other end of a link: an SSH remote host, or the owner of a shared Hive the user joined. Names in those messages are the other side's to choose, so spoofing a name is not new. What the narrow set lets through is text that renders blank or out of place in the terminal tab's driver line, inside the app's chrome. Those characters are U+3164 and U+FFA0 (Hangul fillers), U+00AD, U+034F, U+180B–180F, U+2028/2029, U+2060–2065, U+206A–206F and U+FE00–FE0F.
- **Proposed change:** one function for both crates. `hive-protocol` is shared by the service and the app and could hold `invisible`. `limits.rs` would then use it in place of `bidi`, and `crates/hive/src/macos.rs:105` would keep its own narrower one, since there it means process arguments. Add a test that the three agree.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

## 6. The other audits' notes for 32.5

- **R32.3.3's stamp in place of `cmp`** (`docs/review/app.md`): no security objection. A file at `~/.hive/bin/hive` changed in place would no longer be replaced at the next launch. Only the user's own processes can change it there: the folder is 0700. Those processes could equally change the app bundle, the stamp or the user's shell config, so the `cmp` protects against accidents, not attackers. Cheap insurance: the stamp names the copy's own size and modification time as well as the source's, so an in-place edit still triggers a copy.
- **R32.3.9's second option** (drop the `ipc` script-message handler, and with it Tauri's `postMessage` fallback): no security objection. It removes a path; the `ipc://` handler and its `Origin` check (`src-tauri/src/macos.rs:953-968`) stay the only way in, and their tests must stay. The cost is functional: an IPC call that the custom scheme refuses then fails instead of falling back.
- **R32.3.4(c), no generic request command:** agreed. Today there is none (§3), and the webview's reach equals the typed command list. A command that forwards any `Control` would let one script in the webview send the service every request the service accepts, including owner-only ones.
- **The local link's unbounded write queue** (`docs/review/app.md` §5): not a security finding. Only the app's own webview feeds it, through typed commands, and a script in the webview is not reachable (§3).
- **`serde` 1.0.229 yanked, `deny.toml` without a `yanked` policy:** confirmed by `cargo deny check advisories` (§2), folded into R32.5.28.
- **The service socket's `bind` then `chmod` window** (`docs/review/service-core.md`, for 32.5): closed. The socket is created inside the runtime folder, which must be 0700, owned by the user and not a symlink. That is checked with lstat before use and every 2 s (`crates/hive/src/paths.rs:223-233`, `daemon/claim.rs:69`). No other account can reach the socket during the window.
- **The UI's two typed command lines** (`docs/review/frontend.md`): `claude --resume <id>` sends only an id checked by `isSessionId` (`src/sessions.ts:32`: `^[A-Za-z0-9][A-Za-z0-9-]{0,63}$`, no leading `-`), and the setup script is the user's own setting, typed by design. Neither is a finding, but see R32.5.2's order note for R32.4.3.

## 7. Boundaries reviewed with no other finding

What each partition covered and the checks that stopped each suspicion. A suspicion dropped by `fp-check` is listed with the check that stops it.

**Socket, protocol, daemon core, hooks.** `hive-protocol/src/lib.rs` (codec, `Frame`, `Hello`/`Welcome`), `keymap.rs`, `theme.rs`; `daemon/mod.rs`, `app.rs`, `session.rs`, `claim.rs`, `agents.rs`, `usage.rs`, `alerting.rs`; `bridge.rs`, `fds.rs`, `dirs.rs`, `paths.rs`, `mode.rs`, `cli.rs`, `hook.rs`, `slim.rs`, `adapter.rs`, `wrapper.rs`, `statusline.rs`, `login_path.rs`, `logins.rs`, `settings.rs`.
- **Authentication:** a same-user process may connect to the owner socket. The boundary is the 0700 runtime folder, the 0600 socket and the peer uid check, and such a process can already run code. A hook connection can only send `Hook`, `Badge`, `StatuslineUsage`, `ListAgents` and `PluginDev`, and `PluginDev` only shows a review the user must confirm.
- **Frames:** checked against 4 MiB before buffering (`lib.rs:113-116`); an unknown type is an error.
- **Hook payloads:** 512 KiB (32 MiB for `PostToolUse`, then slimmed).
- **Paths and ids from hooks:** transcript paths must be absolute `.jsonl` under Claude's projects folders (`transcript.rs:21-46`). Session ids are validated before they reach a ref or a file name.
- **Bounds and panics:** subagents, background commands and ids are bounded. `--replace` reads at most 16 bytes from a locked lockfile, opened with `O_NOFOLLOW`. No `unwrap`, `expect` or unchecked indexing outside tests, and release builds use `panic = "abort"`.

**Multiplayer and the SSH remote.** `daemon/share.rs`, `roles.rs`, `presence.rs`, `drive.rs`, `session.rs`; `sharing.rs`, `shared.rs`, `presence.rs`, `offers.rs`, `mentions.rs`, `fanout.rs`, `ring.rs`; `hive-protocol/src/multiplayer.rs`; `src-tauri/src/remote.rs`, the remote frame gating in `lib.rs`; `bridge.rs --join`.
- **Roles:** `roles::rule` maps every `Control` variant with no wildcard, and every request naming a path carries a `Place`.
- **Paths:** canonicalised (`Resolved::held`), and final reads use `O_NOFOLLOW`. A path swap racing the check needs write access to the worktree, which spike §8 accepts.
- **Terminals:** a guest has no owner fallback (`session.rs:506-508`), and a Viewer cannot drive.
- **Identity:** it comes only from `peer_cred`, and a seat needs the same login. A `hook` hello on the shared socket is refused, and an oversized hello is refused before it is read in. Connection floods are bounded (`PENDING`, `REFUSING`).
- **ssh:** an alias starting with `-` is refused, `--` comes before the alias, and the owner name passes `check_login`. The scripts are compile-time text; `HIVE_BRIDGE` and paths are passed as `$1`/`$2`.
- **What a remote can make the app open:** a local path or URL is filtered with `!remote` and by the `REMOTE_TO_UI` allowlist, and a remote gets no `hive-file:` URL.

**Files, paths, saving.** `file.rs`, `files.rs`, `paths.rs`, `search.rs`, `table.rs`, `table_edit.rs`, `workbook.rs`, `comments.rs`, `seen.rs`, `snapshot.rs`, `cow.rs`, `anchor.rs`, `provenance.rs`, `mentions.rs`, `worktree_store.rs`, `transcript.rs`, `session_watch.rs`, `sessions.rs`, and their daemon handlers.
- **Confinement:** `inside()` canonicalises, then the file is reopened with `O_NOFOLLOW` and `O_NONBLOCK`, which refuses FIFOs and devices. Saves go to the resolved real path and `not_git` checks it.
- **Search:** the query comes after `-e`, at most 256 bytes on one line, as a fixed string; output is capped at 16 MiB and 1 000 matches.
- **Workbooks:** parsed in a child process with input, memory, time and output caps, one at a time. CSV has per-row and total caps. Every index in table splices and anchors is bounded.
- **Delete:** `remove_dir_all` does not follow links, and the `.git`, entry and depth limits are checked before removal.
- **`.worktreeinclude`:** the copy refuses symlinked targets below the worktree (R32.5.1 covers the folders above it).

**git, gh and other processes.** `git.rs`, `gh.rs`, `worktree.rs`, `checkout.rs`, `changes.rs`, `commit.rs`, `pulls.rs`, `actions.rs`, `workflows.rs`, `review.rs`, `scripts.rs`, `scripts/repo.rs`, `projects.rs`, `registry.rs`, `spaces.rs`, `health.rs`, `uninstall.rs`, `legacy.rs`, `procs.rs`, `browser_cleanup.rs`, `power.rs`, `background.rs`, `query.rs`.
- **gh token:** only in the child's environment, never in argv, logs or messages; its characters are checked.
- **git option injection:**
  - push: the refspec starts with `refs/heads/`, `--` comes before the remote, there is no `+`, and a remote starting with `-` is refused;
  - fetch: `--` comes first and `:` is refused;
  - create: a base starting with `-` is refused, and branches are checked;
  - merge and log take commit ids; `verify` takes hex only, with `--end-of-options`;
  - the commit message goes in `--message=`, and staged paths on stdin with `--literal-pathspecs`.
- **gh:** values go in `--x=value` or `--raw-field`, never `-F @file`.
- **Repository config:** `core.fsmonitor` and `log.showSignature` are turned off (R32.5.8 covers filters). A fork PR's relative `core.hooksPath` resolves in the main worktree.
- **Process cleanup:** `browser_cleanup` kills only a group whose leader carries that profile's `--user-data-dir=`, never pid 0 or 1.
- **Repository scripts:** they run only when the user picks them. Archive and setup scripts come from the settings only.

**Terminals, agents, code intelligence, FFI.** `terminal.rs`, `daemon/terminals.rs`, `ring.rs`, `fanout.rs`, `osc.rs`, `watch.rs`, `states.rs`, `adapter.rs`, `alerts.rs`, `code.rs`, `daemon/code.rs`, `code/*.rs`, `theme*.rs`, `contrast.rs`, `locale.rs`, `mode.rs`, `crates/hive/src/macos.rs`, `windows.rs`.
- **OSC:** the service acts only on OSC 133 C/D, 9, 9;4 and 777 notify. Payloads are capped at 1 024 bytes, cleaned, and notifications are limited to one a second. Title and cwd OSCs are ignored, and xterm has no OSC 52 (clipboard) handler.
- **Language servers:** one starts only after the per-project trust answer, for a followed project, and owner-only. Relative `PATH` entries are dropped, and `nice -n 10 -- <program>` gets separate arguments.
- **LSP traffic:** headers are capped at 8 KiB, bodies at 16 MiB, the write queue at 32 MiB, and stderr goes to a 64 KiB ring that is never logged. Offsets are clamped, and the snippet parser has a step budget and a depth limit.
- **Terminal output:** the ring is 1 MiB and is read in 64 KiB chunks.
- **Environment:** a terminal gets only the space's variables (decision 9.30), and Hive's guards are removed.
- **FFI:** buffer lengths are checked, `CFRelease` is balanced, and the `#[repr(C)]` layouts match the kernel's.

**Plugins.** `plugins.rs`, `plugins/*.rs`, `daemon/plugins.rs`, `daemon/plugins/views.rs`, `crates/hive-plugins/src/*`, `hive-protocol/src/plugin*.rs`.
- **Install:** there are no archives. A clone is refused before checkout when it holds links or submodules, or is too deep, too large or has too many files. The URL must be https, the tag is checked, `--` comes before the URL, and hooks are off. Files are copied by an allowlist with `O_NOFOLLOW`, written `create_new` and 0600 into a 0700 folder.
- **Host calls:** file calls are confined (relative path, canonical prefix, `not_git`, no link anywhere on the path).
- **Network:** a name is refused when any of its addresses is not global (6to4, NAT64 and IPv4-mapped included), and the client connects only to the checked addresses: no proxy, no redirects, TLS valid for the granted name.
- **WASI:** no preopens, no sockets, no name lookups, and an empty environment.
- **Views:** links are https or spelled-out schemes only, icons and states come from fixed sets, and the app renders no raw HTML and no images.
- **Isolation between plugins:** secrets, storage and settings are keyed by the catalog's id. Grants stay within the manifest, and an update grants only what its dialog showed.
- **Teammates:** every plugin request is the owner's alone.

**Tauri app and the webview.** `src-tauri/src/*.rs` (every command, `scheme.rs`, `download.rs`, `log.rs`, `limits.rs`, `menu.rs`, `tray.rs`, `quote.rs`, `fds.rs`, `main.rs`, `macos.rs`), the config files (§3), and the frontend sinks `src/shell/Markdown.tsx`, `src/terminals.ts`, `src/viewer/MediaView.tsx`, `src/shell/ScriptsView.tsx`, `src/viewer/external.ts`, `src/theme.ts`, `src/shell/PluginView.tsx`, `src/transport/index.ts`.
- **Markdown:** `rehype-sanitize` allows only `href`/`alt` with http, https or mailto, and never loads an image. `src/` has no `dangerouslySetInnerHTML`, `innerHTML`, `srcdoc`, `eval` or `window.open`.
- **Opening things:** `open_url` allows https (plus http and mailto for Markdown and terminal links). `open_path` opens only a path the local service just sent, once; the service refuses launchable files; `/usr/bin/open` gets `--`.
- **`hive-file:`:** the path is checked on every read, the token is 128 random bits, and a remote's media URLs are stripped. Dropped and pasted file names with control characters are left out.
- **Updates:** the installer is saved `create_new` and 0600, and hashed again before install.
- **Panics:** no `unwrap` or `expect` outside tests.

*Done: `docs/review/security.md`, 30 findings (R32.5.1–30) for 32.7, nothing changed. One P1, reproduced with git: a cloned repository's `.claude/worktrees` symlink makes every Hive worktree create land outside the repository, with the user's ignored files copied in (R32.5.1, being fixed in 32.12). Seven P2s: an injection through "Copy Resume Command" in fish (run), a Viewer reading `.git/`, a Viewer flooding sessions through `resolve_comment`, a deadlock on a sharing-group change, the single-instance socket in `/tmp` at 0755 (run), the plugin `process` grant's wording, and repository filter drivers on automatic git reads. One possible P1 needs the human (does Claude Code run a `--settings` statusline before trust? §4). `cargo deny` and `bun audit` clean. Semgrep was not run: it is not installed.*

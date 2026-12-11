# Review 32.7: every finding, and the refactors proposed from them

Task 32.7 (`TODO.md`). This file consolidates the audits of Stage 32 (D31.1). It changes no code, and nothing in it is a task yet: at 32.7's checkpoint the human approves which findings become tasks, and the orchestrator writes those as 32.8 (D31.1, D31.2, D31.4).

**Inputs** (all on `main`, audited at `508f8696` unless noted):

| Report | Task | Findings | Notes |
|---|---|---|---|
| [performance.md](performance.md) | 29.8 (was 28.5; the other reports cite it as 28.5) | 5 hot spots (§5), no ids | Measured at `ea619251`. Its own priorities were not given; the ones below are this file's |
| [tooling.md](tooling.md) | 31.1 | 20 (R31.1.1–20) | Audited at `b6b4eb3a` |
| [service-core.md](service-core.md) | 32.1 | 13 (R32.1.1–13) | |
| [service-git.md](service-git.md) | 32.2 | 24 (R32.2.1–24) | |
| [app.md](app.md) | 32.3 | 12 (R32.3.1–12) | |
| [frontend.md](frontend.md) | 32.4 | 16 (R32.4.1–16) | |
| [security.md](security.md) | 32.5 | 30 (R32.5.1–30) | |

`skills.md` (28.3, skill recommendations) and `last-place.md` (28.19, where the UI loses the user's last choice) hold no R-numbered findings and are left out. 32.6 (UX and UI) moved to Stage 33.

## 1. Totals

The perf hot spots are counted as findings, 28.5 §5.1–§5.5. Four pairs are the same finding reported twice. Each pair is merged into one row, which keeps the higher priority:

| Merged | Why |
|---|---|
| R32.1.3 (P2) = R32.5.10 (P3) | the same unbounded terminal input queue; 32.5 adds the driver's output pacing |
| R32.3.5 (P2) = R32.5.30 (P3) | the same three invisible-character sets for people's names; R32.2.22's filter bullet points at it too |
| R32.2.2 (P1) = R32.5.25 (P3) | the same git calls without a time limit; 32.2 adds the writes under `changing` and `files.rs`' runner |
| 28.5 §5.4 (P3) = R32.4.5 (P3) | the same startup chunk, measured again by 32.4 |

Overlaps that stay separate rows because the fixes differ, but go into one task: R32.2.1 and 28.5 §5.1 (fewer git runs, then run them in parallel), R32.2.2 and R32.5.24 (a limit, then a limit that holds), R32.2.20 and R32.3.7 (both name the remote upload's `std::fs::read`), R32.1.8 and 32.2's `fanout.rs` note, R32.2.8 and R32.1.12 (a bad store file read as empty), R32.1.13 and R32.2.23 (dead code; 32.1 §5 also names `anchor.rs` `old_len` and `contrast.rs` `passes_aa`). R32.1.2 was cited by 32.2 and reported only once.

| | P1 | P2 | P3 | All |
|---|---|---|---|---|
| As reported (28.5's five hot spots given P2, P2, P2, P3, P3 here) | 8 | 40 | 72 | 120 |
| After merging the four pairs | **8** | **40** | **68** | **116** |
| Already being fixed (§3) | 2 | 4 | – | 6 |
| Closed by the proposed 55 points (§4, 32.8a–q), if §6 is answered as recommended; R32.2.17 and R32.2.22 only in part | 5 | 25 | 21 | 51 |

## 2. Every finding

Sorted by priority, then by report. **Task:**
- **bold**: being fixed now, approved by the human on 2026-12-11 (§3);
- 32.8a–q: proposed for the 55-point reserve (§4);
- 32.8r–ad: next in line, outside the reserve (§5);
- "later": structure, deferred (§5);
- "Stage 33": the design pass, which reviews the code it touches (D33.5);
- Q*n*: waits for the human's answer (§6).

**Behaviour:** "same" keeps every rule and test (D31.2). Anything else needs the human (D31.4).

### P1

| Id | Area | Finding | Effort | Behaviour | Task |
|---|---|---|---|---|---|
| [R31.1.20](tooling.md#r31120-fseventsd-saturated-on-the-host-p1-for-the-human) | Host | The Mac's `fseventsd` is saturated (~100% of a core when idle): 12–17 watch tests fail in every local nextest run | S | same | Q21, warning in 32.8c |
| [R31.1.1](tooling.md#r3111-etxtbsy-scripts-written-and-run-inside-a-multithreaded-test-process-p1) | Tests | ETXTBSY: test programs written with `std::fs::write`, then run in a multithreaded process; 3 workarounds, ~48 files | M | same | 32.8b |
| [R31.1.2](tooling.md#r3112-caches-only-main-should-save-them-p1) | CI | Every branch saves its own caches: 10.46 GB, over the 10 GB limit, and `main`'s are evicted | S | same | 32.8a |
| [R32.2.1](service-git.md#r3221-health-runs-log--1-and-rev-list-in-every-worktree-one-for-each-ref-per-repository-gives-both-p1) | Service: git | Health runs `log -1` and `rev-list` per worktree; one `for-each-ref` answers both (51 of a refresh's 87 processes, 469 → 18 ms) | M | same | 32.8d |
| [R32.2.2](service-git.md#r3222-git-without-a-time-limit-on-the-busiest-paths-and-under-the-changing-lock-p1) = [R32.5.25](security.md#r32525-read-only-git-calls-without-a-time-limit-p3-traced) | Service: git | 33 of 43 git calls have no time limit: the Changes panel's, the files watch's, `worktree add` under the `changing` lock | M | same; a hung git becomes an error | 32.8e |
| [R32.3.1](app.md#r3231-mainrs-logic-under-a-pure-wiring-exclusion-p1) | App | `main.rs` holds ~250 lines of logic under its "pure wiring" coverage and mutants exclusion | M | same | 32.8l, Q23 |
| [R32.4.1](frontend.md#r3241-destructive-dialogs-focus-their-destructive-button-p1) | Frontend | Destructive dialogs focus Delete: Enter, then Enter again, force-deletes uncommitted files | S | changes the default focus (approved) | **32.13** |
| [R32.5.1](security.md#r3251-a-cloned-repositorys-symlink-moves-hives-worktrees-outside-the-repository-p1-run) | Security | A cloned repository's `.claude/worktrees` symlink puts every new worktree, and the copied ignored files (`.env`), outside it | S | same | **32.12** |

### P2

| Id | Area | Finding | Effort | Behaviour | Task |
|---|---|---|---|---|---|
| [R31.1.3](tooling.md#r3113-a_reconnect_storm-asserts-without-waiting-p2) | Tests | `a_reconnect_storm…` asserts the guests are gone without waiting | S | same | 32.8b |
| [R31.1.4](tooling.md#r3114-browser_cleanup-test-leaks-a-30-s-sleep-p2) | Tests | A `browser_cleanup` test leaks a `sleep 30` on every run | S | same | 32.8b |
| [R31.1.5](tooling.md#r3115-a-filesrs-line-covered-only-when-a-timing-allows-p2) | Tests | `files.rs:638` is covered only when a timing allows; CI coverage failed at 100.00% twice | M | same | 32.8b |
| [R31.1.6](tooling.md#r3116-frontend-timing-tests-measure-more-than-the-code-under-test-p2) | Tests | Frontend timing tests time the whole process or the wall clock | S | same | 32.8b |
| [R31.1.7](tooling.md#r3117-a_plugin_in_use_has_its_commands_bound-two-settings-at-the-handshake-p2) | Tests | A plugin test reads the wrong one of two `settings` sent at the handshake | S | same (test side) | 32.8b, Q18 |
| [R31.1.8](tooling.md#r3118-the-mutants-shards-61-of-cis-runner-time-p2) | CI | Mutants shards are 61% of `ci`'s runner time; ~1 min of setup each | M | same | 32.8w, Q26 |
| [R31.1.9](tooling.md#r3119-the-macos-bundle-builds-in-series-p2) | CI | The macOS bundle builds both architectures in series (18.5 min p50 for aarch64 alone) | M | same | 32.8w, Q27 |
| [R31.1.10](tooling.md#r31110-e2e-in-one-job-on-2-workers-p2) | CI | E2E: 558 tests on 2 workers in one job, 13–17 min | S | same | 32.8a |
| [R31.1.11](tooling.md#r31111-infrastructure-failures-cost-re-runs-p2) | CI | 35 setup failures in 10 days (Windows `install-action`, `setup-mold`, apt) cost re-runs | S | same | 32.8a |
| [R31.1.12](tooling.md#r31112-memwatchsh-acts-on-every-cargo-mutants-of-the-host-p2) | Scripts | `memwatch.sh` watches and kills every `cargo-mutants` on the host, other agents' too | S | same | 32.8c |
| [R32.1.1](service-core.md#r3211-slow-requests-run-inline-in-the-owner-apps-frame-loop-p2) | Service: core | `get_diagnostics` (login shell, up to 5 s) and `remove_account` run inline in the app's frame loop: typing waits | S | same | 32.8n |
| [R32.1.2](service-core.md#r3212-projectsholder-canonicalizes-every-worktree-on-each-call-p2) | Service: core | `projects::holder` resolves every worktree's real path on each call (244 µs at 60 worktrees, up to 500 per Sessions list) | S | same | 32.8o |
| [R32.1.3](service-core.md#r3213-a-terminals-input-queue-has-no-bound-p2) = [R32.5.10](security.md#r32510-terminal-input-and-the-drivers-output-pacing-have-no-byte-cap-p3-traced) | Service: terminals | A terminal's input queue has no byte cap; nor does the driver's output pacing | M | same below the cap; the cap is new | 32.8p, Q17 |
| [R32.1.4](service-core.md#r3214-app_frame-is-917-lines-p2) | Service: core | `app_frame` is one 917-line function with 106 arms | M | same | 32.8aa |
| [R32.2.3](service-git.md#r3223-adding-or-removing-a-project-or-renaming-a-space-runs-the-whole-spaces-health-a-second-time-p2) | Service: git | Adding or removing a project, or renaming a space, runs the space's health twice (176 processes instead of 87) | S | same | 32.8d |
| [R32.2.4](service-git.md#r3224-one-worktree-change-anywhere-re-lists-and-re-checks-every-project-p2) | Service: git | One worktree change anywhere re-lists and re-checks every project (91 processes for one `worktree add`) | M | changes `docs/architecture.md` "Worktree health" 2 | Q1 (+32.8d) |
| [R32.2.5](service-git.md#r3225-merge-ready-close-and-an-issues-worktree-hold-the-changing-lock-across-network-calls-p2) | GitHub | Merge, ready, close and an issue's worktree hold `changing` across `gh` and `git fetch` | S | same | 32.8j |
| [R32.2.6](service-git.md#r3226-gh-auth-token-before-every-gh-call-git-config-before-every-step-p2) | GitHub | `gh auth token` before every `gh` call and `git config` before every step (a merge is 9 processes) | M | same | 32.8j |
| [R32.2.7](service-git.md#r3227-search-16-mib-read-to-keep-1-000-matches-an-error-past-it-never-cancelled-p2) | Service: files | Search reads up to 16 MiB to keep 1 000 matches, fails past it (67.8 MB measured), is never cancelled | S | same; a failing search returns its first matches | 32.8e |
| [R32.2.8](service-git.md#r3228-a-bad-store-file-empties-every-worktrees-seen-marks-or-comments-p2) | Service: files | A bad `seen.json` / `comments.json` reads as empty; the next save wipes every other worktree's data | S | same; a bad file is kept | 32.8k |
| [R32.2.9](service-git.md#r3229-a-remote-that-never-answers-hello-stays-connecting-p2) | Remote | A remote that never answers `hello` stays "connecting"; Reconnect does nothing | S | changes what a hung remote shows | 32.8f, Q2 |
| [R32.2.10](service-git.md#r32210-workbooks-a-global-lock-held-while-the-reader-child-runs-p2) | Service: files | Workbooks: a global std lock held while the reader child runs (up to 30 s), waiters parked | S | same | 32.8r |
| [R32.2.11](service-git.md#r32211-open_file-and-open_table-redo-everything-after-every-burst-p2) | Service: files | `open_file` / `open_table` redo all their work after every burst (3–5 git, a CSV up to 64 MiB, a workbook child) | M | same | 32.8r |
| [R32.3.2](app.md#r3232-process-waits-and-payload-work-on-the-main-thread-p2) | App | Sync commands wait on processes on the main thread (`defaults`, `open`, `afplay`), large payloads re-encoded there | S | same | 32.8f |
| [R32.3.3](app.md#r3233-the-bridge-script-compares-47-mb-on-every-launch-p2) | App | The bridge script `cmp`s 47 MB on every connect: 45–80 ms before `hive bridge` starts | S | same | 32.8f |
| [R32.3.4](app.md#r3234-librs-seven-jobs-and-2-300-lines-of-forwarding-p2) | App | `lib.rs`: 5 107 lines, seven jobs, ~2 300 lines of one-line forwards | M | same; (c) moves ~300 test call sites | later, Q6 |
| [R32.3.5](app.md#r3235-invisible-characters-in-names-two-sets-three-copies-p2) = [R32.5.30](security.md#r32530-three-different-sets-of-invisible-characters-for-peoples-names-p3-traced) | App | People's names cleaned with two different invisible-character sets, three copies | S | changes: drivers' and openers' names lose more characters | 32.8t, Q5 |
| [R32.4.2](frontend.md#r3242-one-dialog-shell-written-21-times-p2) | Frontend | One dialog shell written 21 times; `showModal` lives in `WorktreeMenu.tsx`, inline 10 times; ad hoc initial focus | M | same | 32.8m |
| [R32.4.3](frontend.md#r3243-37-resuming-a-session-is-decided-in-typescript-p2) | Frontend (#37) | Resuming a session is decided in TypeScript (account, log move, 30 s wait, a second command builder) | M | same | 32.8q |
| [R32.4.4](frontend.md#r3244-37-the-setup-script-is-started-by-the-ui-p2) | Frontend (#37) | The setup script (#49) is started by the UI in 2 of the 4 ways a worktree is made | M | same; changes #49's reach if extended | 32.8v, Q8 |
| [R32.5.2](security.md#r3252-copy-resume-command-can-inject-a-command-in-fish-p2-run) | Security | "Copy Resume Command" injects a command in fish through a folder named with `\'` (run) | S | same; such folders lose the item | **32.16** |
| [R32.5.3](security.md#r3253-a-viewer-teammate-can-read-git-p2-traced) | Multiplayer | A Viewer can read `.git/` (tokens in `.git/config`) | S | same | **32.17** |
| [R32.5.4](security.md#r3254-a-viewer-can-flood-every-session-through-resolve_comment-p2-traced) | Multiplayer | A Viewer floods every session by toggling `resolve_comment`; the owner's link drops for good | S | extends D29.10's cap | 32.8i, Q13 |
| [R32.5.5](security.md#r3255-changing-the-sharing-group-can-deadlock-the-service-p2-traced) | Multiplayer | Changing the sharing group while a teammate drives a handed-over terminal deadlocks the service | S | same | **32.14** |
| [R32.5.6](security.md#r3256-the-single-instance-socket-is-in-the-shared-tmp-mode-0755-p2-run-for-the-mode) | App | The single-instance socket is `/tmp/…_si.sock` at 0755: another account can block Hive's start and read its argv | M | same | **32.15** |
| [R32.5.7](security.md#r3257-a-plugins-process-grant-is-a-grant-to-run-any-command-p2-traced) | Plugins | A `process` grant ("Run git") runs any command (`-c alias.x='!sh …'`); the dialog does not say so | S | wording | 32.8h, Q14 |
| [R32.5.8](security.md#r3258-repository-filter-drivers-run-on-hives-automatic-git-reads-p2-accepted-at-99-revisit) | Security | Repository filter drivers run on Hive's automatic `git status`; group folders (14.1) now include ones never opened | M | changes 9.9's accepted risk | 32.8u, Q15 |
| [28.5 §5.1](performance.md#5-hot-spots-worth-a-task) | Service: git | A refresh checks the worktrees one after another: ~19 ms each, 0.4–0.45 s for 20 | M | same | 32.8d |
| [28.5 §5.2](performance.md#5-hot-spots-worth-a-task) | Frontend | Hidden terminals still render to the DOM: a third of the busy main thread with 20, 36 173 nodes with 30 | M | same | 32.8g |
| [28.5 §5.3](performance.md#5-hot-spots-worth-a-task) | App | WebContent at 473 MB (peak 1.09 GB) after 51 minutes; what holds it is unmeasured | – | – | Q33 (measure first) |

### P3

| Id | Area | Finding | Effort | Behaviour | Task |
|---|---|---|---|---|---|
| [R31.1.13](tooling.md#r31113-gatessh-runs-the-suite-twice-p3) | Scripts | `gates.sh` runs the test suite twice and builds twice for `--locked` | S | same (CLAUDE.md's gate list wording) | 32.8c, Q19 |
| [R31.1.14](tooling.md#r31114-duplicated-test-helpers-p3) | Tests | Duplicated test helpers: isolated git (21 files), `until` (9, 5–60 s deadlines), the plugin `Service` fake (5), `tick`/`settle` (12) | M | same | 32.8ac |
| [R31.1.15](tooling.md#r31115-tests-that-check-less-than-their-name-says-p3) | Tests | Tests that check less than their names say; 141 `expect(getBy…).toBeDefined()` | S | same | 32.8ac |
| [R31.1.16](tooling.md#r31116-setup-rust-installs-bun-unpinned-p3) | CI | `setup-rust` installs an unpinned bun | S | same | 32.8a |
| [R31.1.17](tooling.md#r31117-scriptsspike-p3) | Scripts | `scripts/spike/` runs the real `claude` | S | same | Q28 (after 32.10) |
| [R31.1.18](tooling.md#r31118-guardpy-matches-inside-quoted-text-p3) | Hooks | `guard.py` matches `rebase` / `--force` inside quoted text | S | same | no task (the report says leave it) |
| [R31.1.19](tooling.md#r31119-formatsh-p3) | Hooks | `format.sh` applies biome's lint fixes and formats the whole workspace on each edit | S | same | 32.8c |
| [R32.1.5](service-core.md#r3215-state-holds-everything-p3) | Service: core | `State` has 64 fields; the lock order lives in a comment; 8 per-terminal maps cleaned by hand | L | same | later |
| [R32.1.6](service-core.md#r3216-control-is-536-bytes-p3) | Protocol | `Control` is 536 bytes because of five variants (232 once boxed) | S | same (JSON byte-identical) | later (with R32.1.7) |
| [R32.1.7](service-core.md#r3217-hive-protocolsrclibrs-is-one-4-118-line-file-p3) | Protocol | `hive-protocol/src/lib.rs` is one 4 118-line file | M | same | later |
| [R32.1.8](service-core.md#r3218-copies-on-the-watched-and-replayed-terminal-output-p3) | Service: terminals | Watched and replayed output copied twice, once byte by byte (78–92 µs per 512 KiB vs ~13 µs per MiB) | S | same | 32.8p |
| [R32.1.9](service-core.md#r3219-poison-tolerant-locking-written-out-120-times-p3) | Service: core | Poison-tolerant locking written out ~120 times (9 `fn lock` copies) | S | same | later |
| [R32.1.10](service-core.md#r32110-async-fns-that-never-await-p3) | Service: core | 7 `async fn`s never await, `to_app` among them (~30 callers) | S | same | 32.8aa |
| [R32.1.11](service-core.md#r32111-daemonlog-no-time-no-bound-within-a-run-p3) | Service: core | `daemon.log`: no time on lines, no bound within a run, one line every 2 s on a failing check | S | same (log format) | later |
| [R32.1.12](service-core.md#r32112-a-corrupt-usagejson-is-dropped-without-a-word-p3) | Service: core | A corrupt `usage.json` is dropped without a log line, then overwritten | S | same | 32.8k |
| [R32.1.13](service-core.md#r32113-test-only-code-built-into-the-product-p3) | Service: core | `Agent::background_count` is test-only but built into the product | S | same | 32.8ad |
| [R32.2.12](service-git.md#r32212-each-change-burst-asks-git-where-the-snapshot-store-is-p3) | Service: git | Each change burst asks git where the snapshot store is and reads `turns.json` | S | same | 32.8s |
| [R32.2.13](service-git.md#r32213-untracked-files-are-read-whole-to-count-their-lines-at-every-refresh-and-tick-p3) | Service: git | Untracked files read whole to count lines at every refresh and tick (150 MiB per refresh measured) | S | same | 32.8s |
| [R32.2.14](service-git.md#r32214-commentsjson-and-seenjson-parsed-again-on-every-burst-p3) | Service: files | `comments.json` / `seen.json` (up to 4 and 3 MiB) parsed again on every burst | M | same | 32.8s |
| [R32.2.15](service-git.md#r32215-mark_seen-computes-the-identities-twice-p3) | Service: git | `mark_seen` computes the identities twice: 10 git processes where 6 do | M | same | 32.8s |
| [R32.2.16](service-git.md#r32216-copies-on-hot-paths-p3) | Service: files | An opened file copied ~4 times, the listing filled twice, "serialize to measure" in nine places | S | same | 32.8r |
| [R32.2.17](service-git.md#r32217-duplicated-git-plumbing-p3) | Service: git | Duplicated plumbing: 3 process runners, 3 blob lookups, 2 `diff --raw` parsers, 4 JSON stores, 3 remote environments | M | same | split: 32.8e (runner), 32.8j (remote env), 32.8k (store), rest later |
| [R32.2.18](service-git.md#r32218-github-copied-cache-flow-and-a-list-request-that-is-dropped-p3) | GitHub | Cache flow copied between pulls and actions; a list asked during a fetch never gets an answer | M | same; the dropped request is answered | 32.8j |
| [R32.2.19](service-git.md#r32219-errors-that-mislead-or-lose-context-p3) | Service: git | Errors that mislead ("No remote…" for any failure; an old run reported as the new one) | S | same; messages shown | 32.8j (`worktree.rs`'s in 32.8e) |
| [R32.2.20](service-git.md#r32220-blocking-work-in-async-code-p3) | Service: git | `RunWorkflow` sleeps on a runtime worker; the remote upload reads the build with `std::fs`; a stat per watch event | S–M | same | 32.8j, 32.8f, 32.8e |
| [R32.2.21](service-git.md#r32221-an-ssh-that-cannot-start-is-retried-forever-p3) | Remote | An `ssh` that cannot start is retried every 30 s forever | S | changes what a broken `ssh` shows | 32.8f, Q3 |
| [R32.2.22](service-git.md#r32222-module-boundaries-p3) | Service: git | `file.rs` does seven jobs; `daemon/mod.rs` 2 617 lines; `pulls.rs` is the GitHub module; two folder-opening primitives | M | same | split: 32.8j (`github`), 32.8t (filter), rest later, Q35 |
| [R32.2.23](service-git.md#r32223-dead-code-p3) | Service: git | Public items only tests call (`files::parse`, `Seen::apply`…, plus 32.1's `anchor::old_len`, `contrast::passes_aa`) | S | same | 32.8ad |
| [R32.2.24](service-git.md#r32224-changes-and-files-are-sent-whole-p3-from-323s-note) | Protocol | `changes` and `files` are sent whole (up to 3 MiB each) | M | changes the protocol | Q4 |
| [R32.3.6](app.md#r3236-pump-parses-under-the-links-mutex-p3) | App | `pump` parses under the link's mutex: 2.8–5.7 ms for a 3 MiB `files` | S | same | 32.8f (part a) |
| [R32.3.7](app.md#r3237-blocking-file-work-on-the-async-runtime-p3) | App | Update save/install and the 13 MB upload read are blocking work on the async runtime | S | same | 32.8f |
| [R32.3.8](app.md#r3238-whole_file-does-not-reserve-the-size-it-knows-p3) | App | `whole_file` grows a 100 MiB answer by doubling: 6–18 ms and ~192 MiB peak instead of ~1.5 ms | S | same | 32.8f |
| [R32.3.9](app.md#r3239-the-ipc-guard-scans-every-class-at-start-p3) | App | The IPC guard scans ~25 700 classes on the main thread at start (11–13 ms) | S | same (option 1); changes the IPC fallback (option 2) | Q7 (measure at 32.9) |
| [R32.3.10](app.md#r32310-macosrs-the-unsafe-call-pattern-written-out-seven-times-p3) | App | `macos.rs` writes the `objc_msgSend` transmute inline 7 times beside its checked helper | S | same | later |
| [R32.3.11](app.md#r32311-the-apps-own-ui-messages-have-no-type-p3) | App | The app's 17 own UI messages are ad hoc `json!` (three built twice) | M | same | later |
| [R32.3.12](app.md#r32312-template-text-in-the-apps-manifest-p3) | App | `src-tauri/Cargo.toml` still says "A Tauri App", authors "you" | S | same | 32.8ad |
| [R32.4.5](frontend.md#r3245-the-startup-bundle-carries-the-editor-and-markdown-p3) = [28.5 §5.4](performance.md#5-hot-spots-worth-a-task) | Frontend | Startup JS 2.42 MB; 742 KB of editor and Markdown code no startup view needs | M | same | 32.8ab, Q34 |
| [R32.4.6](frontend.md#r3246-a-projects-message-re-renders-the-whole-tree-p3) | Frontend | An unchanged `projects` message re-renders ~1 000 components (38.6–49.4 ms, dev build) | S | same | 32.8z |
| [R32.4.7](frontend.md#r3247-the-open-files-tab-state-lives-in-two-places-p3) | Frontend | The open file's tab state lives in two places, swapped on every switch | L | same | later |
| [R32.4.8](frontend.md#r3248-files-too-large-to-follow-p3) | Frontend | `store.ts` 2 568 lines, `reduce()` a 742-line switch, `SettingsDialog.tsx` 2 481, `RightPanel.tsx` 1 779 | L | same | later |
| [R32.4.9](frontend.md#r3249-menus-and-popovers-dismiss-and-place-themselves-five-ways-p3) | Frontend | Menus and popovers dismiss and place themselves five ways | M | menus that stay open on scroll or blur would close | Stage 33, Q9 |
| [R32.4.10](frontend.md#r32410-pickers-and-find-bars-written-twice-or-three-times-p3) | Frontend | Three pickers and two find bars share 35–70 lines each | M | same | Stage 33 |
| [R32.4.11](frontend.md#r32411-pull-requests-and-actions-views-duplicate-each-other-p3) | Frontend | The Pull requests and Actions views duplicate ~50 lines | S | same | Stage 33 |
| [R32.4.12](frontend.md#r32412-small-helpers-written-several-times-p3) | Frontend | Small helpers written several times, some already different ("… ago", two `worktreeAt`s) | S | the inbox's "… ago" text | Stage 33, Q10 |
| [R32.4.13](frontend.md#r32413-the-commit-pickers-dates-are-utc-p3) | Frontend | The commit picker shows the UTC date; every other date is local | S | bug fix | 32.8z, Q11 |
| [R32.4.14](frontend.md#r32414-37-alerts-that-the-ui-decides-p3) | Frontend (#37) | A mention's alert and the reconnect summary are decided in `notify.ts` | M | same | later |
| [R32.4.15](frontend.md#r32415-37-rules-copied-from-the-service-p3) | Frontend (#37) | Rules copied from the service (table by extension, a space's account, theme id, deleted files); `contrast.ts` test-only | S each | same, except a file named `.csv` | later, Q12 |
| [R32.4.16](frontend.md#r32416-type-casts-p3) | Frontend | `Select` is not generic (4 casts); `Partial<HostData>` cast to `HostData` 5 times | S | same | 32.8z |
| [R32.5.9](security.md#r3259-pty-master-opened-without-o_cloexec-p3-traced) | Service: terminals | A PTY master is opened without `O_CLOEXEC`; a process spawned then inherits it | M | same | 32.8p |
| [R32.5.11](security.md#r32511-no--safety-comments-in-crateshivesrcwindowsrs-p3-traced) | Windows | ~37 `unsafe` blocks in `windows.rs` without `// SAFETY:` | S | same | Q32 (not now, D17.0) |
| [R32.5.12](security.md#r32512-a-hooks-agent_type-reaches-the-ui-uncleaned-p3-traced) | Service: hooks | A hook's `agent_type` reaches the sidebar uncleaned (bidi, zero-width) | S | same | 32.8t |
| [R32.5.13](security.md#r32513-plugin-secrets-can-outlive-their-plugin-p3-traced-latent) | Plugins | Removing a plugin can leave its Keychain secrets for a later plugin with the same id (latent) | S | same | 32.8h |
| [R32.5.14](security.md#r32514-plugin-secrets-in-the-keychain-have-no-access-prompt-p3-traced-latent) | Plugins | Plugin secrets written by `/usr/bin/security` are readable by any process of the user (latent) | M | same decision (Q11 of the plugin design) | Q30 |
| [R32.5.15](security.md#r32515-hive-plugins-has-no-os-sandbox-p3-traced) | Plugins | `hive-plugins` runs with all the user's rights; wasmtime is the only barrier | L | same | Q31 (after 1.0) |
| [R32.5.16](security.md#r32516-a-plugin-can-hide-the-teammates-present-indicators-p3-traced) | Plugins | A plugin with no permission can hide the teammates-present indicators | S | changes D34.2 / plugin spike §5.5 | 32.8h, Q16 |
| [R32.5.17](security.md#r32517-the-git-guard-misses-windows-and-hfs-spellings-p3-traced) | Service: files | The `.git` write guard misses Windows (`.git.`, `GIT~1`, `:`) and HFS+ spellings | S | same | 32.8x |
| [R32.5.18](security.md#r32518-new-files-saved-from-the-editor-ignore-the-umask-p3-traced) | Service: files | A new file saved from the editor is always 0644, whatever the umask | S | same | 32.8x |
| [R32.5.19](security.md#r32519-a-dev-server-frame-may-load-the-apps-own-origin-p3-traced) | App | A dev-server frame may navigate to `tauri://localhost` | S | same | 32.8y |
| [R32.5.20](security.md#r32520-capabilities-and-csp-wider-than-needed-p3-traced) | App | `core:default` and the CSP are wider than the app needs | S | same | 32.8y |
| [R32.5.21](security.md#r32521-allow-jit-on-hiveapp-p3-traced) | App | `allow-jit` on Hive.app is probably not needed | S | same | 32.8y, Q29 |
| [R32.5.22](security.md#r32522-osc-8-links-open-without-showing-their-target-p3-traced) | Frontend | A terminal's OSC 8 link opens without ever showing its real target | S | a hover hint (within 8.20) | 32.8y, Q20 |
| [R32.5.23](security.md#r32523-a-remotes-ssh-stderr-reaches-the-status-text-unclipped-p3-traced) | Remote | A remote's ssh stderr reaches the status text unclipped (16 KiB, control and bidi characters) | S | same | 32.8f |
| [R32.5.24](security.md#r32524-gits-time-limits-do-not-hold-when-a-child-keeps-its-pipes-open-p3-traced) | Service: git | git's time limits do not hold when a hook or filter leaves a process on git's pipes | S | same | 32.8e |
| [R32.5.26](security.md#r32526-the-fallback-path-is-not-filtered-p3-traced) | Service: core | Before the user's `PATH` is known, the fallback `PATH` keeps relative entries; the archive script runs `sh` from it | S | same | 32.8x |
| [R32.5.27](security.md#r32527-uninstall-removes-the-old-xdg-folders-whole-p3-traced) | Service: core | Uninstall removes `~/.config/hive` and `~/.local/share/hive` whole, not only Hive's files | S | same | 32.8x |
| [R32.5.28](security.md#r32528-denytoml-stale-ignores-yanked-crates-p3-run) | Supply chain | `deny.toml` ignores 8 advisories that match nothing; 4 yanked crates in `Cargo.lock` | S | same | 32.8a, Q25 |
| [R32.5.29](security.md#r32529-githubs-own-actions-are-pinned-by-tag-p3-traced) | CI | GitHub's own actions are pinned by tag, also in `release.yml`, which holds the signing secrets | S | same | 32.8a |
| [28.5 §5.5](performance.md#5-hot-spots-worth-a-task) | Service, frontend | `ligatureRanges` 2.5% of the busy main thread; every `ack` decoded as JSON | – | same | no task (the report says neither is worth one) |

## 3. Already being fixed

The human approved these on 2026-12-11, ahead of this checkpoint, as tasks in `TODO.md`. They are not proposed again below, and the waves start once they are merged.

| Finding | Task | Branch |
|---|---|---|
| R32.5.1 (P1) worktrees outside the repository | 32.12 Worktrees stay inside the repository | `task/32.12-worktree-symlink` |
| R32.4.1 (P1) destructive dialogs focus Delete | 32.13 Destructive dialogs focus Cancel | `task/32.13-dialog-focus` |
| R32.5.5 (P2) sharing-group deadlock | 32.14 Changing the sharing group cannot deadlock | `task/32.14-share-deadlock` |
| R32.5.6 (P2) single-instance socket | 32.15 The single-instance socket is private | `task/32.15-single-instance` |
| R32.5.2 (P2) resume command in fish | 32.16 "Copy Resume Command" is safe in fish | `task/32.16-resume-quoting` |
| R32.5.3 (P2) a Viewer reads `.git/` | 32.17 Teammates cannot read `.git/` | `task/32.17-share-no-git-reads` |

## 4. Proposed refactor tasks for the 55-point reserve

Proposals only: nothing here is a task until the human approves it. Points follow the scale of 32.12–32.17: S ≈ 1, M ≈ 2–3, L ≈ 5 or more. Every proposal keeps every rule and test (D31.2), unless it names a question of §6. A proposal that depends on a question goes ahead without that finding if the human says no.

### Wave 0: CI and tests first (11 points)

Every later task pays CI's time and flakes, so these go first. They touch only `.github/`, test code and `scripts/`.

**32.8a CI caches, pins and setup retries** · 4 pts
- **Closes:** R31.1.2 (P1), R31.1.10, R31.1.11, R31.1.16, R32.5.28, R32.5.29.
- **Gain:** the cache stops exceeding GitHub's limit (10.46 GB > 10 GB, 5.7 GB of it on task branches) and `main`'s caches stop being evicted, so a branch's first mutants baseline starts warm (tooling §5). E2E in 3 shards: today 13.2 min p50 on 2 workers; the same suite takes 4.9–5.3 min on 5 workers locally (tooling §2), so about 5 min a shard is expected. Retried setup steps stop the 35 infra re-runs of 10 days (tooling §4). Actions pinned by commit in `release.yml` (signing secrets).
- **Risk:** low. Setup only; the timing projects (`load`, `tree-perf`) keep a shard of their own.
- **Depends on:** Q25 for the `cargo update` of the yanked crates (rule 3).
- **Files:** `.github/workflows/*`, `.github/actions/setup-rust/action.yml`, `deny.toml`, `Cargo.lock`, `e2e/playwright.config.ts`.

**32.8b CI flakes** · 6 pts
- **Closes:** R31.1.1 (P1), R31.1.3, R31.1.4, R31.1.5, R31.1.6, R31.1.7.
- **Gain:** the flakes behind most of the 36 same-commit re-runs of 2026-12-01 to 12-11 (tooling §4): ETXTBSY (4 coverage logs, plus 3 `code::discover` failures), the reconnect storm (1), the doubled `settings` (2), the timing tests (4), the coverage line (2). One `write_program` helper replaces three workarounds and ~56 hand-written copies.
- **Risk:** low, test code only. No assertion loosened (the tooling report checks each).
- **Depends on:** Q18 (test-side fix). R31.1.5 needs a Linux reproduction first.
- **Files:** test modules (`gh.rs`, `src-tauri/src/tests.rs`, `code/discover/tests.rs`, `share/hostile.rs`, `browser_cleanup.rs`, `files.rs` tests, `tests/integration/plugins.rs`, `src/viewer/*.test.ts`), one new test helper module.

**32.8c Gate scripts** · 1 pt
- **Closes:** R31.1.12, R31.1.19, R31.1.13 (if Q19 is yes), the `fseventsd` warning of R31.1.20.
- **Gain:** one agent's low-memory stop no longer kills every other agent's mutants run, and a `gates.sh` no longer waits for theirs. With Q19: one test run and one build fewer per local gate run.
- **Risk:** low (`test-scripts.sh` covers `memwatch`).
- **Files:** `scripts/memwatch.sh`, `scripts/gates-lib.sh`, `scripts/gates.sh`, `.claude/hooks/format.sh`, `CLAUDE.md`'s gate list (Q19).

### Wave 1 (21 points)

**32.8d Worktree health in one pass** · 4 pts (+2 with Q1)
- **Closes:** R32.2.1 (P1), 28.5 §5.1, R32.2.3; R32.2.4 if Q1 is yes.
- **Gain:** a refresh of 26 worktrees goes from 87 git processes in series to 36 run side by side. The ref reads go from 468.5 ms to 17.9 ms, and the 402 ms of `status` runs in parallel. Measured today: 669–897 ms for 26 worktrees, 405–449 ms p50 for 21 (service-git §2, performance §2). The 30 s tick goes from 86 processes to 35 (~10 300 an hour to ~4 200). `add_project` goes from 176 processes to ~88. Measure with `cargo bench -p hive --bench service_perf -- refresh`.
- **Risk:** low to medium. A git older than 2.41 lacks `%(ahead-behind)`, so today's two runs stay as the fallback. Parallelism is bounded by the cores.
- **Files:** `health.rs`, `daemon/mod.rs` (`refresh_health`, `watch_registry`, `follow`, `remove_project`, `change_spaces`), plus `projects.rs` for Q1.

**32.8e Every git call has a deadline that holds** · 5 pts
- **Closes:** R32.2.2 = R32.5.25 (P1), R32.5.24, R32.2.7, R32.2.17 (one runner, `files.rs`'), R32.2.19 (`worktree.rs`' messages), R32.2.20 (the stat per watch event).
- **Gain:** a hung git (filter driver, network drive) becomes an error instead of a panel frozen for good or a `changing` lock that blocks every worktree change. A search that printed 67.8 MB and failed returns its first 1 000 matches. A newer search aborts the older.
- **Risk:** medium for the writes under `changing`: a killed `worktree add` is cleaned up as a failed one is today.
- **Depends on:** 32.12 (it changes `worktree.rs`).
- **Files:** `git.rs`, `files.rs`, `search.rs`, `worktree.rs`, `review.rs`, `daemon/session.rs` (one search per session).

**32.8f The app's main thread, startup and remote link** · 6 pts
- **Closes:** R32.3.2, R32.3.3, R32.3.6 (a), R32.3.7 with R32.2.20's upload, R32.3.8, R32.5.23; R32.2.9 and R32.2.21 if Q2 and Q3 are yes.
- **Gain:**
  - 45–80 ms off every connect: the two `cmp`s are 2–3× the bridge's own 26.5 ms to `welcome` (app §2).
  - The title bar's double click stops waiting for `defaults` on the main thread (8.8 ms p50, up to 2 s), and `open` waits move off it too.
  - The 2.8–5.7 ms parse of a 3 MiB `files` happens outside the link's lock.
  - `whole_file` goes from 6.3–18.3 ms to ~1.5 ms for 100 MiB, with a ~100 MiB peak instead of ~192 MiB.
  - A hung remote shows an error and retries instead of "connecting" for good (Q2).
- **Risk:** low. The `async` command attribute must add no uncovered line, which is the reason the commands are sync today. The stamp names the copy's own size and mtime too (32.5 §6).
- **Depends on:** 32.15 (`main.rs` / `lib.rs`).
- **Files:** `src-tauri/src/lib.rs`, `remote.rs`, `download.rs`, `macos.rs` (optional `NSUserDefaults`).

**32.8g Hidden terminals stop rendering** · 3 pts
- **Closes:** 28.5 §5.2.
- **Gain:** about a third of the busy main thread with 20 terminals replaying goes away: `_measure` 17.2%, `createRow` 7.4%, `replaceChildren` 4.5%, `createElement` 1.7% (performance §3). So do most of the 36 173 DOM nodes of 30 terminals. 1.11's experiment removed that work entirely. Measure with `bunx playwright test -c e2e/perf.config.ts`.
- **Risk:** medium. A terminal shown again must reflow and repaint at once; the load test (1.11) and the terminal e2e specs guard it.
- **Files:** `src/terminals.ts` and its specs.

**32.8h Plugin consent** · 2 pts
- **Closes:** R32.5.7; R32.5.13; R32.5.16 if Q16 is yes.
- **Gain:** the install dialog says what a `process` grant allows. Removing a plugin deletes every secret key Hive stored for it. With Q16, a plugin cannot hide that a teammate is watching.
- **Risk:** low.
- **Depends on:** Q14 (wording), Q16.
- **Files:** `plugins.rs`, `plugins/install.rs`, `plugins/layout.rs`, `daemon/plugins.rs`, `docs/plugins.md`.

**32.8i A Viewer's resolves count against the comment cap** · 1 pt
- **Closes:** R32.5.4 (if Q13 is yes).
- **Gain:** a Viewer can no longer drop the owner's link. Today 6 toggles a second of a ~3 MiB list pass the app's 16 MiB/s cap, and the link is never retried (security R32.5.4).
- **Risk:** low.
- **Depends on:** 32.14 and 32.17 (both change `share.rs`).
- **Files:** `daemon/share.rs`, the share tests.

### Wave 2 (16 points)

**32.8j GitHub requests** · 5 pts
- **Closes:** R32.2.5, R32.2.6, R32.2.18, R32.2.19 (the `gh`, workflow and commit messages), R32.2.20 (`RunWorkflow`'s sleep), R32.2.22 (`pulls.rs` → a `github` module), R32.2.17 (the remote environment of `commit.rs` and `checkout.rs`, `pick_remote`; `daemon/app.rs`'s third copy follows with 32.8aa).
- **Gain:** counted from the code (service-git R32.2.6). A merge with a space account goes from 9 processes to 5. `RunWorkflow` goes from 14–22 to about 8–12. Merge, ready and close stop holding `changing` for up to 30 s per network call. A teammate's list asked during the owner's fetch gets its answer instead of waiting for the next 2-minute refresh.
- **Risk:** low. No token is cached across requests (32.2's choice).
- **Files:** `pulls.rs`, `actions.rs`, `workflows.rs`, `gh.rs`, `checkout.rs`, `commit.rs`, `daemon/mod.rs` (`github()`).

**32.8k Stores keep a bad file instead of wiping it** · 3 pts
- **Closes:** R32.2.8, R32.1.12, R32.2.17 (one JSON store for ports, offers, reviews and the worktree stores).
- **Gain:** a bad or newer `seen.json` / `comments.json` no longer erases every other worktree's marks or comments. It goes to `.corrupt` with a warning, as `review.rs` already does. The four copies of read, cap, `write_atomic` and 0600 become one.
- **Risk:** low.
- **Files:** `worktree_store.rs`, `scripts.rs`, `offers.rs`, `review.rs`, `daemon/usage.rs`.

**32.8l `main.rs` back to wiring** · 3 pts
- **Closes:** R32.3.1 (P1).
- **Gain:** ~250 lines of menu, tray and notifier decisions come under coverage and mutants. Today swapping `Native::Zoom` for another item passes every gate.
- **Risk:** low. Only the decisions move; muda's calls stay in `main.rs`.
- **Depends on:** Q23; 32.15; 32.8f (`lib.rs`).
- **Files:** `src-tauri/src/main.rs`, `menu.rs`, `tray.rs`, `lib.rs`.

**32.8m One dialog component** · 3 pts
- **Closes:** R32.4.2.
- **Gain:** 21 dialog shells and 10 inline `showModal`s become one `Dialog`. A `destructive` dialog focuses Cancel by construction, so R32.4.1's bug cannot come back in a new dialog. One `DeleteWorktreeDialog` serves both delete flows.
- **Risk:** medium. Every dialog's markup is touched; the dialog e2e specs and the axe checks guard it.
- **Depends on:** 32.13 (the same three dialogs).
- **Files:** `src/ui/Dialog.tsx`, the dialogs under `src/shell/`, `viewer/CodeStatus.tsx`.

**32.8n Slow requests off the frame loop** · 1 pt
- **Closes:** R32.1.1.
- **Gain:** today the first Settings open after a service start freezes typing, acks and resizes in every terminal while the login shell loads (up to 5 s, `SHELL_TIMEOUT`). Removing an account freezes them for the whole delete. Both go to `work.spawn`, as `AddProject` already does.
- **Risk:** low. The app waits for `diagnostics` / `settings` by type.
- **Files:** `daemon/app.rs`.

**32.8o Where a path lies, without a `realpath` per worktree** · 1 pt
- **Closes:** R32.1.2.
- **Gain:** `place` costs 243–244 µs per call at 60 worktrees, against 5 µs for the cached `list()` (service-core §2). A 500-log Sessions list spends ~0.12 s in `realpath` today. Each finished tool's hook pays one call before its state is applied.
- **Risk:** low.
- **Files:** `projects.rs`.

### Wave 3 (7 points, in turn)

Both proposals touch `daemon/mod.rs` (32.8p the input queue's field, 32.8q the resume handler beside today's `resume_command` call), so they run one after the other: 32.8p first.

**32.8p Terminal input and output** · 4 pts
- **Closes:** R32.1.3 = R32.5.10 (with Q17's cap), R32.1.8 (with 32.2's `fanout.rs` note), R32.5.9.
- **Gain:**
  - Input is bounded per terminal, like output already is (`HIGH_WATER`).
  - A watcher's read goes from 78–92 µs per 512 KiB to a slice copy (13–14 µs per MiB). That is ~6 ms of copying per second per watcher at a 35 MiB/s flood, under the sink lock (service-core R32.1.8).
  - The PTY master is no longer inherited by a process spawned at the same moment.
- **Risk:** low. The ring and fan-out tests cover offsets and resets.
- **Depends on:** Q17.
- **Files:** `terminal.rs`, `daemon/terminals.rs`, `ring.rs`, `fanout.rs`, one field type in `daemon/mod.rs`.

**32.8q Resuming a session goes through the service** · 3 pts
- **Closes:** R32.4.3.
- **Gain:** #37. The `share_sessions` policy, which today has no reader in Rust, the account choice, the log move and its 30 s wait all move to the service. One resume command builder is left instead of two.
- **Risk:** medium. The 21.10 / 22.5 / 26.18 tests move to Rust with the same assertions (rule 6). A new message goes into `docs/architecture.md`'s catalog.
- **Depends on:** 32.16 (R32.5.2) first, since its quoting would otherwise reach a line Hive types by itself (security R32.5.2 "Order"); 32.8p (wave 3 runs in turn).
- **Files:** `hive-protocol/src/lib.rs`, `daemon/app.rs`, `daemon/mod.rs`, `sessions.rs`, `src/sessions.ts`, `SessionsView.tsx`, the transports and the mock, `src-tauri/src/lib.rs` + `main.rs`, `docs/architecture.md`.

### What fits, and the recommendation

| Wave | Proposals | Points | Runs after |
|---|---|---|---|
| 0 | 32.8a, 32.8b, 32.8c | 11 | 32.12–32.17 merged |
| 1 | 32.8d, 32.8e, 32.8f, 32.8g, 32.8h, 32.8i | 21 | wave 0 |
| 2 | 32.8j, 32.8k, 32.8l, 32.8m, 32.8n, 32.8o | 16 | wave 1 |
| 3 | 32.8p, then 32.8q | 7 | wave 2 |
| | **Total** | **55** | |

No two proposals of waves 0–2 touch the same file (their file lists above); wave 3's two run in turn. `daemon/mod.rs` is the hot spot: 32.8d in wave 1, 32.8j in wave 2, 32.8p then 32.8q in wave 3.

**Recommendation:** approve 32.8a–q as they are. They hold every P1 and P2 that is not already being fixed, except:
- the ones waiting on an answer: R32.2.4, R32.4.4, R32.5.8, 28.5 §5.3;
- the open-file work, R32.2.10 and R32.2.11 (32.8r, 4 pts), which is the first to add.

If the reserve can grow by 8 points, add 32.8r and 32.8s to wave 3. They cut the git runs of every agent edit in a watched worktree: 9 per burst, plus 3–5 per open file. If it cannot, 32.8r is the best swap for 32.8q, which is a #37 move with no measured gain.

## 5. Not in the reserve

### Next in line

In order of value. "Wave" says where each fits without a file conflict.

| Proposal | Closes | Pts | Gain / why | Wave |
|---|---|---|---|---|
| 32.8r The open file is not redone | R32.2.10, R32.2.11, R32.2.16 | 4 | 3–5 git per open file per burst → 0 when it did not change; a CSV up to 64 MiB or a workbook child not re-read; ~4 copies of a 1 MiB file fewer | 3 |
| 32.8s Change bursts run less git | R32.2.12, R32.2.13, R32.2.14, R32.2.15 | 4 | 9 → 8 processes a burst; `mark_seen` 10 → 6; 150 MiB of untracked files read per refresh → only the changed ones; up to 7 MiB of JSON parsed per burst → 0 | 3 (after 32.8k) |
| 32.8t Names cleaned one way | R32.3.5 = R32.5.30, R32.5.12 | 2 | one invisible-character set in `hive-protocol`, a test that the uses agree; needs Q5 | 2 |
| 32.8u Filter drivers off in background reads | R32.5.8 | 3 | a repository arriving in a followed group runs no filter command on its own; needs Q15 | 4 (after 32.8d, 32.8e, 32.8s) |
| 32.8v Setup script decided by the service | R32.4.4 | 3 | #37; setup no longer depends on which of the four ways made the worktree; needs Q8 | 4 (after 32.8m, 32.8q) |
| 32.8w CI shards and the macOS bundle | R31.1.8, R31.1.9 | 4 | ~1 min (p90 3) of setup per shard job, 1 031 of them in 10 days; ~8–10 min off `macos`' wall time; needs Q26, Q27 | any, after 32.8a |
| 32.8x Service hardening | R32.5.17, R32.5.18, R32.5.26, R32.5.27 | 3 | `.git` guard spellings, umask on new files, absolute fallback `PATH`, uninstall removes only Hive's files | 4 (`file.rs`, `scripts.rs`) |
| 32.8y App hardening | R32.5.19, R32.5.20, R32.5.21, R32.5.22 | 3 | narrower frame navigation, capabilities and CSP; `allow-jit` after Q29; OSC 8 hover (Q20) | 4 (`lib.rs`) |
| 32.8z Projects re-render, casts, commit date | R32.4.6, R32.4.13, R32.4.16 | 2 | ~1 000 renders (38.6–49.4 ms dev) for an unchanged `projects` → the changed rows only; the local commit date (Q11) | 3 |
| 32.8aa `app_frame` split | R32.1.4, R32.1.10 | 4 | the file every new request touches becomes a dispatcher; `.await` left only where something suspends | alone, last (conflicts with any new request) |
| 32.8ab Startup bundle | R32.4.5 = 28.5 §5.4 | 3 | ~0.8 MB less startup JS; only if 32.9's cold start proves slow (Q34) | after 32.9 |
| 32.8ac Shared test helpers | R31.1.14, R31.1.15 | 3 | one isolated git, one `until` deadline, one `NullService`, one `settle`; wide diff | alone |
| 32.8ad Dead code and leftovers | R32.1.13, R32.2.23, R32.3.12 | 1 | test-only items behind `#[cfg(test)]`, the manifest's template text; small enough for D4 | any quiet moment |

### Later: structure

These are large, mechanical and conflict-prone, and they bring no measured gain by themselves. Best after 1.0, or in a stretch with no parallel work:
- R32.1.5 (`State` sub-structs, L);
- R32.1.6 with R32.1.7 (box `Control`'s five variants, then split the protocol file);
- R32.1.9 (`LockExt`) and R32.1.11 (`log!` with time): both touch ~35–60 files;
- R32.2.17's blob lookups and `diff --raw` parsers;
- R32.2.22 (`file/` folder, `daemon/repo.rs`, the two folder openers: Q35);
- R32.3.4 (a) (`lib.rs` split by job);
- R32.3.10, R32.3.11;
- R32.4.7, R32.4.8 (frontend store and file splits, L);
- R32.4.14, R32.4.15 (#37 moves of alerts and copied rules).

### Stage 33

R32.4.9–R32.4.12: menus, pickers, find bars, the Pull requests and Actions views, small helpers. The design pass changes those components anyway and reviews the code it touches (D33.5).

## 6. For the human

One line each, with a recommendation, ready to answer. Q1–Q20 change behaviour or a decision; Q21–Q38 are open questions.

**Behaviour changes ("changes #N", D31.2, D31.4)**

- **Q1** R32.2.4: re-check only the project whose worktrees changed, so the others' statuses can be up to one 30 s tick old (changes `docs/architecture.md` "Worktree health" item 2)? *Recommend yes* (+2 pts to 32.8d). With ten followed repositories, one `worktree add` runs that project's health instead of ~330 processes.
- **Q2** R32.2.9: a remote with no `welcome` within 30–60 s shows an error and retries, and Reconnect cuts a wait short? *Recommend yes* (32.8f).
- **Q3** R32.2.21: an `ssh` that cannot start gets its own failure, shown and not retried until asked? *Recommend yes* (32.8f).
- **Q4** R32.2.24: a `files` delta or a small `worktree_touched` in place of an identical `changes` (protocol change)? *Recommend not now*; revisit if 32.9 shows the parse matters in a large worktree.
- **Q5** R32.3.5 = R32.5.30: one invisible-character set, so drivers' and openers' names lose the characters presence chips already lose? *Recommend yes* (32.8t).
- **Q6** R32.3.4 (c): one `Host::request` in place of 110 forwards, moving ~300 test call sites? *Recommend no*: keep typed commands (32.5 agrees: no generic request command) and do only the split, later.
- **Q7** R32.3.9: drop Tauri's `postMessage` IPC fallback to skip the 11–13 ms class scan? *Recommend: measure in 32.9's launch trace first*; only if it shows (32.5: no security objection).
- **Q8** R32.4.4: should review worktrees, `hive worktree create` and `claude --worktree` run the setup script too (#49's reach)? *Recommend yes for every worktree Hive makes*, decided in the service, since #49 says "after creating the worktree". Leave out `claude --worktree` if setup running beside the agent's first steps is unwanted.
- **Q9** R32.4.9: every menu and popover closes on scroll, resize and blur? *Recommend yes*, in Stage 33.
- **Q10** R32.4.12: the inbox says "2d ago" where it says "50h ago" today? *Recommend yes*, in Stage 33.
- **Q11** R32.4.13: the commit picker shows the local date (a test pinning the UTC day would change)? *Recommend yes*, it is a bug (32.8z).
- **Q12** R32.4.15: a file named exactly `.csv` opens as text, as the service decides? *Recommend yes*, follow Rust.
- **Q13** R32.5.4: D29.10's 30-a-minute comment cap also counts `resolve_comment` (and a `delete_comment` that changed something)? *Recommend yes* (32.8i).
- **Q14** R32.5.7: the install dialog and `docs/plugins.md` say a `process` grant can do anything that program can, with a stronger warning for shells, interpreters and build tools, and the grant stays? *Recommend yes*, with the report's wording (32.8h).
- **Q15** R32.5.8: revisit 9.9 and turn repository filter drivers off for the background reads (health, Changes), as `snapshot.rs` already does? *Recommend yes*: 14.1's group scan now reaches folders the user never opened. The cost is Git LFS files read as pointers in those reads.
- **Q16** R32.5.16: `titlebar.presence`, `statusbar.joined` and `titlebar.update` may be moved by a plugin but not hidden (changes D34.2 / plugin spike §5.5)? *Recommend yes* (32.8h).
- **Q17** R32.1.3 = R32.5.10: the input cap and what the user sees past it? *Recommend 4 MiB queued per terminal* (one frame), input past it refused through the terminal's error path with a toast, never dropped silently. The driver is paced by `max(unacked, queued)`, as watchers are.
- **Q18** R31.1.7: fix the test (read until the normalised `settings`) or send one `settings` per change (protocol)? *Recommend the test*.
- **Q19** R31.1.13: `gates.sh` relies on llvm-cov's test run plus `cargo test --doc` instead of a separate `cargo test --workspace`, and `CLAUDE.md`'s gate list says so? *Recommend yes* (32.8c); CI already does it.
- **Q20** R32.5.22: hovering an OSC 8 link shows its real target (within 8.20)? *Recommend yes* (32.8y).

**Open questions**

- **Q21** R31.1.20: restart `fseventsd` (a reboot, or `sudo killall fseventsd`) so local watch tests can be trusted again, and run `sudo fs_usage -w -f filesys` if it comes back? *Recommend: before wave 0.*
- **Q22** `COVERAGE_EXCLUSIONS.md` still lists `src-tauri/src/macos.rs` as "pending". *Recommend approving it*: it is excluded from the Linux mutants only, and `macos.yml` covers it at 100% lines with mutants.
- **Q23** R32.3.1: move `main.rs`'s logic into tested code (32.8l) or widen the exclusion's wording? *Recommend moving it*, which keeps the exclusion as written.
- **Q24** security §4: does Claude Code run a `--settings` statusline before the folder's trust prompt is accepted? Only the human can run the real `claude` (the report gives four steps). *Recommend running it now*: if `d/flag` appears, it is a P1 (S–M, changes `docs/architecture.md` "Session usage (12.1)" step 3) to fix before 1.0.
- **Q25** R32.5.28: `cargo update -p serde -p serde_core -p serde_derive -p pin-project-lite` (rule 3), with the 8 stale ignores removed? *Recommend yes*. Also write `yanked = "warn"` explicitly, since `deny` would turn every branch red on an upstream yank.
- **Q26** R31.1.8 item 1: a new action (`awalsh128/cache-apt-pkgs-action`) or a container image for the shards' apt packages (a dependency)? *Recommend not now*: items 2–4 need nothing new.
- **Q27** R31.1.9: does the plan's macOS concurrency allow two architecture jobs in parallel? *For the human to check* before 32.8w.
- **Q28** R31.1.17: delete `scripts/spike/` (it runs the real `claude`)? *Recommend: keep it until 32.10* (the hooks spike report uses `dogfood.sh`), then move it under `docs/history/`.
- **Q29** R32.5.21: build a bundle without `allow-jit` and use terminals, CodeMirror and a PDF in it? *Recommend doing it at 32.9*; drop the key if all works.
- **Q30** R32.5.14: plugin secrets through Security.framework with an access list, or document that the user's own processes can read them? *Recommend documenting now* and implementing with 31.2g's secret UI.
- **Q31** R32.5.15: an OS sandbox for `hive-plugins` (L)? *Recommend after 1.0*, as a spike of its own.
- **Q32** R32.5.11: `// SAFETY:` comments in `windows.rs`? *Recommend not now* (Windows is frozen, D17.0).
- **Q33** 28.5 §6 a–c (cold start, memory after an hour, the Tauri leg) are still the human's to run, and 29.8 stays open for them. WebContent's 473 MB–1.09 GB (§5.3) waits on §6b. *Recommend running §6b before 32.8* if a memory task is wanted in it; otherwise at 32.9.
- **Q34** R32.4.5: lazy-load the editor, Markdown and Settings (~0.8 MB less startup JS)? *Recommend waiting for 32.9's cold start*, as 28.5 §5.4 says.
- **Q35** R32.2.22: merge `files.rs`' and `file.rs`' folder openers, which check links differently? It is security-sensitive and 32.5 did not rule on it. *Recommend later*, with the `security-reviewer` checklist.
- **Q36** Semgrep was never run (not installed). *Recommend installing it* (a host tool) for one pass before 1.0, through the `semgrep` skill.
- **Q37** The reserve: approve 32.8a–q (55 points) as they are, or raise it by 8 for 32.8r and 32.8s? *Recommend 55 as proposed*, with 32.8r first in line.
- **Q38** The uncovered areas (§7): approve one audit task for plugins, code intelligence and the multiplayer daemon? *Recommend yes*, before 1.0.

## 7. Areas no audit covered

32.1 and 32.2 split the service between them, but several parts fell outside both scopes. 32.5 read them for trust boundaries only, not for performance, structure or duplication:

| Area | Code | Size (with tests) | Seen in passing |
|---|---|---|---|
| Plugins | `crates/hive/src/plugins.rs`, `plugins/`, `daemon/plugins.rs`, `daemon/plugins/`, `crates/hive-plugins`, `crates/hive-plugin` | ~23 600 lines | futures of 16–35 KB (clippy `large_futures`, `plugins/calls.rs`, `plugins/host.rs`); `fn lock` copies (R32.1.9); the suite's slowest test, 30.4 s (tooling §3); the `Service` fake written 5 times (R31.1.14) |
| Code intelligence (Stage 30) | `crates/hive/src/code.rs`, `code/`, `daemon/code.rs` | ~10 700 lines | a message-order flake (tooling §4) |
| Multiplayer, beyond trust | `daemon/share*`, `daemon/presence*`, `daemon/roles*`, `sharing.rs`, `shared.rs`, `mentions*`, `presence.rs` | ~9 000 lines | R32.5.4 and R32.5.5 came from here; the 14.3 s flood test |
| Themes, provenance and the rest | `theme*`, `contrast.rs`, `provenance*`, `anchor.rs`, `alerts.rs`, `daemon/alerting*`, `uninstall.rs`, `legacy.rs`, `power.rs`, `background.rs`, `cli.rs`, `query.rs`, `locale.rs`, `mode.rs` | – | `contrast.rs` and `anchor.rs` dead code (R32.2.23) |

**Proposal:** one audit task, "Audit: plugins, code intelligence and multiplayer", about 5 points, with the report format of Stage 32 and the same read-only rule (D31.1). It would:
- start with `plugins` and `code`, the two largest, measuring each plugin call's and language server's round trip on the existing `service_perf` harness;
- then read `daemon/share*` for structure, since 32.5 already covered its trust;
- leave themes, provenance and the small modules to a read-through of an hour, since 32.1 §5 found only dead code there.

It fits before 32.9, so its findings can join 32.8's later waves, or Stage 33's code passes (D33.5) if the reserve is spent. `docs/architecture.md`'s accuracy and the e2e specs' code were not audited either. The first is checked by the tests that read it, the second by 31.1's flake analysis, so neither is proposed.

*Done: `docs/review/README.md`: 120 findings from seven reports, 116 after merging four duplicates (8 P1, 40 P2, 68 P3); 6 already being fixed (32.12–32.17). 17 refactor tasks proposed for the 55-point reserve (32.8a–q) in four waves that share no file (wave 3's two run in turn): CI and tests 11, then 21, 16 and 7. 13 more next in line (32.8r–ad), led by the open file and the change bursts (8 points). 38 questions for the human (20 behaviour changes, 18 open). Plugins, code intelligence and the multiplayer daemon have had no quality audit: one 5-point audit is proposed.*

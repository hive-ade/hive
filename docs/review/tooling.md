# Review 31.1: tests, scripts and CI

Task 31.1 (`TODO.md`). An audit (D31.1): nothing here changed a test, a script, a hook or a workflow. Each finding is for the human to accept or refuse at 32.7. None of them removes or loosens a gate (rule 6, D31.2).

- **Commit audited:** `b6b4eb3a` (`main`, 2026-12-11).
- **Machine:** Apple M5 (10 cores), 24 GB, macOS 27.2. cargo-nextest 0.9.148, bun 1.4.5 locally (CI pins 1.4.3, `.bun-version`), Playwright 1.65.0 (headless).
- **CI data:** GitHub's API through the personal token (`gh run list`, `gh api …/runs/<id>/jobs`, `…/jobs/<id>/logs`). That is 1 500 runs from 2026-11-25 to 2026-12-11, with job and step timings for the 603 finished runs since 2026-12-01 and the logs of the 227 failed jobs in them. The extraction scripts were throwaway (session scratchpad), so they are not in the repository.
- **Local runs:** see §2. Each ran in a throwaway `HOME`, `TMPDIR` and `XDG_*` under `/var/tmp`, never the real environment. Playwright ran headless only.

**Machine load on the 10th and 11th.** From 2026-12-10 ~12:50 to 2026-12-11 ~08:15 (local time, UTC−3), 80 leftover CPU busy loops ran on the host: `hog.sh`, a load generator from an earlier flake reproduction in the Stage 31 session, orphaned with its parent gone and niced. They held about 9 of the 10 cores and kept the load average at 100–117. Every local gate run of Stage 31 in that window ran on that machine. So the local "fails under load, passes alone" flakes of those two days (FSEvents in `files::`, `registry::`, `theme::folder`, the terminal load tests) say how the tests behave when 9 cores are taken from them. They do not say how they behave on a normal machine. §2 measures them again on a quiet one. The loops were stopped on 2026-12-11 before the local runs here.

## 1. Summary

| Id | Finding | Priority | Effort |
|---|---|---|---|
| R31.1.20 | The host's `fseventsd` is saturated (~100% CPU even when idle): 12–17 watch tests fail in every local nextest run of the suite, on a quiet machine | P1 | S |
| R31.1.1 | ETXTBSY: test scripts written with `std::fs::write` and run in a multithreaded test process; 3 workarounds and ~48 files | P1 | M |
| R31.1.2 | Every branch saves its own Swatinem caches; the 10 GB cache limit is exceeded (10.46 GB) and `main`'s caches are evicted | P1 | S |
| R31.1.3 | `share::hostile::a_reconnect_storm…` asserts the guests are gone without waiting (hostile.rs:642) | P2 | S |
| R31.1.4 | `browser_cleanup` test leaks a `sleep 30` on every run (nextest "1 leaky" in all 20 logs read) | P2 | S |
| R31.1.5 | A coverage line in `files.rs` (the `stray` closure, line 638) runs only when a timing allows; one CI coverage run failed at 100.00% | P2 | M |
| R31.1.6 | Frontend timing tests (`grammarPrisma`, `languages`, `diagnostics`) time the whole process or the wall clock | P2 | S |
| R31.1.7 | `plugins::a_plugin_in_use_has_its_commands_bound…`: settings sent twice at the handshake, the test reads the wrong one | P2 | S |
| R31.1.8 | The mutants shards are 61% of `ci`'s runner time, and each shard spends ~1 min on apt + bun + toolchain | P2 | M |
| R31.1.9 | The macOS bundle builds `hive` + `hive-plugins` release for two architectures in series: 18.5 min p50 for aarch64 alone | P2 | M |
| R31.1.10 | The e2e suite (558 tests) runs on 2 workers in one job: 13–17 min | P2 | S |
| R31.1.11 | Infrastructure failures: Windows `install-action` (16 jobs), `setup-mold` (9), apt (8), Playwright's apt (2) | P2 | S |
| R31.1.12 | `memwatch.sh` watches and kills every `cargo-mutants` on the host, not only its own | P2 | S |
| R31.1.13 | `gates.sh` runs the test suite twice (`cargo test`, then `cargo llvm-cov`) and builds twice for `--locked` | P3 | S |
| R31.1.14 | Duplicated test helpers: isolated `git` (21 files), `until`/`wait_until` (9, with 5/10/20/60 s deadlines), the plugin `Service` fake (5), frontend `tick`/`settle` (12 files) | P3 | M |
| R31.1.15 | Tests that check less than their name says: `a_failed_accept_is_tried_again_after_a_pause`, `connect_reaches_our_own_service`, 141 `expect(getBy…).toBeDefined()` | P3 | S |
| R31.1.16 | `setup-rust` installs an unpinned bun, while every other job pins `.bun-version` | P3 | S |
| R31.1.17 | `scripts/spike/` runs the real `claude`, and stage 0 is long finished | P3 | S |
| R31.1.18 | `guard.py`: `git rebase` / `--force` match inside quoted text (a commit message) | P3 | S |
| R31.1.19 | `format.sh` runs `biome check --write` (lint fixes, not only format) and `cargo fmt --all` on every edit | P3 | S |

**In short.** Locally, the watch tests fail on every run because the Mac's `fseventsd` is saturated (R31.1.20). That is a host problem, and Stage 31's "flakes under load" read are mostly it, plus the `hog.sh` loops. On CI the flakes have causes in the tests: ETXTBSY (R31.1.1), an assertion with no wait (R31.1.3), a duplicate message (R31.1.7), whole-process timing (R31.1.6), and watch timeouts on a loaded runner. CI time is dominated by the mutants shards and the macOS release bundle. Its cache is over GitHub's limit because every branch writes caches nobody else can read (R31.1.2).

## 2. Test suites: time and flakes (local)

Run on 2026-12-11 between 08:22 and 09:45 (local time), after the `hog.sh` loops were stopped, with nothing else heavy running on the host (another agent's Claude sessions only). The load average was sampled every 10 s. Each suite ran in a fresh `HOME`/`TMPDIR`/`XDG_*` under `/var/tmp`.

| Suite | Command | Runs | Time per run | Load (1 min) during the runs | Result |
|---|---|---|---|---|---|
| Rust, the whole workspace | `cargo nextest run --workspace --no-fail-fast` (10 test threads, debug build) | 10 | 108–133 s (nextest's own timer; median 120 s) | mean 7–12, the suite's own; 19 in run 8 (an outside burst, max 35) | **every run red**: 12–17 of 2 348 tests failed |
| Frontend | `bun test` (as CI, without `--coverage`) | 10 | 59–63 s | 3–5 | **10 of 10 green**, 1 621 tests, 0 failures |
| E2E | `bunx playwright test -c e2e` (headless, Chromium and WebKit, 5 workers) | 3 (sampled: ~5 min each) | 4.9–5.3 min | mean 10–13 (the browsers' own), max 22 | **3 of 3 green**: 548 passed, 10 skipped (by browser or host), 0 flaky |

Run 7 of the Rust suite took 1 686 s of wall clock for 130 s of tests: the Mac slept during it (the 10 s load sampler shows gaps of 300 and 731 s). Its failures are counted like the others, and its timings are left out.

**What failed in the Rust runs.** Every failing test but two waits on a file watch (FSEvents):

| Failed in | Test |
|---|---|
| 10/10 | `files::tests::a_directory_that_becomes_ignored_loses_its_watch`, `files::tests::a_directory_removed_and_made_again_gets_a_new_watch`, `files::tests::both_strategies_count_the_same_changes`, `registry::tests::a_repository_made_or_removed_in_a_group_is_seen_but_not_its_files` |
| 9/10 | `files::tests::a_folder_in_no_repository_is_listed_with_an_empty_one`, `files::tests::a_folder_named_in_nfd_is_listed_watched_and_made_again` |
| 8/10 | `files::tests::ignored_trees_are_neither_listed_nor_watched`, `files::tests::a_renamed_directory_is_watched_under_its_new_name` |
| 7/10 | `files::tests::a_folder_renamed_by_case_alone…`, integration `files::a_watched_worktree_sends_its_files_after_every_change` |
| 6/10 | `files::tests::an_open_ignored_folder_is_listed_one_level_deep_and_watched`, integration `files::ignored_entries_show_and_an_open_ignored_folder_is_listed_and_watched` |
| 5/10 | integration `agents::a_new_log_reaches_the_app_without_a_request` |
| 4/10 | integration `registry::worktrees_added_or_removed_outside_hive_reach_the_app`, `session_watch::tests::a_log_written_is_seen_once_its_burst_is_over`, integration `folders::a_folder_project_holds_its_agents_and_git_init_makes_it_a_project` |
| 3/10 | integration `registry::only_the_current_spaces_projects_are_watched`, `projects::the_health_check_runs_no_git_while_the_window_is_hidden`, `comments::comments_follow_their_code_are_kept_and_go_with_the_worktree` |
| 2/10 | integration `groups::a_group_follows_its_folder…`, `projects::worktrees_carry_their_health`, `projects::the_menu_removes_and_renames_worktrees`, `registry::a_burst_of_worktrees_is_one_message`; `theme::folder::tests::the_watch_wakes_once_a_burst_of_changes_is_over_and_not_for_reading` |
| 1/10 | `theme::folder::tests::a_recursive_watch_sees_a_change_in_a_folder_inside`, integration `themes::the_themes_follow_their_folder_and_the_settings`, `projects::the_health_tick_runs_git_for_the_current_space_only…`, `terminal::a_terminal_echoes_within_the_load_test_bounds…` (run 7, just after the Mac woke) |

The two that are not watches are `projects::the_health_check_runs_no_git_while_the_window_is_hidden` (projects.rs:725, a count of git runs off by the tick in flight: a fixed `sleep(every)` at :721 is assumed to cover it) and the terminal load test.

**Why: `fseventsd` is saturated on this host, not the CPU.** `fseventsd` used 98–174% CPU in all 114 samples taken across the runs (p50 103%). It stayed at ~101% afterwards with no test and no build running and a 1-minute load of 3. A file watch's events then come late: the `files::` tests fail either with no event within `SOON` (5 s) or with a late echo inside a `NEVER` (600 ms) window (`!changes_but(...)`, files.rs:1268). Run alone (only the 62 `files::`/`registry::`/`theme::folder`/`session_watch` unit tests, 3 times, load ~4), 2–4 of them still failed each time, in 1–4 s. So the cause is the host's FSEvents service. The parallel suite and the CPU load are not it. On CI's fresh runners these tests hold. None of the `files::`, `registry::`, `theme::folder` or `session_watch` unit tests failed in any December run, on macOS or Linux. Of the integration tests above, only `groups::…` failed there (§4, 3 times, with `common.rs:281`'s 10 s timeout). The `hog.sh` loops of the 10th–11th were a separate, added load. Whether `fseventsd` was already saturated then is unknown, because it was not sampled. R31.1.20.

**The suites' time locally:** Rust 108–133 s for 2 348 tests (930 test-seconds, median per test summed), with the same tail as CI (§3): `a_plugin_that_hangs_anywhere…` 30.3 s and `floods_of_everything_a_teammate_may_send…` 15.0 s. Frontend 60 s for 1 621 tests (CI: 112 s on its 4 vCPU). `bun test` prints no per-test time outside CI, so §3's frontend table comes from CI's log.

## 3. Slowest tests (CI, Linux)

From the green `ci` run 48762340086 (`task/31.2m-plugin-hostile`, tip `b6b4eb3a`, 2026-12-11). Its `mutants / baseline` job runs the whole Rust suite with nextest (`[profile.mutants]`, 4 vCPU): **2 306 tests in 139 s wall, 482 test-seconds**. The 22 tests of 5 s or more hold 183 of those test-seconds (38%). By binary: `hive` lib 227 s, `hive::integration` 158 s, `hive-plugins` 80 s, `hive-app` 16 s, the rest under 1 s.

| s | Test |
|---|---|
| 30.4 | hive-plugins::process `hostile::a_plugin_that_hangs_anywhere_is_stopped_at_its_deadline_and_holds_only_its_own_calls` |
| 14.6 | hive::integration `terminal::a_terminal_echoes_within_the_load_test_bounds_while_another_floods` |
| 14.3 | hive `daemon::share::hostile::floods_of_everything_a_teammate_may_send_leave_the_owner_served` |
| 11.0 | hive-plugins::process `binary::a_guest_asleep_in_wasi_ends_its_call_in_time_never_a_crash` |
| 10.0 | hive `registry::tests::a_repository_whose_git_hangs_is_skipped_once_git_is_killed` |
| 10.0 | hive `projects::tests::a_hung_git_is_an_error_of_its_project_only` |
| 7.2 | hive::integration `watch::claude_that_sent_session_start_is_not_reported` |
| 7.0 | hive::integration `daemon::a_socket_and_lock_removed_while_the_service_runs_are_put_back` |
| 6.5 | hive-plugins `runtime::tests::a_guest_asleep_in_wasi_is_stopped_at_its_deadline` |
| 6.2 | hive::integration `terminal::a_flooded_terminal_waits_for_the_app_to_acknowledge_its_output` |
| 6.1 | hive-plugins::process `binary::a_plugin_that_hangs_is_stopped_and_its_process_stays` |
| 6.1 | hive::integration `watch::claude_without_hook_events_is_reported` |
| 6.1 | hive-app `tests::a_wsl_that_never_answers_keeps_the_saved_mode_or_asks` |
| 6.0 | hive::integration `agents::agent_states_follow_hook_events_and_terminal_silence` |

The suite's wall time is set by its tail, not by its total: the 30 s plugin-deadline test finishes last (2306/2306), alone for its last seconds. Most of the slow tests wait out a real deadline (a hung `git` killed at 10 s, a plugin's call deadline, terminal silence, the watch's 5–7 s grace). Each is the behaviour under test, so none is a finding by itself. Where a deadline is a constant, a test-only shorter deadline (as `HIVE_*` overrides already do for some) would cut seconds without changing what is checked. 28.5/32.x can pick them one by one.

**Frontend (`bun test`, same run's `frontend` job):** 1 621 tests in 146 files, **112 s**, 110 test-seconds. Slowest: `one long line parses in linear time in every Hive mode (30.1)` 12.2 s, `the production bundle loads the mock transport only on demand` 9.1 s (it builds the bundle), `numbers and texts are saved once typing pauses` 3.5 s, `an emptied default account name stays empty…` 2.6 s, `the projects section edits each project's scripts` 2.3 s, `the terminal's font is the theme's until set…` 2.2 s. Every other test is under 1.7 s.

**E2E (same job):** 558 tests on 2 workers, **17.3 min** (13.2 min p50 over 169 green jobs).

## 4. Flaky tests: what CI saw (2026-12-01 to 12-11)

Of 157 runs with a failed job, 36 went green on the same commit after a re-run or a manual dispatch: those are flakes for certain. The rest were mostly real (a branch's missed mutants or uncovered lines, later fixed by a new commit). The table names every test that failed in a job whose log says why, then whether it is a flake, and its cause.

| Test | Failed | Same-commit green | Where | Cause |
|---|---|---|---|---|
| frontend `projects show their worktrees with the service's names and paths` (Sidebar) | 9 | 7 | ci/frontend | most likely `main.test.tsx`'s mock transport left attached in the shared bun process; **fixed** by 515684db (its last failure, 2026-12-10 21:47 UTC, is before that commit) |
| `plugins::host::tests::frames_past_the_rates_end_it` | 7 | 2 | macos/test | **fixed** in 8b093441 |
| integration `terminal::a_terminal_echoes_within_the_load_test_bounds_while_another_floods` | 5 | 3 | ci coverage + baseline | a latency bound measured on a shared 4-vCPU runner (terminal.rs:619) |
| frontend `one long line is read in linear time…` (grammarPrisma) / `…parses in linear time…` (languages) | 4 | 2 | ci/frontend, macos | R31.1.6 |
| `daemon::share::tests::mentions_that_cannot_be_saved…` | 7 (5 baseline, 2 coverage) | 3 | ci | was fixed with the share mentions (515684db) |
| `daemon::share::tests::a_watcher_that_stops_reading_never_stalls_the_terminal…` | 3 | 0 | ci/baseline | share/tests.rs:3083; not reproduced (§2) |
| `code::a_file_opened_in_an_allowed_project_gets_its_server…` (integration) | 3 | 0 | ci + macos | a message order at code.rs:118 (each on a different commit of 31.x code work) |
| `groups::a_group_follows_its_folder_and_holds_its_own_agents` | 3 | 1 | ci | `common.rs:281` (`next` with no message in time: a watch event late) |
| `plugins::hive_plugin_dev_is_confirmed_in_the_app_and_read_again_on_each_edit` | 4 | 0 | ci | same `common.rs:281` timeout (10 s), a watched edit late |
| `gh::tests::a_token_is_given_only_when_usable…`, `gh::tests::switching_runs_gh_auth_switch…`, `gh::tests::an_identity_is_the_login…`, src-tauri `afplay_gets_the_volume…` | 4 | 2 | ci/coverage | **ETXTBSY**, "Text file busy (os error 26)" in each log: R31.1.1 |
| `code::discover::tests::settings_list_every_server…`, `…versions_are_a_first_line_clipped…` | 3 | 0 | ci/coverage, macos | a fake server's `--version` "failed": a script written then run in the same process (the ETXTBSY class, R31.1.1), and a 30 s `sleep` script raced by the hang limit |
| `daemon::share::hostile::a_reconnect_storm…` | 1 | 0 | ci/coverage | R31.1.3 |
| `plugins::a_plugin_in_use_has_its_commands_bound…` (integration) | 2 | 1 | ci, macos | R31.1.7 |
| `turns::the_diff_since_an_agents_last_turn…` (integration) | 1 | 1 | ci/coverage | turns.rs:64, a watched change late |
| `daemon::plugins::tests::a_plugins_log_is_shown_as_text…` | 2 | 0 | ci | one commit of 31.2 work |
| `statusline::a_sigterm_ends_the_users_statusline_and_prints_nothing` | 1 | 0 | macos | once |
| coverage of `files.rs` (1 line of 65 049) | 2 | 1 | ci/coverage | R31.1.5 |
| coverage of `theme/folder.rs` (1 line) | 1 | 0 | macos | an FSEvents-only path, the same class as R31.1.5 |

The integration tests waiting in `common.rs:281` (`next`, `TIMEOUT` 10 s) fail when a watcher's event arrives after 10 s on a loaded runner. It is the same family as the local FSEvents flakes, seen on Linux's inotify too.

Not flakes (one commit's real failure, gone with the next): `binary::its_address_space_is_capped_on_linux`, the `hive-plugins` `runtime::`/`serve::` tests of 2026-12-11 04:01, the Windows `plugins::` tests of 2026-12-08, `the_app_messages_fixture…`.

**Infrastructure flakes** (R31.1.11): Windows `taiki-e/install-action` "bash startup failure" (actions/partner-runner-images#169) in 16 jobs, 10 of them green on re-run (it needed 3 re-dispatches on 2026-12-11). `rui314/setup-mold` failed in 9 shard jobs, apt (`setup-rust`, exit 100) in 8, and `playwright install --with-deps` in 2 (both green on re-run). One `setup-rust` got an HTTP 504.

## 5. CI time per workflow

Wall time from the run's creation to its end, queue included, over green runs that ran code jobs (a docs-only run takes under a minute and is left out). "Runner minutes" adds up every job of the run.

| Workflow | Wall p50 | Wall p90 | Runner min p50 | Runner min p90 | Runs since 12-01 (ok / fail / cancelled) |
|---|---|---|---|---|---|
| `ci` | 27.9 min | 58.9 min | 110 | 373 | 103 / 90 / 49 |
| `macos` | 29.8 min | 52.2 min | 40.5 | 59.8 | 125 / 65 / 43 |
| `windows` | 4.8 min | 12.6 min | 4.1 | 6.5 | 180 / 30 / 8 |
| `release` | 31.4 min | 39.4 min | 45 | 60 | 6 / 0 / 0 |
| `mutants-full` (weekly) | 169 min | — | 2 760 | — | 2 green of 4 |

In the last week of November `ci` took 14 min p50 and `macos` 19 min. Both grew with Stage 31: `hive-plugins` (wasmtime) entered the bundle and the mutants.

**Jobs (green, p50 / p90 minutes):**

| Job | p50 | p90 | Note |
|---|---|---|---|
| ci `mutants / shard` | 18.3 | 27.8 | 1 031 shard jobs; **61% of `ci`'s runner time**; queue p90 11.8 min (the 20 concurrent jobs of the free plan, shared by every agent's branch) |
| ci `frontend` | 16.1 | 19.5 | e2e 13.2, `bun test --coverage` 1.5, Playwright install + apt ~1 |
| ci `windows` | 12.2 | 15.7 | release `hive` 9.8 + the NSIS installer |
| ci `remote` / `multiplayer` | 6.6 / 2.5 | 9.1 / 5.0 | |
| ci `mutants / baseline` | 4.7 | 7.3 | the suite 1.6 |
| ci `coverage` | 4.4 | 7.5 | llvm-cov 2.8 |
| ci `linux-remote / build` (×2) | 4.0 | 4.8 | |
| ci `rust` | 2.7 | 6.1 | |
| macos `bundle` | 23.5 | 39.7 | release aarch64 18.5 (with `hive-plugins`; 9.8 without), then x86_64, then `tauri build` 10.5 |
| macos `test` | 11.9 | 19.4 | llvm-cov 5.7, `bun test` 1.8, scripts 1.2 |
| windows `test` | 4.1 | 6.5 | |

**The critical path.** For `ci` it is `changes` → `mutants / plan` → `baseline` (4.7) → the shards (18.3), about 24 min plus queueing. For `macos` it is `linux-remote` (4) → `bundle` (23.5), about 28 min. Both are about the same, so shortening one alone saves little wall time: R31.1.8 and R31.1.9 go together.

**Cache.** The repository's Actions cache holds **10.46 GB** in 16 entries, over GitHub's 10 GB limit, so the least recently used entries are evicted. Task branches hold 5.7 GB of it: `bundle-Darwin` 1.3 GB ×2, `test-Darwin` 1.06, `windows` 0.85, `remote-ci` 0.51, `mutants-baseline` 0.66. A branch's cache can be read only by that branch, while a branch can read `main`'s. `main` has no `bundle-Darwin`, `windows` or `mutants` cache at all (R31.1.2).

## 6. Findings

### R31.1.20 `fseventsd` saturated on the host (P1, for the human)

- **Where:** the Mac, not the repository. It touches every local gate run that runs the watch tests (`gates.sh`, an agent's `cargo test -p hive`).
- **What:** `/System/Library/.../fseventsd` holds ~100% of a core continuously, also with no build or test running (uptime 26 days). Watch events reach Hive's watchers late, so the tests that wait for an event (5 s) or for none (600 ms) fail. 12–17 tests failed per run in 10 of 10 local runs (§2), and 2–4 of the 62 watch unit tests failed even when run alone.
- **Evidence:** §2 (114 samples, p50 103%; ~101% at load 3 with nothing running). The same tests pass on CI's macOS and Linux runners. That makes "fails locally under load, passes alone" in Stage 31's reports mostly this, together with the `hog.sh` loops.
- **Proposed change:** the human restarts `fseventsd` (a reboot, or `sudo killall fseventsd`) and the local runs are measured again. If it comes back, find its client (`sudo fs_usage -w -f filesys` shows who writes; many worktrees' `target/` folders under Spotlight are a likely source, and `mdutil`/Spotlight privacy can exclude them). For the gates: `gates.sh` could print `fseventsd`'s CPU before the tests and warn above ~50%, so a red watch test is read correctly. No test is changed: their windows are the behaviour (§4's CI data shows they hold on a healthy host).
- **Risk:** none. **Effort:** S. **Behaviour:** same.

### R31.1.1 ETXTBSY: scripts written and run inside a multithreaded test process (P1)

- **Where:** `crates/hive/src/gh.rs:401` (`Fake::new`: `std::fs::write` then `set_permissions` 0o755), `src-tauri/src/tests.rs:4739` (`afplay_gets_the_volume…`, 30 lines above a test of the same file that has the workaround), `crates/hive/src/code/discover/tests.rs:11` and `:135`, and the same pattern in about 48 files (`grep -rl 'from_mode(0o7'`: 56 places). The three different workarounds that exist: a retry loop (`crates/hive/src/wrapper.rs:509–525`), writing through a child `sh` (`src-tauri/src/tests.rs:871–880`), and `cp` (`src-tauri/src/tests.rs:4769–4778`).
- **What:** a test writes a fake program and runs it. Meanwhile another test thread of the same process forks a child, which inherits the write descriptor until it execs, so `execve` fails with ETXTBSY (Linux).
- **Evidence:** "Text file busy (os error 26)" in 4 failed `ci/coverage` logs (gh ×3, afplay ×1), 2 of them green on re-run. `cargo llvm-cov` runs `cargo test` (one process, many threads), which is why only `coverage` and macOS' llvm-cov see it. nextest (the mutants baseline) runs one process per test and never does.
- **Proposed change:** one shared test helper, `write_program(path, text)`, which writes through a child process (the src-tauri way) or retries `ExecutableFileBusy` (the wrapper way). Every test that writes a program uses it. A clippy `disallowed-methods` entry cannot tell test scripts apart, so a short note in the test-writing guidance keeps new tests on it.
- **Risk:** low, test code only. **Effort:** M (many files, mechanical). **Behaviour:** same.

### R31.1.2 Caches: only `main` should save them (P1)

- **Where:** `.github/actions/setup-rust/action.yml:33–36` (`save-if: inputs.cache-save`, "true" by default), the `Swatinem/rust-cache` steps of `macos.yml:71,152`, `ci.yml:382,404`, `windows.yml:67` and `linux-remote.yml:45`.
- **What:** every task branch saves every job's cache (up to 1.3 GB each), and no other branch can read it. The total is over the 10 GB limit, and GitHub evicts the least recently used entries, `main`'s among them. On `main` the mutants profile is built only by the weekly `mutants-full` run (`ci.yml`'s `mutants.yml` stops at `plan` on `main`), and that entry is evicted long before the next week. So a branch's first baseline builds the mutants profile from nothing.
- **Evidence:** §5 cache listing (10.46 GB, 5.7 GB on two task branches, no `bundle`/`windows`/`mutants` entry on `main`).
- **Proposed change:** `save-if: ${{ github.ref == 'refs/heads/main' }}` on every rust-cache, so branches restore `main`'s and save nothing. A step on `main` builds the mutants profile (`cargo nextest run --workspace --cargo-profile mutants --no-run`) and saves its cache, with no test run, so nothing about the mutants gate changes.
- **Risk:** a branch that changes `Cargo.lock` builds its new crates every run until it merges. That is the same as today's first run. **Effort:** S. **Behaviour:** same (no gate changes).

### R31.1.3 `a_reconnect_storm…` asserts without waiting (P2)

- **Where:** `crates/hive/src/daemon/share/hostile.rs:642`.
- **What:** after `second.closed()` and `lab.calm.closed()` the test asserts `lock(&state.share.guests).is_empty()` at once. The seats are released by each connection's task after its socket closes, so that can come later than the client seeing the close. The same test waits for the same condition with `eventually` at line 623.
- **Evidence:** failed once in `ci/coverage` (2026-12-10, `assertion failed: lock(&state.share.guests).is_empty()`). Not reproduced locally (§2).
- **Proposed change:** `eventually(|| lock(&state.share.guests).is_empty()).await`. The assertion stays as strong (it must still become empty within the 10 s `TIMEOUT`).
- **Risk:** none. **Effort:** S. **Behaviour:** same.

### R31.1.4 `browser_cleanup` test leaks a 30 s `sleep` (P2)

- **Where:** `crates/hive/src/browser_cleanup.rs:82–89` (`group_leader`: `sh -c "sleep 30; :"`), `:163` (`stranger.kill()`).
- **What:** the stranger is killed by its pid, which is the `sh` alone. Its `sleep 30` lives on with the test's stdout and stderr, and nextest reports the test as leaky. (`left` is killed by its process group by the code under test, so its `sleep` goes.)
- **Evidence:** `1 leaky` in each of the 20 CI baseline logs read and in 10 of 10 local runs, always `LEAK … browser_cleanup::tests::a_left_browser_ends_its_profile_goes_and_a_stranger_stays`.
- **Proposed change:** end the stranger by its group (`killpg`), or give `group_leader` `Stdio::null()` outputs. The assertions stay.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

### R31.1.5 A `files.rs` line covered only when a timing allows (P2)

- **Where:** `crates/hive/src/files.rs:638` (`update(|ops| watcher.update_paths(ops)…, stray)`), exercised only by `files::tests::a_folder_swapped_for_a_link_out_of_the_worktree_is_neither_listed_nor_watched` (`:904`).
- **What:** `update` calls its closure only for a non-empty batch (`while !ops.is_empty()`). `stray` is "the watcher's keys now, minus those before and those kept", so it is empty whenever the watcher's key set does not yet show the watch made through the link. When it is empty the closure never runs, and its one line (a closure counts as a function for llvm-cov) is uncovered.
- **Evidence:** CI run 48720113646 (job 149764246558, 2026-12-11, green on re-run): `files.rs` 1 230 of 1 231 lines, 169 of 170 functions. TOTAL showed 100.00% (65 048 of 65 049, rounded) but `--fail-under-lines 100` failed. The coverage artifact shows the only function with no hits in any instantiation starts at 638:26. The same file failed the same way on 2026-12-08 (job 147897754714). Why the key set lags is not proven: inotify's watch table in `notify` is filled by its event-loop thread, which is the likely cause.
- **Proposed change:** make the race deterministic in the test, not the product. The test can drive the swap so a stray key is certain (e.g. check `keys(&watcher)` holds the link's key before the hook returns), or the code can apply `update` for the swapped case through a path the test reaches every time. Then measure it (llvm-cov 10× on Linux).
- **Risk:** low. **Effort:** M (needs a Linux reproduction first). **Behaviour:** same.

### R31.1.6 Frontend timing tests measure more than the code under test (P2)

- **Where:** `src/viewer/grammarPrisma.test.ts:240–270`, `src/viewer/languages.test.ts:391–413` (`process.cpuUsage`), `src/viewer/diagnostics.test.ts:89–106` (`performance.now`).
- **What:** `process.cpuUsage()` is the whole process' CPU time: JavaScriptCore's concurrent GC and JIT threads count in it. A JIT compile or a GC mark landing in the long line's three runs pushes the ratio over 24. The short line often takes less than the 0.5 ms floor, so the floor is the denominator. `diagnostics` times wall-clock, where any preemption counts. Its 50 000 diagnostics allocate enough to trigger a GC inside the timed region.
- **Evidence:** 4 CI failures of the two `linear time` tests (2 green on re-run). Locally they passed 10 of 10 at a load of 3–5 (§2), so they fail only on a busy machine (a CI runner, or Stage 31's loaded host), where the helper threads get more of the measured time.
- **Proposed change:** keep the ratio checks (they catch quadratic code). Measure the work, not the process: warm up once before timing (so the JIT tier-ups happen before), time a batch of N calls so the short side is well above the floor, and `Bun.gc(true)` before each timed pair. Bounds stay as they are (24×, 40×).
- **Risk:** low. **Effort:** S. **Behaviour:** same (D31.2: no assertion loosened).

### R31.1.7 `a_plugin_in_use_has_its_commands_bound…`: two `settings` at the handshake (P2)

- **Where:** `crates/hive/tests/integration/plugins.rs:252–295`. The service sends `settings` at the handshake (`crates/hive/src/daemon/app.rs:422`) and again when the plugins' background read changes the catalog (`crates/hive/src/daemon/mod.rs` ~1340–1370).
- **What:** the loop at :278 reads `settings` until the problems settle, then sends `SetSettings` and reads "the" next `settings` (:293). If the catalog's second `settings` comes after the loop left, the test reads that one instead of the save's answer.
- **Evidence:** 2 failures (one green on re-run). Read from the code, not reproduced.
- **Proposed change:** in the test, read until the `settings` that carries the normalised keymap (as the loop above does for the problems). The other option is a product change that sends one `settings` per change; that changes no rule, but it is the service's protocol, so the human picks.
- **Risk:** low. **Effort:** S. **Behaviour:** same (test-side fix).

### R31.1.8 The mutants shards: 61% of `ci`'s runner time (P2)

- **Where:** `.github/workflows/mutants.yml:102–139`, `.github/actions/setup-rust/action.yml:20–40`.
- **What:** each shard installs apt packages (WebKitGTK, fish, zsh), bun, the toolchain and mold, and builds the frontend. That is ~1 min p50 and 3 min p90 of setup per shard, ×1 031 shard jobs in 10 days. 25 mutants per shard make a shard 18 min p50. At most 20 jobs run at once, so on a busy day the shards queue behind each other (queue p90 11.8 min).
- **Proposed change (each for the human, none drops a mutant):**
  1. The apt packages from a cache (e.g. `awalsh128/cache-apt-pkgs-action`, a new action, so it needs approval as a dependency), or a container image with them.
  2. The built `dist/` passed from `baseline` to the shards as an artifact instead of `bun install && bun run build` in each.
  3. With R31.1.2, the shards restore a warm `mutants` cache from `main`.
  4. `MUTANTS_PER_SHARD` tuned against the queue: fewer, longer shards when several branches run at once.
- **Risk:** low. **Effort:** M. **Behaviour:** same.

### R31.1.9 The macOS bundle builds in series (P2)

- **Where:** `.github/workflows/macos.yml:158–166`.
- **What:** `cargo build --release` of `hive` and `hive-plugins` for aarch64 (18.5 min p50 since `hive-plugins` joined, 9.8 min before), then for x86_64, then `tauri build` (10.5 min). All on one runner, with the release profile's LTO and one codegen unit.
- **Proposed change:** two jobs, one per architecture (each building its `hive` and `hive-plugins`), uploading their binaries, then the bundle job `lipo`s them. The wall time drops by about one architecture's build (~8–10 min). The runner minutes stay about the same. The release profile stays as it is, because the bundle check must build what ships.
- **Risk:** macOS runners count against a smaller concurrency limit; check it with the human's plan. **Effort:** M. **Behaviour:** same.

### R31.1.10 E2E in one job on 2 workers (P2)

- **Where:** `.github/workflows/ci.yml:100–130`, `e2e/playwright.config.ts`.
- **What:** 558 tests run on Playwright's default of half the runner's 4 vCPU (2 workers). That takes 13–17 min, the second longest job. The same suite on 5 workers takes 5 min locally (§2), with no flake in 3 runs.
- **Proposed change:** a matrix over Playwright's `--shard=k/3`. The `load` and `tree-perf` projects stay together in one shard of their own (they time things and run alone). Cache `~/.cache/ms-playwright` by the Playwright version.
- **Risk:** the timing projects must not share a runner with other specs. **Effort:** S. **Behaviour:** same.

### R31.1.11 Infrastructure failures cost re-runs (P2)

- **Where:** `windows.yml:64`, `macos.yml:68`, `mutants-full.yml:65,104` (`taiki-e/install-action`); `mutants.yml:88,111` (`setup-mold`); `setup-rust` apt.
- **What / evidence:** §4: 16 + 9 + 8 + 2 job failures in 10 days, each needing a re-run or a dispatch.
- **Proposed change:** retry the setup steps only, never a test. For example, a second `install-action` step run `if: failure()` of the first (Windows), `apt-get` with `-o Acquire::Retries=3`, and `setup-mold` replaced by a cached mold, or the shards built without mold (they link once).
- **Risk:** none for the gates (setup only). **Effort:** S. **Behaviour:** same.

### R31.1.12 `memwatch.sh` acts on every `cargo-mutants` of the host (P2)

- **Where:** `scripts/memwatch.sh:33,38,43`, `scripts/gates-lib.sh:41–47`.
- **What:** the watchdog finds its process with `pgrep -x cargo-mutants` and stops it with `pkill -x cargo-mutants`. With agents running `gates.sh` in parallel worktrees, one gate's low-memory stop kills every other agent's mutants run. Its "exit when none is left" also waits for the other agents' runs, so a `gates.sh` hangs until theirs end.
- **Proposed change:** watch the pid `gates-lib.sh` started (`cargo mutants … & pid=$!`, then `memwatch.sh --pid`) and stop that process' group only.
- **Risk:** low (`test-scripts.sh` covers memwatch; its cases move to the pid). **Effort:** S. **Behaviour:** same for one run, and correct for parallel ones.

### R31.1.13 `gates.sh` runs the suite twice (P3)

- **Where:** `scripts/gates.sh:25–27,38`.
- **What:** `cargo test --workspace` runs every test, then `cargo llvm-cov --workspace` runs them all again instrumented. `cargo clippy` without `--locked` is followed by a separate `cargo check --locked`. CI does neither: `ci.yml` runs llvm-cov plus `cargo test --doc`, and clippy with `--locked`.
- **Proposed change:** as CI does: `cargo clippy --locked` (drop the separate check) and llvm-cov (its test run fails the gate as `cargo test` would) plus `cargo test --workspace --doc`. Every gate of CLAUDE.md still runs. The `test` line of the output becomes llvm-cov's, and CLAUDE.md's gate list would say so.
- **Risk:** the human's call (CLAUDE.md lists `cargo test --workspace` as a gate of its own). **Effort:** S. **Behaviour:** same.

### R31.1.14 Duplicated test helpers (P3)

- **Isolated git** (`git -C dir -c user.name=t -c user.email=t@t`, `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1`, assert success) is written out in 21 files. Among them: `crates/hive/src/commit/tests.rs:8`, `checkout/tests.rs:24`, `plugins/install/tests.rs:828`, `workflows/tests.rs:155`, `tests/integration/plugins.rs:823`, and `run_git` in `files.rs:1078` and `registry.rs:268`. The copies drift: some return stdout, some do not, some print the output on failure.
- **Polling:** `until`/`wait_until`/`eventually` is written 9 times, with deadlines of 5 s (`daemon/share/tests.rs:8`), 10 s (`tests/integration/common.rs:540`, `share/testing.rs`), 20 s (`plugins/host/tests.rs:133`, `daemon/plugins/tests.rs:530`, `daemon/plugins/views/tests.rs:138`) and 60 s (`hive-plugins/tests/process/binary.rs:91`). The 5 s one is the tightest in the crate, so it is the first to fail on a loaded runner.
- **The plugin `Service` fake:** its 8 methods are implemented 5 times (`plugins/host/tests.rs:845,890`, `plugins/calls/tests.rs`, `hive-plugins/tests/process/{binary,hostile}.rs`), most returning nothing.
- **Frontend:** `tick` (`setTimeout 0`) and `settle` (10 ticks) are defined in 12 test files (`menu`, `quit`, `drop`, `notify-click`, `tray-click`, `transport/mock*`, `ui/dialogs`…), with `type` and `NO_ENV` copied among them. `test/` already holds shared helpers (`test/transport.ts`, `test/storage.ts`).
- **Proposed change:** a `#[cfg(test)] mod testing` in `hive` (isolated git, one `until` with one deadline constant, a `NullService` whose methods the fakes override), and `test/settle.ts` for the frontend. Each copy is replaced only where it is identical, and no assertion changes.
- **Risk:** low. **Effort:** M. **Behaviour:** same.

### R31.1.15 Tests that check less than their name says (P3)

No test without any assertion was found. Every one of the 1 506 frontend `test()` bodies calls `expect`. 22 Rust tests have no `assert` of their own, and each checks through a helper (`round_trip`, `login_shell_runs_with_hive_first`, `logged`), `unwrap`, or a `timeout(...).unwrap()` that fails on a hang. Three do check less than their names promise:
- `crates/hive/src/daemon/share/tests.rs:629` `a_failed_accept_is_tried_again_after_a_pause` checks the second accept and not the pause. Removing `ACCEPT_RETRY`'s sleep (`share.rs:709`) would pass, and cargo-mutants does not delete statements. Proposed: a paused tokio clock, asserting no second accept before `ACCEPT_RETRY`.
- `crates/hive/src/paths.rs:641` `connect_reaches_our_own_service` only connects. "our own" (the owner check) is tested elsewhere or not at all: worth a look in 32.x.
- 141 `expect(screen.getBy…(…)).toBeDefined()` in the frontend. `getBy` throws when nothing matches, so the `expect` can never fail. The check is real, but it reads as an assertion that is not one. Proposed: let the `getBy` stand alone, or use `toBeInTheDocument`-style checks where the element's state matters. Style only, so a P3.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

### R31.1.16 `setup-rust` installs bun unpinned (P3)

- **Where:** `.github/actions/setup-rust/action.yml:37`, with no `bun-version-file`, while every other `setup-bun` pins `.bun-version` (1.4.3).
- **What:** the Rust jobs build `dist/` with the newest bun while the frontend job tests with 1.4.3, so a bun release can break every Rust job at once.
- **Proposed change:** `bun-version-file: .bun-version`, plus the bun install cache the frontend job already has.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

### R31.1.17 `scripts/spike/` (P3)

- **Where:** `scripts/spike/{dogfood,setup,run,record-gh,gaps,mark,lib}.sh`, from TODO 0.12.
- **What:** stage 0's hooks spike. It runs real Claude Code sessions (`claude` with `haiku`), which CLAUDE.md forbids agents to do, and is Linux-only. Nothing references it any more, and `test-scripts.sh` does not test it.
- **Proposed change:** delete it (git keeps it), or move it under `docs/history/` with a note that it is not to be run.
- **Risk:** none. **Effort:** S. **Behaviour:** same.

### R31.1.18 `guard.py` matches inside quoted text (P3)

- **Where:** `.claude/hooks/guard.py:22–24`.
- **What:** `\bgit\s+rebase\b` and `\bgit\b[^;&|]*\s--force\b` search the whole command line, so a `git commit -m "… never git rebase …"` or a `grep -- "--force"` after `git` is blocked. It errs on the safe side, so it costs a rephrase, never a broken rule. The harness' worktree check meanwhile refuses commands that merely name `.github` or contain `git` in a pattern (seen during this audit), which is the same kind of false positive.
- **Proposed change:** leave it as it is. If it bites often, skip quoted strings before matching (a `shlex` split), with cases in `test_guard.py`.
- **Risk:** a looser guard. **Effort:** S. **Behaviour:** same.

### R31.1.19 `format.sh` (P3)

- **Where:** `.claude/hooks/format.sh:9,14`.
- **What:** `cargo fmt --all` reformats the whole workspace on each `.rs` edit (cheap, but it touches files the agent did not edit when a merge left them unformatted). `biome check --write` applies biome's safe lint fixes, not only formatting, so an edit can change code the agent did not write (e.g. an import order or an unused variable's fix).
- **Proposed change:** `cargo fmt -- <file>` (rustfmt on the edited file, with its crate's edition from `rustfmt.toml`/the manifest) and `biome format --write` plus `biome check` without `--write` in the gates. Or leave it: the gates run the same checks.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

## 7. Scripts and hooks reviewed with no finding

- `scripts/ci.sh`: bounded waits (30 tries for a run to appear, 240 polls of 2 min), branch checks, the token passed per command; tested with a fake `gh`.
- `scripts/release.sh`, `release-notes.sh`, `linux-smoke.sh`, `energy.sh`, `macos-bundle.sh`: covered by `scripts/test-scripts.sh` (fake `cargo`, `gh`, `hive`, scratch repositories, temporary HOME).
- `scripts/second-launch.sh`: runs only on macOS CI (it opens the app's window there). Bounded loops, temporary HOME, kills both launches on exit.
- `scripts/mac-dev.sh`, `mac-dev-runner.sh`, `win-dev.sh`, `build-terminal-font.sh`: the human's tools, not gates. They are untested, which is acceptable for what they do.
- `.claude/hooks/test_guard.py` runs in `ci.yml`'s `rust` job and in `gates.sh`.
- `.github/workflows/mutants-full.yml` (weekly, skips an unchanged `main`), `audit.yml`, `release.yml`: no time finding. The weekly full run takes 2 760 runner minutes (shards p50 131 min), off the working day.

## 8. What could be cached or skipped safely (no gate removed)

| What | Saves | Finding |
|---|---|---|
| Caches saved only on `main`, a mutants cache built on `main` | warm builds on every branch; stops evicting `main` | R31.1.2 |
| apt packages and `dist/` for the shards | ~1 min × every shard job | R31.1.8 |
| Bundle per architecture in parallel | ~8–10 min of `macos`' wall time | R31.1.9 |
| E2E sharded, Playwright browsers cached | ~8–10 min of the `frontend` job | R31.1.10 |
| Setup steps retried | the re-runs of §4's infra failures | R31.1.11 |
| `gates.sh`: one suite run, clippy `--locked` | one full test run and one build per local gate run | R31.1.13 |

Already in place and kept: docs-only branches run no gate job; `windows`, `remote`, `multiplayer` and the bundle run only when their files change; the weekly full mutants run skips a `main` it already tested; on `main` no mutant runs (its commits come from tested branches).

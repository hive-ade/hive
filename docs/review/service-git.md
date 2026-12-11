# Review 32.2: the service's git, files and remote parts

Task 32.2 (`TODO.md`). This is an audit (D31.1): it changed no product code, test, script or workflow. The human accepts or refuses each finding at 32.7. Each finding keeps every rule of `docs/hive.md` and every existing test, unless it says "changes" (D31.2, D31.4).

- **Commit audited:** `508f8696` (`main`, Hive 0.36.0, 2026-12-11).
- **Machine:** Apple M5 (10 cores), 24 GB, macOS 27.2.1. Apple git 2.54.0 (Apple Git-157; the service runs the `xcrun -f git` binary directly, D18.3). Python 3.9 (`/usr/bin/python3`) for the throwaway client.
- **Scope:** worktrees (`worktree.rs`, `worktree_store.rs`, `review.rs`, `cow.rs`), git (`git.rs`, `health.rs`, `registry.rs`, `projects.rs`), the checkout and GitHub (`checkout.rs`, `gh.rs`, `pulls.rs`, `actions.rs`, `workflows.rs`, `commit.rs`, `offers.rs`), changes and diff (`changes.rs`, `seen.rs`, `snapshot.rs`, `comments.rs`' git use), files (`file.rs`, `files.rs`, `search.rs`, `table.rs`, `table_edit.rs`, `workbook.rs`), scripts (`scripts.rs`, `scripts/repo.rs`), spaces (`spaces.rs`), the handlers of all of these in `daemon/`, and the SSH remote of Stage 26 (`src-tauri/src/remote.rs`, `bridge.rs`, `ring.rs`).
- **Method:** the code was read with the approved skills `rust-best-practices` (errors, ownership and copies, async) and `sharp-edges` (limits and timeouts, silent failures). Three read-only sub-reviews covered (a) files, viewer, search and tables, (b) worktrees, commit, review and snapshots, (c) the SSH remote and GitHub. Their findings were spot-checked against the code before they went in here (the lines quoted below were read again). Process counts and timings are measurements (§2). Every measurement ran in a throwaway `HOME`, `TMPDIR`, `XDG_*` and `HIVE_HOME` under `/private/var/tmp`. Nothing ran against the real environment, the real `claude`, the real `gh` or GitHub, and no window was opened. The throwaway scripts stayed in the session's scratchpad.
- **Load:** other agents built and tested on the host throughout. Each timing has its 1-minute load average next to it (3.2–10.7). The process **counts** do not depend on load.
- **Not repeated here:**
  - performance.md's hot spot 1 (a refresh checks the worktrees one after another): cited where it matters.
  - tooling.md's R31.1.20 (`fseventsd` saturated on this host) and R31.1.5 (`files.rs`' `stray` coverage line).
  - 32.1's R32.1.2 (`projects::holder` resolves every worktree's real path on each call).

## 1. Summary

| Id | Finding | Priority | Effort |
|---|---|---|---|
| R32.2.1 | Health runs `log -1` and `rev-list` in every worktree. One `for-each-ref` per repository answers both: 51 of the 87 git processes of a refresh, 469 ms → 18 ms | P1 | M |
| R32.2.2 | 33 of 43 git calls have no time limit, among them the Changes panel's, the files watch's and `worktree add` under the `changing` lock. One hung git freezes the panel, or every worktree change, for good | P1 | M |
| R32.2.3 | Adding or removing a project, or renaming a space, runs the whole space's health a second time (`add_project`: 176 processes instead of 87) | P2 | S |
| R32.2.4 | One registry change or worktree hook re-lists every project and checks every worktree of the space (91 processes for one `git worktree add`) | P2 | M |
| R32.2.5 | Merge, ready, close and an issue's worktree hold the `changing` lock across `gh` and `git fetch` network calls | P2 | S |
| R32.2.6 | `gh auth token` runs before every `gh` call and `git config` before every step: a merge is 9 processes, a workflow run 14–22 | P2 | M |
| R32.2.7 | Search reads up to 16 MiB of `git grep` to keep 1 000 matches and turns into an error past it (67.8 MB measured). Searches are never cancelled | P2 | S |
| R32.2.8 | `worktree_store` reads a bad `seen.json` / `comments.json` as empty, then the next save overwrites every other worktree's data | P2 | S |
| R32.2.9 | A remote that never answers `hello` stays "connecting" for good, and Reconnect does nothing then | P2 | S |
| R32.2.10 | Workbooks: a global std `Mutex` is held while the reader child runs (up to 30 s), each waiter parked in `block_in_place` | P2 | S |
| R32.2.11 | `open_file` and `open_table` redo all their work after every change burst, even when the file did not change (3–5 git runs, a CSV of up to 64 MiB, a workbook child) | P2 | M |
| R32.2.12 | Each change burst asks git where the snapshot store is and reads `turns.json`; read-only snapshot calls also read the filter config | P3 | S |
| R32.2.13 | Untracked files are read whole to count their lines at every refresh and tick (150 MiB per refresh measured) | P3 | S |
| R32.2.14 | `comments.json` and `seen.json` (up to 4 and 3 MiB) are read and parsed again on every change burst | P3 | M |
| R32.2.15 | `mark_seen` computes the files' identities twice: 10 git processes where 6 do | P3 | M |
| R32.2.16 | Copies on hot paths: an opened file copied ~4 times, the files listing filled twice, "serialize to measure" in nine places | P3 | S |
| R32.2.17 | Duplicated git plumbing: three process runners, three blob lookups, two `diff --raw` parsers, four JSON stores, three remote environments | P3 | M |
| R32.2.18 | GitHub: the cache flow is copied between pulls and actions, and a list asked while a fetch runs never gets an answer | P3 | M |
| R32.2.19 | Errors that mislead or lose context: any git failure reads "No remote…", unreadable `gh` output reports an old run as the new one | P3 | S |
| R32.2.20 | Blocking work in async code: `RunWorkflow` sleeps on a runtime worker, the remote upload reads the whole build with `std::fs`, a stat per watch event | P3 | S–M |
| R32.2.21 | An `ssh` that cannot start is retried every 30 s forever, as if the network failed | P3 | S |
| R32.2.22 | Module boundaries: `file.rs` (seven jobs), `daemon/mod.rs` (2 617 non-test lines), `pulls.rs` as the de-facto GitHub module | P3 | M |
| R32.2.23 | Dead code: public items only tests call | P3 | S |
| R32.2.24 | `changes` is sent whole after every burst and `files` after every listing change. Neither can be skipped without a protocol change (32.3's note) | P3 | M |

**In short.**
- **Process count.** The service's cost is the number of git processes, nearly all of them short and run one after another. A refresh of 26 worktrees starts 87 processes and the 30 s health tick 86 (§2). R32.2.1 removes 51 of them with no change in what the app sees; together with performance.md's hot spot 1 (run them side by side) a refresh goes from ~0.7 s in series to a fraction of it. Several requests also redo a whole space's health they just computed (R32.2.3, R32.2.4).
- **Robustness.** 33 of the service's 43 git calls have no time limit, among them every call of the Changes panel and the files watch, and `worktree add` / `remove` under the lock every worktree change waits on (R32.2.2). The health check of the same commands already has one. A hung filter driver or network drive therefore freezes the panel, or all worktree updates, with no error.

## 2. How often git and `gh` run (measured)

### Setup

- **Service:** `hive daemon` of this commit (release build), in a throwaway `HOME`, `TMPDIR`, `XDG_*` and `HIVE_HOME` under `/private/var/tmp/h32`.
- **Client:** a throwaway Python script speaking the app's frames: `hello`, then the requests below, as the app sends them.
- **Repository:** `service_perf`'s `refresh` shape:
  - 500 files in 25 folders, one commit;
  - **25 linked worktrees** under `.claude/worktrees/` (26 with the main one), each one commit ahead;
  - every third worktree with a modified and an untracked file;
  - an `origin` on github.com.
- **Shims:**
  - `git` and `gh` on the service's `PATH` were shims that log their parent pid and arguments. The `git` shim then execs Apple's git.
  - `gh` was a fake answering `auth status`, `auth token` and `api graphql` (with `crates/hive/tests/fixtures/gh/pr-search.json`), so GitHub was never reached.
  - Only processes whose parent is the service are counted.
- **Health interval:** `HIVE_HEALTH_INTERVAL_MS` was 600 000 for the per-request counts, so no tick ran inside them, and 10 000 for the tick count.
- **Timings:** taken without the shims, since each shim costs a `sh`.

| Step (what the app sends) | git / gh processes | Which | Time (load) |
|---|---|---|---|
| `list_projects` (Refresh worktrees; every new app or reload) | **87** | `worktree list` 1; per worktree `log -1` 26, `status` 26, `rev-list --left-right` 25; `diff --numstat` 9 (the dirty ones) | 669–897 ms (4.3) |
| Health tick (every 30 s while the window shows; nothing changed) | **86** per tick | the same without `worktree list` | — |
| `add_project` of that repository | **176** | 2 × `worktree list`, health, then the registry's re-follow: `rev-parse --git-common-dir`, `worktree list` and the whole health again (R32.2.3) | 736–1 295 ms (3.6–7.6) |
| `git worktree add` in a terminal (registry event) | **91** | `rev-parse --git-common-dir`, `worktree list`, health of all 27 worktrees (R32.2.4) | — |
| `watch_worktree` (the files panel opens) | 10 | `rev-parse --absolute-git-dir`, then as one change burst | 78–151 ms (6.7) |
| One edit in the watched worktree (one change burst) | **9** | `ls-files` ×3 (files, ignored, untracked folders); `rev-parse --git-common-dir …` (snapshots, R32.2.12); `status`; `rev-parse HEAD`; `diff --numstat`; `log -1`; `rev-list` | 290–600 ms after the write, 200 ms of it the debounce (7.1) |
| …and what the app asks after each burst (`src/follow.ts:123–180`) | +3–5 per open file | `open_file`: `rev-parse HEAD`, `ls-tree`, `cat-file`, plus a whole-tree `status --find-renames` when the file is new; the aside file again; `open_table` of a CSV or workbook (R32.2.11) | — |
| `list_changes` against `branch` | 5 | `rev-parse` (snapshots), `merge-base`, `status`, `diff --raw`, `diff --numstat` | 59–63 ms (6.8) |
| `list_commits` | 4 | `rev-parse HEAD`, `log`, `merge-base`, `rev-list` | 32–38 ms |
| `open_file` (a modified file against `HEAD`) | 3 | `rev-parse HEAD`, `ls-tree`, `cat-file blob` | 23–45 ms |
| `search_files` | 1 | `grep` | 15–21 ms |
| `list_branches` | 1 | `for-each-ref` | 16 ms |
| `list_scripts` | 0 | (reads `package.json` and the like) | 1–2 ms |
| `list_pulls` (a fetch) | 1 git + 1 gh | `config --get-regexp` (the remote), `gh api graphql` | 52–190 ms (fake `gh`) |
| `list_pulls` again within 2 min | 0 | the cache answers | — |
| `list_pulls` with `force` | 1 git + 1 gh | as the fetch | 15 ms |

With a space bound to a GitHub account, every `gh` call is preceded by `gh auth token`. Counted from the code (R32.2.6), not run.

**Per git run.** Apple git 2.54, 20 runs each in a 500-file worktree, load 3.5–4.2:

| Command | Time per run |
|---|---|
| `git version` (the cost of starting git at all) | 3.3 ms |
| `rev-parse` | 3.6–5.2 ms |
| `rev-list` | 4.1 ms |
| `log -1` | 4.6 ms |
| each `ls-files` | 4.7–5.7 ms |
| `diff --numstat` | 11.7 ms |
| `status --untracked-files=all` | 14.7 ms |

Most processes of a refresh cost little more than their own start. A refresh of 26 worktrees is ~26 × (14.7 + 4.6 + 4.1) + 9 × 11.7 ≈ 0.72 s of git, which is what the service took.

**Over time.** With the window visible and nothing happening, the health tick alone starts 86 git processes every 30 s for this one repository. That is about 10 300 an hour (2.9 a second), all on one thread, one after another. An agent editing the watched worktree adds 9–14 per burst, at most one burst a second.

**Seen but not counted: registry re-lists on this host.**
- The registry watch re-listed the worktrees 6–10 times in 31 s of idle (`rev-parse --git-common-dir` + `worktree list` each time), with or without health ticks and with no change in the repository.
- A minimal FSEvents client got **no event at all** in 40 s, not even for a file created under the folder it watched. It was a throwaway Swift `FSEventStreamCreate` on the repository, with file events and 0.1 s latency, run inside and outside the agent sandbox. `fseventsd` was at 25% of a core.
- So the events Hive's registry receives are most likely FSEvents' error or rescan notices, which `Registry::saw` rightly treats as "list again" (`registry.rs:165`).
- That is the host's FSEvents problem (R31.1.20), so it is not a finding. Count it again on a healthy Mac or on the macOS runner.

## 3. Findings

### R32.2.1 Health runs `log -1` and `rev-list` in every worktree: one `for-each-ref` per repository gives both (P1)

- **Where:**
  - `crates/hive/src/health.rs:61–90` (`read`: `git log -1 --format=%ct HEAD --`, then `git rev-list --left-right --count HEAD...refs/heads/<base> --`);
  - called per worktree by `health::fill` (`:50`) and by `State::health_changed` (`daemon/mod.rs:1127`).
- **What:** a worktree costs three or four git processes at every refresh, every 30 s tick and every message carrying projects. Two of them only read refs. When the worktree's `HEAD` is a branch, one command in the main worktree answers both questions for **every** branch of the repository: `git for-each-ref --format='%(refname) %(committerdate:unix) %(ahead-behind:refs/heads/<base>)' refs/heads`. The `%(ahead-behind:…)` atom needs git 2.41 or later; Apple's git here is 2.54.
- **Evidence:**
  - §2: these two runs are 51 of the 87 processes of a refresh of 26 worktrees.
  - Timed in the throwaway repository, 10 runs each, load 10.4–10.7: `for-each-ref` for all branches takes **17.9 ms** per refresh, against **468.5 ms** for the 25 worktrees' `log` + `rev-list`.
  - The `status` calls (402 ms) stay as they are.
- **Proposed change:**
  - In `health::fill` and `health_changed`: one `for-each-ref` per project, in its main worktree, within `TIME_LIMIT`, mapped by branch.
  - Keep today's two runs as the fallback for a detached `HEAD`, a ref missing from the answer, or a git that refuses the atom. A git older than 2.41 says "unknown field name", and a remote Linux host may have one (Debian 12 ships 2.39).
  - The values do not change: a branch ref's `committerdate` is the `%ct` of its `HEAD` commit, and `ahead-behind:<base>` equals `rev-list --left-right --count <branch>...<base>`. The existing `health` tests keep checking them (detached, gone branch, jj trunk).
  - With the worktrees' `status` run in parallel (performance.md hot spot 1), a refresh of 26 worktrees goes from 87 processes in series to 36 run side by side.
- **Risk:** low; the fallback keeps old gits working. Testing a git without the atom needs a fake git on `PATH`, which `git.rs`' tests already do. **Effort:** M. **Behaviour:** same.

### R32.2.2 Git without a time limit on the busiest paths and under the `changing` lock (P1)

- **Where:** 33 of the 43 calls of `git::output` / `git::run` / `git::output_within` / `git::output_with` outside tests have no limit (25 `output`, 8 `run`). The 10 with a limit are in `health`, `registry`, `provenance`, the worktree listing and trunk, `review`'s plan and `seen`'s hashing. Calls without a limit:
  - **Every `changes`:** `changes.rs:706–708` (`status`, `diff --numstat`, `diff --raw`), and `changes.rs:144`, `:160`, `:331`, `:403` (`merge-base`, `rev-parse`).
  - **Every change burst:** `snapshot.rs:432` (`Repo::of`).
  - **Every burst, through a runner of its own:** `files.rs:743–773`, which also discards git's stderr. It runs the three `ls-files`.
  - **The viewer:** `file.rs:1187`, `:1206`, `:1223`, `:1251`.
  - **Search:** `search.rs:62`.
  - **Marks:** `seen.rs:503`.
  - **Under the `changing` lock:** `worktree.rs:270` (`worktree add`, which runs `post-checkout` and smudge filters, LFS included, held from `daemon/app.rs:1000`), `worktree.rs:469` (removal's `status`), `:408` (`branch -m`), `:284` (`branch -D`), `review.rs:400`, `:405`, `:443`.
- **What:**
  - Hive cannot turn off a repository's filter drivers (`git.rs:116–117`: "Its filter drivers still run: their names are arbitrary, so no `-c` turns them off"). `status` runs the clean filter on racily-clean files, and a read on a network or FUSE drive can hang.
  - A hung call blocks its task inside `block_in_place` for good. `watch_worktree`'s `old.task.abort()` (`daemon/mod.rs:2178`) cannot end a task stuck in a blocking call.
  - On the files panel's path: the panel stops updating, with no error, and a runtime worker is lost.
  - Under `changing`: the registry watch, the `WorktreeCreate` / `WorktreeRemove` hooks, every `change_worktrees` request and adding or removing a project all wait behind it.
  - The sidebar's health runs the very same `status` and `diff --numstat` with `TIME_LIMIT` (`health.rs:123–125`) and recovers at its next tick.
- **Evidence:** the call list above, read from the code. The limit's own test, `git_and_its_children_are_killed_after_the_time_limit` in `git.rs`, shows the mechanism works (git and the shell its alias starts are both killed).
- **Proposed change:**
  - Make `git::output` and `git::run` run within `TIME_LIMIT` by default.
  - Writes that may legitimately take long (`worktree add` / `remove`, `branch -m`, `merge --abort`, `reset --merge`) get the same kind of generous limit `commit` and `merge` already have (`COMMIT_TIME`, `MERGE_TIME`). A killed `worktree add` is undone as a failed one already is (`worktree remove --force` + `branch -D`).
  - `files.rs`' runner goes through `git::limited` with a "cut, don't fail" mode (R32.2.17), so its errors carry git's stderr too.
- **Also in 32.5:** R32.5.25 lists the read-only part of these calls from the security side, and R32.5.24 shows the limit itself does not hold when a hook or filter leaves a process holding git's output. 32.7 merges the three; this one adds the measured hot paths, the writes under `changing` and `files.rs`' runner.
- **Risk:** medium for the writes, since a killed checkout must be cleaned up. Low for the reads: a read that really takes 10 s now fails instead of waiting, which is what the sidebar already does. **Effort:** M. **Behaviour:** same, except a hung git becomes an error message instead of a frozen panel or lock.

### R32.2.3 Adding or removing a project, or renaming a space, runs the whole space's health a second time (P2)

- **Where:**
  - `daemon/mod.rs:1949` (`follow`: `refollow.notify_one()`, sent after the reply already carried fresh statuses);
  - `:2149` (`remove_project`);
  - `:1696` (`change_spaces`, also for a rename or an environment change).
  - `watch_registry` (`:2503–2531`) then runs `refresh_health` (`:1117`) for every worktree of the current space.
- **What:** `refollow` means "the followed roots changed, watch them again", but `watch_registry` also reads it as "a space was switched to, refresh its health" (D19.3). So each of these requests pays for a full health check of the current space, though at most one project changed and its statuses were just computed.
- **Evidence:** §2: `add_project` of the 26-worktree repository spawned **176** git processes: two full health checks (87 each) plus the listings. One check would do. With several projects followed, the second check covers every worktree of every project in the space.
- **Proposed change:** two signals. `refollow` means "watch the roots again". A new `space_switched` also refreshes the health. `follow`, `remove_project` and a space rename or update send only the first. `change_spaces` knows when the current space changed (`Spaces::select`).
- **Risk:** low; a space switch keeps its refresh. **Effort:** S. **Behaviour:** same: the statuses sent do not change, only a second identical computation goes.

### R32.2.4 One worktree change anywhere re-lists and re-checks every project (P2)

- **Where:** `daemon/mod.rs:929–961` (`worktrees_changed`: `projects.forget()`, then `projects.list()` and `with_health` of every listed project). It is triggered by a registry event (`:2520`) or a `WorktreeCreate` / `WorktreeRemove` hook (`daemon/app.rs:219`).
- **What:** one `git worktree add` in one repository makes Hive forget every project's listing (`Projects::forget`, `projects.rs:299`). For each app that lacks the new list, it then recomputes the health of every worktree in the current space. Yet the registry knows which common git dir changed (`Registry::saw` sees the path), and a hook names its worktree.
- **Evidence:**
  - §2: one `git worktree add` in a terminal costs **91** processes (the listing and 27 worktrees' health) for one new worktree.
  - With ten followed repositories of 10 worktrees each, the same event would run ten `worktree list` and ~330 health processes.
  - A `claude -w` worktree is seen by both the hook and the registry, so it is listed twice. The second listing finds the app up to date and skips the health.
- **Proposed change:**
  - Add `Projects::forget_one(id)`.
  - `Registry::changed` returns the common dirs it saw, mapped to their projects; the hook path gives its worktree's project.
  - `worktrees_changed` lists and checks those projects only. For the others it sends the last statuses (`health::Sent` has them), which the 30 s tick keeps current, as it already does between changes.
- **Risk:** medium. `docs/architecture.md` ("Worktree health", item 2) says every message carrying projects carries fresh statuses; the unchanged projects' statuses would be up to one tick old instead. **Effort:** M. **Behaviour:** changes `docs/architecture.md` "Worktree health" item 2. No `docs/hive.md` rule moves, but what the app shows moves, so this is for the human.

### R32.2.5 Merge, ready, close and an issue's worktree hold the `changing` lock across network calls (P2)

- **Where:** `daemon/mod.rs:1831–1835` takes `state.changing` for every `ActOnPull { .. }` and `CreateIssueWorktree`. While it is held:
  - `gh pr merge|ready|close`, then `gh pr view` and the list again (`pulls.rs:242–287`), up to 30 s each;
  - for a checkout or an issue, `gh … view` and `worktree::fetch` (30 s, `checkout.rs:73`, `:102`), then R32.2.2's unlimited `worktree add`.
- **What:** only the worktree's creation (`checkout::created`, `checkout.rs:105–131`) needs to run in turn with the registry. For as long as GitHub takes, everything else that needs the lock waits: `worktrees_changed` (`:931`), `change_worktrees` (`:1591`) and `follow` (`:1926`). `CreateWorktree` already fetches before it takes the lock (`daemon/app.rs:983`: "fetched first, outside the turn below").
- **Evidence:** the lock taken in `github()` for the whole `pulls::answer` call; merge, ready and close never create a worktree.
- **Proposed change:** take the lock only for `PullAction::Checkout` and `CreateIssueWorktree`, and there only around `created()`, after the `gh` and fetch steps.
- **Risk:** low. **Effort:** S. **Behaviour:** same; other requests just wait less.

### R32.2.6 `gh auth token` before every `gh` call, `git config` before every step (P2)

- **Where:** `gh.rs:206` (`Gh::run` calls `self.token(...)` on every call when the space has an account) and `pulls.rs:362–367` (`located` runs `git config --get-regexp` each time). Both are used by `pulls.rs`, `actions.rs`, `checkout.rs` and `workflows.rs`.
- **What:** one request runs several steps, and each step looks up the repository and the token again.
- **Evidence** (counted from the code; with a space account, without one in brackets):

  | Request | Processes | Of them `gh auth token` | Of them `git config` |
  |---|---|---|---|
  | list (pulls or runs) | 3 (2) | 1 | 1 |
  | open a pull request, run or job log | 3 (2) | 1 | 1 |
  | merge, ready or close; an action on a run | 9 (6) | 3 | 3 |
  | a pull request's checkout | ≥ 11 | 3 | 3 |
  | `RunWorkflow` (`workflows.rs:216–288`, 1–5 looks for the new run) | 14–22 | 5–9 | 3 |

- **Proposed change:** work out `(project, env, repo, token vars)` once per request: a `SpaceGh { config_dir, vars }` with `run(cwd, args, keep)`, handed to `open` and `list`. Nothing is cached across requests, so nothing can go stale. A cache across requests would save one more process per list, but it would keep a token in memory and could serve a revoked one; that is left out (for 32.5 if wanted).
- **Risk:** low. **Effort:** M. **Behaviour:** same.

### R32.2.7 Search: 16 MiB read to keep 1 000 matches, an error past it, never cancelled (P2)

- **Where:** `search.rs:62` (`git::run(dir, &args, &[], &[0, 1], OUTPUT_LIMIT)`, 16 MiB, no time limit) and `search.rs:84` (keeps the first `MATCH_LIMIT`, 1 000).
- **What:**
  - git prints every match (up to 50 per file) before the service keeps the first 1 000.
  - Past 16 MiB, `git::run` turns the whole search into an error ("printed more than 16777216 bytes") instead of "1 000 matches, truncated".
  - The app sends a search each time typing pauses (`src/shell/RightPanel.tsx:778`, 250 ms). The owner's request tasks are neither tracked nor bounded (`daemon/session.rs:468–482`), so the `git grep`s of a long query pile up, each holding a worker in `block_in_place`.
- **Evidence:** a throwaway repository of 2 000 TypeScript files of 60 long lines (~700 characters, like generated code). `git grep` with `search.rs`' arguments for `value` printed **67.8 MB** in 154 ms (load 3.4), so the Contents search of such a worktree shows an error. With 100-character lines, 16 MiB is reached at about 2 600 files that each match 50 times.
- **Proposed change:**
  - Read git's output as a stream and stop git once 1 001 records are parsed, as `files.rs` already does with its `cut` flag.
  - Give it `TIME_LIMIT`.
  - Keep one search per session; a newer one aborts the older.
- **Risk:** low. **Effort:** S. **Behaviour:** same for every search that works today. One that fails today returns its first matches instead.

### R32.2.8 A bad store file empties every worktree's seen marks or comments (P2)

- **Where:** `worktree_store.rs:96–103` (`read`: a file that cannot be read, is over its cap or does not parse reads as an empty map, with no warning) and `:46–56` (`update` writes back `read()` plus the one worktree changed).
- **What:** after one unreadable read, the next `mark_seen` or comment saves only that worktree. Every other worktree's marks (`seen.json`) or review comments (`comments.json`) are gone, silently. A file written by a newer Hive and read by an older one (a downgrade) is enough. `review.rs:61–78` and `projects.rs:890–900` handle the same case by moving the file aside to `.corrupt` and warning.
- **Evidence:** the two functions quoted. `get` and `update` share `read`'s `unwrap_or_default` path.
- **Proposed change:** do what `review.rs` does: move a bad file aside to `<file>.corrupt` with a warning, and refuse to write over a file that failed to read for any reason other than "not found".
- **Risk:** low. **Effort:** S. **Behaviour:** same, except a bad file is kept instead of being overwritten.

### R32.2.9 A remote that never answers `hello` stays "connecting" (P2)

- **Where:** `src-tauri/src/remote.rs:596` (`speak(...).await`), `:759` (`connect_once(...).await`, not raced against `remote.retry`), `:374–376` (Reconnect's `Notify` "does nothing while the link is up or connecting"), and `src-tauri/src/lib.rs:3187–3216` with `pump`, which reads until the link closes and has no deadline for `welcome`.
- **What:** ssh's `ConnectTimeout` and `ServerAlive*` watch only the transport. A remote login shell that hangs (a `.bashrc` waiting on input or the network), or a wedged remote service whose socket still accepts, never sends `welcome`. The host then shows "connecting" for good, and the user's Reconnect has no effect.
- **Evidence:** the calls above. `speak` returns `pump(...)`, which ends only when the stream ends.
- **Proposed change:** a deadline (30–60 s) from `hello` to `welcome`, ending as a retryable `Failure::Network("no answer from hive on <alias>")`, and `connect_once` raced against `remote.retry` so Reconnect can cut a wait short.
- **Risk:** low. **Effort:** S. **Behaviour:** changes what a hung remote shows (an error and a retry instead of "connecting"); no `docs/hive.md` rule moves (`docs/spike/ssh.md`'s reconnect design covers it).

### R32.2.10 Workbooks: a global lock held while the reader child runs (P2)

- **Where:** `workbook.rs:114` (`static READING: std::sync::Mutex<()>`) and `:149–152` (held around `run(command, bytes, worker)`, up to `TIME_LIMIT`, 30 s, `:30`).
- **What:** one workbook is read at a time, as intended. But each waiting `open_table` blocks a runtime worker on a std mutex inside `block_in_place`. The app asks again after every change burst (R32.2.11), so with agents writing a worktree that has a workbook open, waiters pile up.
- **Evidence:** the lock quoted; `open_table` is answered through `state.projects` (`daemon/app.rs:1389`), that is, in `block_in_place`.
- **Proposed change:** a `tokio::sync::Semaphore(1)` acquired before `block_in_place`, and a request superseded by a newer one for the same file dropped.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.2.11 `open_file` and `open_table` redo everything after every burst (P2)

- **Where:**
  - The app asks again on every new `changes` of the worktree, for the open file and the aside file (`src/follow.ts:123–180`).
  - The service then reruns `file.rs:1185–1226`: `rev-parse HEAD`, `ls-tree`, `cat-file`. For a file missing at the base (every new or untracked file) it also runs `renamed_from` (`file.rs:1240–1257`), a whole-tree `status --find-renames` or `diff --raw --find-renames`.
  - `table.rs:66–88` re-reads a CSV of up to 64 MiB (`COUNT_LIMIT`); a workbook starts a new reader child (up to 32 MiB in, 1 GiB of memory, 30 s).
- **What:** most bursts do not touch the open file, but its whole answer is computed and sent again.
- **Evidence:** §2 (+3–5 git per open file per burst); the code paths quoted.
- **Proposed change:**
  - Take `from` from the renames `changes::answer` just listed, not from a second whole-tree diff.
  - Keep each open table's `Vec<Sheet>` by (canonical path, device, inode, size, mtime), which `file::stamp` (`file.rs:1334`) already reads.
  - Keep the base side of `open_file` by (worktree, resolved base id, path), plus the index's mtime for a `HEAD` base (staged renames).
- **Risk:** medium: a write that keeps the same size and mtime would show the old table; the same risk as R32.2.13. **Effort:** M. **Behaviour:** same.

### R32.2.12 Each change burst asks git where the snapshot store is (P3)

- **Where:** `snapshot.rs:253–268` (`Snapshots::turns` → `Repo::of`, `:423–445`: `git rev-parse --path-format=absolute --git-common-dir --git-path index --show-object-format`, then a read of `turns.json`, up to 1 MiB). It is called from `changes.rs:217` for every `changes` (each burst of the watched worktree, every `list_changes`, every `mark_seen`), and twice per turn listing (`:254`, `:282`). `work()` (`snapshot.rs:529`) also reads the filter configuration (`snapshot.rs:729`) for `write-tree`, `ls-tree`, `cat-file` and `diff-index`, though only `add -A` reads the worktree.
- **What:** a worktree's common dir, index path and object format do not change while it exists, yet each burst spends a git process (5.2 ms) and a read of `turns.json` on them, also in repositories where no agent turn was ever snapshotted. A snapshot at `UserPromptSubmit` is 7 git processes where 5 do.
- **Evidence:** §2 (1 of the 9 processes of each burst); the calls quoted.
- **Proposed change:** keep `Repo` per worktree path in `Snapshots`, forgotten with `Projects::forget` (a registry change); keep `turns.json`'s content keyed by its mtime and length; pass the filter options only to `add -A`.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.2.13 Untracked files are read whole to count their lines at every refresh and tick (P3)

- **Where:** `changes.rs:603–617` (`totals`) and `:664–688` (`count_lines`). They run from `health.rs:92–105` (`count`) for every dirty worktree at every health run, and from `changes.rs` `collect` at every `changes`.
- **What:** each untracked text file of up to 8 MiB is read and its newlines counted, up to 32 MiB per worktree. That happens every 30 s for each dirty worktree, though most of those files did not change since the last read.
- **Evidence:**
  - Four untracked logs of 7.5 MiB in each of 5 of the 25 worktrees: 150 MiB read per refresh.
  - Reading and counting them alone (`cat | wc -l`, 2 runs) takes 0.10–0.11 s (load 4.1), so ~0.1 s of CPU at every tick.
  - The worst case the limits allow (32 MiB in each of 26 worktrees) is ~0.8 GiB per tick.
- **Proposed change:**
  - A small cache in `changes`: `(path, device, inode, size, mtime ns) → lines`.
  - A file whose stat matches is not read again; entries for files no longer listed are dropped.
  - The cost: a file rewritten within the same nanosecond with the same size keeps its old count until it changes again. This is git's own racy-clean case; APFS and ext4 keep nanoseconds.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.2.14 `comments.json` and `seen.json` parsed again on every burst (P3)

- **Where:**
  - `worktree_store.rs:38` (`get` reads and parses the whole file to return one worktree).
  - On each burst of the watched worktree:
    - `comments.has` (`daemon/mod.rs:2344` → `comments.rs:240`) parses `comments.json` (up to 4 MiB), and the listing that follows parses it again;
    - `apply_with` (`seen.rs:283`) parses `seen.json` (up to 3 MiB).
- **What:** the service is the only writer of these files, yet it reads them from disk each time.
- **Proposed change:** keep the map in memory, re-read only when the file's mtime or length moved (another Hive version, a hand edit).
- **Risk:** low. **Effort:** M. **Behaviour:** same.

### R32.2.15 `mark_seen` computes the identities twice (P3)

- **Where:** `changes.rs:227` (`mark_listed`) and `:233` (`apply_with`). Each calls `identities` (`seen.rs:484`), which runs `rev-parse HEAD`, `diff --raw` and `hash-object`. The listing just before (`changes.rs:381`) already ran `rev-parse HEAD`.
- **Evidence:** `mark_seen` against `HEAD` costs 10 git processes: the listing's 3, `Repo::of`, then 3 for marking and 3 for applying. Against a turn it costs about 21, since each `since.raw()` runs `add -A` and the filter config again.
- **Proposed change:** compute the identities once and pass them to both, reusing the listing's `HEAD`: 6 processes. For a `HEAD` base, `status --porcelain=v2` already carries `hH`; whether it can replace `diff --raw` needs checking (renames).
- **Risk:** low. **Effort:** M. **Behaviour:** same.

### R32.2.16 Copies on hot paths (P3)

- **Opening a file** (`file.rs:1406–1470`), done again after every burst (R32.2.11):
  - `String::from_utf8(bytes.clone())` (`:1409`);
  - `content.clone()` and `base.clone()` (`:1449`);
  - a whole `serde_json::to_vec` only to measure the reply (`:1466`), which is serialized again when sent;
  - `media()` opens the file again to read a 4 KiB head the bytes already hold.
  - For a 1 MiB file that is about four extra copies.
- **The files listing:** `files.rs:541–543` fills `Room` a second time with every file (up to 50 000 `String`s allocated) and throws the result away. The first fill is in `parse_capped`, `:128–132`. `daemon/mod.rs:2338–2339` then clones the whole listing to build `files`.
- **Serialize to measure:** about nine places serialize a value only to know its JSON length: `file.rs:1466`, `table.rs:48`, `:60`, `:156`, `table_edit.rs:102`, `workbook.rs:388`, `:407`, `files.rs:94`, `changes.rs` `collect`.
- **Proposed change:**
  - Move the bytes instead of cloning them.
  - Build each reply once.
  - One `json_len(&impl Serialize)` that writes into a counting `io::Write`, so nothing is allocated.
  - Return the `Room` from `parse_capped`.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.2.17 Duplicated git plumbing (P3)

- **Three process runners:**
  - `git::ran` (`git.rs`);
  - `files.rs:743–773` (cuts at a limit instead of failing, no time limit, stderr dropped);
  - `worktree.rs:579`'s local `git()` (a 64 MiB limit).
- **Blob at a revision, three times:** `ls-tree` with `core.precomposeUnicode=false` and `--literal-pathspecs`, then `cat-file`, in `file.rs:1211–1226` and `:1206`, `provenance.rs:1321–1339`, and `snapshot.rs:396–417`.
- **Two parsers of `diff --raw -z`:** `seen.rs:569` and `changes.rs:422`.
- **Two near-copies of `changes::STATUS` (`changes.rs:34–40`):** `file.rs:1243–1249` differs only in `--untracked-files=no`; `file.rs:1185–1186` repeats `changes.rs:403`.
- **The same JSON store four times:** read, cap, `write_atomic`, 0600, in `scripts.rs:47–111` (ports), `offers.rs:22–105`, `review.rs:52–94` and `worktree_store.rs`. Ports is nearly a `WorktreeStore<u16>`.
- **Three builds of a remote's environment:** `commit.rs:118–122` (`remote_env`), `checkout.rs:140–144` (`fetch_vars`, identical) and `daemon/app.rs:989–994`.
- **Smaller copies:**
  - `scripts.rs:225` `last_bytes` ≈ `git.rs` `read_tail`;
  - `checkout::remote_name` (`checkout.rs:152–168`) reads the same `git config --get-regexp` that `pulls::remote` (`pulls.rs:393–399`) just read.
- **Proposed change:**
  - One runner, `git::limited`, with a `Stdout::Cut(limit)` mode.
  - One `git::blob_at(dir, rev, path)`.
  - One `diff --raw` parser.
  - One generic JSON store, used by ports, offers, reviews and the worktree stores (R32.2.8's fix goes in once).
  - `pick_remote` returns the remote's name with the `Repo`.
- **Risk:** low; mechanical, covered by the existing tests. **Effort:** M. **Behaviour:** same.

### R32.2.18 GitHub: copied cache flow, and a list request that is dropped (P3)

- **Where:**
  - the list-and-cache flow is copied (followed → env → key → `plan` → fetch → `done`): `pulls.rs:141–180` and `actions.rs:73–118`;
  - the `Result` → `(Some, None)` / `(None, Some)` shaping is repeated at `pulls.rs:228–231`, `actions.rs:129–132`, `:149–152` and `workflows.rs:49–52`;
  - `Cache::done` matches `Control::Runs` inside `pulls.rs` (`:760–767`).
  - `Plan::Wait => return None` (`pulls.rs:165`, `actions.rs:104`).
- **What:**
  - **A dropped request:** a list asked while a fetch for the same key runs gets no answer. The fetch answers only the session that started it (`daemon/mod.rs` `github()`). A teammate may send `ListPulls` / `ListRuns` (`daemon/share.rs:1099–1108`), so a teammate's request during the owner's fetch is dropped until the next 2-minute refresh.
  - **A stuck key:** `busy` is never cleared if the fetch panics.
- **Proposed change:**
  - One generic `cached_list(key, fetch)`.
  - The fetch's result sent to every session waiting on its key.
  - `busy` cleared by a drop guard.
- **Risk:** low. **Effort:** M. **Behaviour:** same, except the dropped request gets its answer.

### R32.2.19 Errors that mislead or lose context (P3)

- **"No remote" for any git failure:** `pulls.rs:396`, `checkout.rs:154` (`git::output(..).unwrap_or_default()`) turn any git failure into "No remote of this repository is on <host>".
- **"Not a branch name" for any git failure:** `worktree.rs:302`.
- **"Committed : ":** `commit.rs:230`, after a `git log` that failed.
- **An old run reported as the new one:**
  - `workflows.rs:293` `ids()` turns unreadable `gh` output into `[]`.
  - `before = Some(vec![])` (`:263`), so the first old run listed is reported as the run just started.
  - `workflows.rs:104–106` lists no workflows, with no error, when `ls-tree` fails; unreadable workflow files are dropped silently (`:113–115`).
- **A reader failure without its cause:** `workbook.rs:200` (`Outcome::Exited(_) => UNREADABLE`, with stderr to null at `:179`) drops the exit status or signal: a crash and a memory cap both read as "could not be read".
- **OS errors without the path:** `worktree.rs:559–562` (`copy_included`) and `:450` (`hook_remove`).
- **Proposed change:** keep git's message (or the status) in each error; `ids()` returns an error, so no run is claimed when the list cannot be read.
- **Risk:** low. **Effort:** S. **Behaviour:** same, except the messages shown.

### R32.2.20 Blocking work in async code (P3)

- **`RunWorkflow`:** `workflows.rs:278–279` calls `std::thread::sleep(wait)` inside `block_in_place`, up to 5 × 2 s plus the `gh` calls. A runtime worker is held asleep.
- **The remote upload:** `src-tauri/src/remote.rs:620` reads the whole static Linux build with `std::fs::read` inside an `async fn` on Tauri's runtime. `upload_input` (`:344–350`) then copies it again (twice the memory).
- **A stat per watch event:** `files.rs:705` runs `symlink_metadata` (a blocking stat) for each event path on the async task in `Watcher::changed`.
- **Proposed change:**
  - Split `RunWorkflow` into blocking parts with `tokio::time::sleep` between them.
  - Upload with `tokio::fs::read` and write the header and the bytes separately.
  - Move the stat to the notify thread (`forward`).
- **Risk:** low. **Effort:** S–M. **Behaviour:** same.

### R32.2.21 An `ssh` that cannot start is retried forever (P3)

- **Where:** `src-tauri/src/remote.rs:581–587`.
- **What:** when `/usr/bin/ssh` cannot start, the error becomes `Failure::Network`. That failure is retried every 30 s for as long as the host keeps terminals, though a missing or broken `ssh` is not transient.
- **Proposed change:** a failure of its own ("cannot run ssh: …") that is shown and not retried until the user asks.
- **Risk:** low. **Effort:** S. **Behaviour:** changes what the host shows for a broken `ssh`.

### R32.2.22 Module boundaries (P3)

- **`file.rs` (1 492 non-test lines, seven jobs):**
  - the `answer` submodule (`37–243`);
  - the viewer's base (`246–296`, `1171–1262`);
  - crate-wide path safety (`297–480`, `639–653`, `898–925`), used by `comments.rs`, `provenance.rs`, `worktree.rs`, `scripts/repo.rs`, `plugins/calls.rs`, `code/references.rs` and `sessions.rs`;
  - saving (`512–598`);
  - create, rename, move and delete (`600–900`);
  - open-in-editor with ~240 lines of application lists (`926–1168`);
  - `hive-file:` media (`1269–1405`).
  - Proposal: a `file/` folder with `safe.rs`, `ops.rs`, `editor.rs`, `media.rs` and `base.rs`.
- **Duplicated path-safety primitives:**
  - `files.rs:168–198` `open_folder` repeats `file.rs:402–440` (`PlainFiles::new`, `open_parts`), and `files.rs:208–233` `level` repeats `file.rs:444–472` (`list_plain`). Both use `openat` + `O_NOFOLLOW` and `fstatat(AT_SYMLINK_NOFOLLOW)`.
  - They differ: `open_folder` opens the root as a whole path, so only its last part is checked against links; `PlainFiles::new` walks from `/`.
  - Merging them is security-sensitive: **for 32.5**.
- **`daemon/mod.rs` (2 617 non-test lines):** the git, GitHub, comments, seen and scripts handlers (`git`, `github`, `mark_seen`, `scripts`, `worktree_changed`) could go to a `daemon/repo.rs`, as `terminals.rs` and `share.rs` already did for their parts.
- **`pulls.rs` is the GitHub module in all but name:** `actions`, `checkout`, `workflows`, `commit` and `share` import `run`, `located`, `remote`, `parse_url`, the JSON helpers, `Cache` and `ERROR_LIMIT` from it. Proposal: a `github` module (with R32.2.18).
- **The invisible-character filter:** `src-tauri/src/remote.rs:726–744` is a verbatim copy of `crates/hive/src/adapter.rs:124–142`; `src-tauri/src/limits.rs:533–541` (`bidi`) is a narrower set; `remote.rs:300` and `:315` are the same `printable` closure. Proposal: one function in `hive_protocol`, which both crates use. The sets differ, which 32.5 reports as R32.5.30.
- **Risk:** low (moves). **Effort:** M. **Behaviour:** same.

### R32.2.23 Dead code (P3)

- **Only tests call:**
  - `files.rs:123` `pub fn parse` (`list()` calls `parse_capped`);
  - `Seen::apply`, `apply_for`, `mark`, `mark_for`, `with_limit` (`seen.rs:222–351`; the service calls `apply_with` and `mark_listed`);
  - `Comments::handle` (`comments.rs:248`), which only forwards to `handle_changed`;
  - `Snapshots::since` (`snapshot.rs:271`).
- **A result never read:** `cow::Copied`, ignored at `worktree.rs:562`.
- **`pub` used only in its own module:** `parse_branches`, `parse_trunk`, `parse_porcelain`, `has_create_hook`, `review_name`.
- **Proposed change:** make the test-only entry points `#[cfg(test)]` helpers or move the tests to the functions the service calls; make the module-only ones private.
- **Risk:** low. **Effort:** S. **Behaviour:** same.

### R32.2.24 `changes` and `files` are sent whole (P3, from 32.3's note)

- **Where:** `daemon/mod.rs:2328–2380` (`worktree_changed`) and `:2452–2457` (`watch_files`).
- **What 32.3 found:** the app parses `files` (up to 3 MiB, `files.rs:35` `LIST_BUDGET`) twice per message.
- **On the service side:**
  - `files` is sent only when the listing differs (a file created, removed or renamed), not on every edit.
  - `changes` (up to 3 MiB, `MESSAGE_BUDGET`) is sent after every burst, identical or not.
  - Neither can be skipped: the app takes each `changes` as the signal to read the open file again (`src/follow.ts:126–136`, `changesSeen`). An edit that leaves the line counts as they were changes the file but not `changes`.
- **Proposed change:** none now. If 32.3's measurement shows the parse matters in a large worktree, the human can weigh a protocol change: a `files` delta, or a small `worktree_touched` replacing an identical `changes`.
- **Risk:** —. **Effort:** M (protocol, both sides). **Behaviour:** changes the protocol (`docs/architecture.md` "Files panel watch" item 5).

## 4. Questions with nothing found

- **Locks across `.await`:** none, std or tokio, in this area. The tokio `changing` lock is held across `block_in_place` on purpose, which is why R32.2.2 and R32.2.5 matter.
- **Blocking work outside `block_in_place`:** none in the service apart from R32.2.20's stat; the GitHub work, git and file reads all run inside it.
- **Unbounded channels or buffers:** none.
  - Every git read has a size limit, and the files watch's queue is bounded (`EVENT_QUEUE`, 4 096).
  - On the remote path, the app's write queue is capped (`limits::Queue`) and what a remote sends before `welcome` is counted.
  - The reconnect loop keeps no queue.
- **`unwrap` / `expect` outside tests:** none in this area.
- **Silent `let _` / `.ok()`:** the ones in `file.rs`, `files.rs` and `workbook.rs` are deliberate (a best-effort `fsync`, cleanup, a full queue already holding a burst). R32.2.19 lists the ones that hide a cause.
- **Timeouts on network processes:**
  - `gh`: 30 s through `git::limited`; `gh auth`: 5 s.
  - `git fetch`: 30 s.
  - ssh: `ConnectTimeout` / `ServerAlive*`; the upload: 600 s.
  - The gap is before `welcome` (R32.2.9).

## 5. For other areas

- **32.1 (core):**
  - `fanout.rs:147–152`: `ring.read(r.offset, room)` (`ring.rs:54–58`) allocates and copies up to `room` bytes, which are thrown away when shorter than `least` and the watcher's queue is not empty. Compare `min(ring.end() - offset, room)` first. This goes with R32.1.8 (the same read copied byte by byte).
  - `bridge.rs:63–65`: tokio's `stdin()` / `stdout()` move every 64 KiB chunk through the blocking pool with an extra copy each way. `tokio::io::split` adds a lock per poll. Measure before changing: ssh's encryption likely dominates.
  - Already reported there: R32.1.2.
- **32.3 (app):**
  - `src-tauri/src/lib.rs` `Link` (`868–1247`) and `start` / `speak` / `burst` / `pump` (`3141–3490`) are shared by the local and remote links; a `link.rs` would make that plain, and `remote.rs:38` imports them.
  - `bye_hosts` (`lib.rs:1743–1746`) polls every 20 ms inside a `block_on` on the main thread at quit (at most 2 s); a `Notify` would replace it.
  - The bin folder and its ".new then rename" install are written twice (`lib.rs:64–87` `BRIDGE_SCRIPT`, `remote.rs:73–93`) and must stay in step.
- **32.5 (security):**
  - the two folder-opening implementations of R32.2.22, which differ in how much of the root path they check against links;
  - the three invisible-character filters, which differ (R32.5.30);
  - the token cache R32.2.6 decided against.
- **The host:** the registry re-lists of §2 belong with R31.1.20. Count them again once `fseventsd` is healthy.

*Done: `docs/review/service-git.md`, 24 findings (R32.2.1–24: 2 P1, 9 P2, 13 P3) for 32.7, nothing changed. Measured on a throwaway repository with 25 linked worktrees, a logging `git` shim and a fake `gh`: a refresh starts 87 git processes (~0.7 s in series), the 30 s health tick 86, `add_project` 176, one `git worktree add` 91, one edit in the watched worktree 9 (+3–5 for the file the app re-opens). One `for-each-ref` replaces 51 of a refresh's 87 (469 ms → 18 ms, R32.2.1). 33 of the 43 git calls have no time limit, among them the Changes panel's and the files watch's, and `worktree add` under the `changing` lock (R32.2.2). Search fails past 16 MiB of matches (67.8 MB measured, R32.2.7). A bad `seen.json` / `comments.json` wipes the other worktrees' data (R32.2.8). A remote that never answers `hello` stays "connecting" (R32.2.9). On this host FSEvents delivered no event to a test client, so the registry's idle re-lists were left to R31.1.20.*

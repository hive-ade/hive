# Hive — Agent Rules

Hive is a desktop companion for Claude Code agents: a Tauri app (macOS, the main platform; Windows with the service in WSL or native) with embedded terminals, and a Rust service that owns the PTYs, manages git worktrees and receives Claude Code hook events. Hive only **observes** agents; it never starts, controls or talks to them.

**Where logic lives (#37):** all domain logic is Rust — protocol, PTYs, worktrees, git, hooks, agent states, file watching, saving files. The frontend (React + TypeScript) only presents: it renders what the service sends, keeps UI state (selection, open panels, dialogs, tabs) and sends user actions back. Bun is the frontend's package manager, script runner and test runner only; the shipped app has no Bun or Node runtime.

## Where things are

| File | Role |
|---|---|
| `docs/hive.md` | Single source of truth for every decision (Portuguese). **Never edit it.** |
| `TODO.md` | The work plan. Do the next unchecked task only; stop at every ⏸ checkpoint |
| `docs/history/` | Finished stages of `TODO.md`, word for word (reference; open tasks stay in `TODO.md`). A task or decision id not in `TODO.md` is here: `grep -rn "<id>" docs/history/` |
| `docs/defaults-ledger.md` | The defaults tasks took and their review status; a new one is a `pending` row at the end of its table. Large: `grep` it, never read it whole |
| `docs/prototype/` | The human's prototype: look, layout, states, glossary. Read-only. Shortcuts follow `docs/hive.md` #35, not the prototype |
| `COVERAGE_EXCLUSIONS.md` | Approved coverage exclusions (created when the first one is approved) |
| `.claude/skills/stage/` | How to develop a whole stage: the orchestrator procedure (`SKILL.md`, `/stage <N>`) and the brief every task agent follows (`task-brief.md`) |
| `.claude/skills/gates/`, `release/` | `/gates` runs every gate safely; `/release <version>` tags a release and pushes it with `main` |
| `.claude/skills/<name>/` (copied, each with a `SOURCE.md`) | Process: `verification-before-completion`, `test-driven-development`, `systematic-debugging`, `receiving-code-review`. Testing: `property-based-testing`, `playwright-cli`. Rust: `rust-best-practices`. Frontend: `react-best-practices`, `composition-patterns`, `web-design-guidelines`, `accessibility`, `animate`, `review-animations`, `animation-performance`, `break-ui`. Security: `fp-check`, `sharp-edges`, `semgrep` + `sarif-parsing` (Semgrep is a host tool the human installs) |
| `.claude/agents/` | `gate-integrity-reviewer` and `code-reviewer` (task fit and correctness), run before merging a task; `security-reviewer` (trust boundaries in the service/app); `fp-check-data-flow-analyzer` and `fp-check-exploitability-verifier` (spawned by `fp-check`) |
| `.claude/settings.json` + `hooks/` | Hooks: `guard.py` blocks edits to read-only files, npm/npx/pnpm/yarn, any push but `task/*` branches, `main` and `v<x.y.z>` tags, rebase, force and global git config; `format.sh` formats the edited file after each edit (rustfmt / `biome format`); `scripts/e2e_clean.py hook` stops the Playwright processes left in an agent's worktree when the agent ends and before `git worktree remove` |

## Hard rules

1. **Decisions are the human's.** Never change a decision from `docs/hive.md`. If one is unclear, missing, or proven wrong, stop and ask.
2. **English everywhere**: code, identifiers, comments, commits, repo docs, CLI output, UI text.
3. **Packages only through the CLI.** Rust: `cargo add -p <crate> <dep>` / `cargo remove`. Frontend: **bun only** (`bun add`, `bun add -d`, `bun remove`, `bunx`, `bun create`); never npm, pnpm, yarn or npx. Never hand-edit dependency sections or lockfiles: a new package goes in with `bun add`, never by writing it into `package.json`. After merging or pulling a change to `package.json` / `bun.lock`, run `bun install --frozen-lockfile` so `node_modules` matches (a stale one breaks the running dev server). Before adding any dependency, tell the human what it is and why.
4. **Git:** work directly on `main` with small commits. Create a branch (`task/<id>-<slug>`, e.g. `task/0.2-protocol`, from `main`) only for a very complex task that may conflict with other agents working in parallel (e.g. a `/stage` run with worktrees). Never force, never rewrite history. **Push task branches, `main` and release tags only**, always through `scripts/ci.sh push` (personal token; allowed in `.claude/settings.json`): a task branch so CI runs the heavy gates; `main`, and a `v<x.y.z>` tag with it, from the main checkout with `scripts/ci.sh push [v<x.y.z>]` (the human, 2026-11-06). Never another branch, never `--tags`.
   - **When a branched task is finished** (every gate green, task ticked in `TODO.md`, report written), the branch goes into `main` and is deleted (`git branch -d`). Everything must end up on `main`, with no task branch left behind.
   - **Each agent owns its work, conflicts included.** Agents may work in parallel, each in its own git worktree; never touch another agent's worktree or branch. Before finishing, merge `main` into your task branch (`git merge main`), resolve every conflict yourself while keeping the other work intact, and run every gate again. Never rebase, never force.
   - **Integration:** an agent working alone in the main checkout merges its own branch into `main`. Agents in worktrees cannot run git in the main checkout, so the orchestrator (`.claude/skills/stage/`) integrates their finished branches with `git merge --ff-only <branch>`, or, if `main` moved in the meantime, with `git merge --no-ff --no-commit <branch>` and the local fast gates of the combined change before `git commit -m "chore(merge): <branch>"`. Only a conflict or a red gate (`git merge --abort`) sends the task back to its agent to merge `main` again; CI checks the combined result when `main` is pushed. After each merge the orchestrator pushes `main` (`scripts/ci.sh push`): the push starts the mutants of what it brings (`mutants-new.yml`), and a branch's CI decides what to run from its diff with `origin/main`. Neither a merge nor a release waits for the mutants (the human, 2026-12-28).
   - At a ⏸ checkpoint, merge the finished task first, then stop.
   - Commit messages in English, following [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/): `type(scope): description` (`feat`, `fix`, `refactor`, `test`, `docs`, `chore`, `build`, `ci`, `perf`, `style`), `!` / `BREAKING CHANGE:` footer for breaking changes.
   - Commits use the human's **personal** identity, set only in this repo's `.git/config` (`git config user.name` / `user.email`, no `--global`). Never change the global git config; other repos on this machine use a work identity.
5. **Never touch the real environment in tests or experiments:** temp dirs only, temporary `HOME`/`XDG_*`, never `~/.claude`, never shell config files.
6. **Never weaken a gate to pass it:** no `#[ignore]`, no loosened or deleted assertions, no `#[allow(...)]` to silence clippy, no `#[coverage(off)]`, no `#[mutants::skip]`, no tests that execute code without asserting on behaviour.

## Quality gates (every task, before ticking it)

**Where they run (human decisions 2026-09-25, TODO 5.11, and 2026-10-19, D17.6):** GitHub Actions is the authority: every gate runs there (`.github/workflows/ci.yml` on Linux, `macos.yml`, `windows.yml`), triggered by pushing the task branch, and a task merges into `main` only when CI is green on its branch tip. The mutants are not one of these gates: they run after the merge (below). The host is an Apple Silicon Mac with 24 GB: locally, builds use every core, and `cargo llvm-cov` / `cargo mutants` may run too (mutants with modest parallelism, e.g. `-j 4`); `scripts/gates.sh` is the local equivalent of the whole set. Code behind a Linux-only `cfg` is verified only by `ci.yml`, Windows only by `windows.yml` (it keeps building, but no Windows-only work is added, D17.0).

**Mutation testing blocks no merge and no release (human decision 2026-12-28; TODO 7.1, 37.23):** a push to `main` starts `.github/workflows/mutants-new.yml`, which tests the mutants of everything on `main` since the last commit tested to the end, the macOS files' included: in shards of 40, five at a time so a branch's CI finds free runners, one run at a time and never cut by a newer push. The weekly `mutants-full.yml` (Saturday, human decision 2026-11-27) tests whole files, some a week, and every macOS and Windows mutant (Windows only there). Both report what survived, or was not tested, in one issue, which `scripts/ci.sh survivors` prints; **each survivor becomes a task** at the next stage's planning. The accepted cost: a version may ship with a missing test, found later. On a branch, test the mutants of a small Rust diff locally where that is quick (`cargo mutants --in-diff`, or `scripts/gates.sh`), or on CI by hand (`scripts/ci.sh dispatch mutants-new.yml`): neither is a gate, but a survivor you see is a missing test to write, and rule 6 stands. All use `.cargo/mutants.toml` (nextest, `[profile.mutants]`), so a local run needs `cargo-nextest`.

**CI runs only what the change needs (human decision 2026-10-20):** a branch whose diff is only docs (Markdown, `docs/` except `docs/architecture.md` and `docs/plugins.md`, which tests read, `.claude/skills|agents/`) runs no gate job. The macOS bundle is built on `main`, and on a branch only when it changes the packaging (the human, 2026-12-27). A simple task (docs, `TODO.md`, a small fix in one area) needs no branch and no CI wait: it goes straight to `main` with the local fast gates (D4) — plus `MUTANTS=0 scripts/gates.sh` when it touches `*.rs` and `scripts/test-scripts.sh` when it touches `scripts/`, since a red `main` turns every branch red — and CI runs when `main` is pushed.

Rust:

```
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings   # --locked: also `cargo check --workspace --locked`
cargo deny check
cargo machete
cargo test --workspace --doc --locked   # the doctests, which llvm-cov leaves out
cargo llvm-cov --workspace --locked --fail-under-lines 100 --ignore-filename-regex 'src-tauri/src/main\.rs|crates/hive/src/macos\.rs|crates/hive/src/windows[^/]*\.rs|crates/hive-plugin/src/native_bindings\.rs'   # ci.yml's (Linux) regex; macos.yml covers macos.rs. Exclusions: COVERAGE_EXCLUSIONS.md
cargo mutants --in-diff <(git diff main -- '*.rs')     # not a gate (2026-12-28): a small diff, locally; CI runs it after the merge
```

`cargo test --workspace` is a gate, run once: `cargo llvm-cov` runs every test of it instrumented and fails on a failing test, so neither CI nor `scripts/gates.sh` runs it a second time; the doctests run on their own (the human, 2026-12-12, Q19).

Frontend (from Stage 1):

```
bun install --frozen-lockfile
bun run lint && bun run typecheck
bun test --coverage        # 100% line threshold set in bunfig.toml
```

Frontend tests use **`bun test`** with a DOM from `happy-dom`. Parts that need a real browser (xterm.js WebGL, CodeMirror layout, end-to-end flows) are tested with Playwright against the mock transport.

**Coverage exclusions:** only whole files that are pure wiring with no logic (e.g. `main.rs` calling a tested `run()`). Ask the human; once approved, record the file and the reason in `COVERAGE_EXCLUSIONS.md`. "Hard to test" is never a reason: inject the dependency (filesystem, process, socket, clock) behind a trait so the error paths can be tested.

## Code baseline

- No `unwrap()` / `expect()` outside tests. A panic in the service kills every terminal.
- External processes: separate arguments only, never a shell string built from input.
- Treat hook payloads, socket messages, file names and environment as untrusted; enforce size limits.
- Socket and lockfile mode `0600`. No secrets or full hook payloads in logs at default level.

## After each task

Report: what was done, branch and commits, every gate with its result, anything the human should decide. Then tick the task in `TODO.md`.

## Working notes

- **State:** every task branch starts from the current `main`; see `TODO.md` for the stage in progress.
- **Toolchain:** the host is an Apple Silicon Mac (macOS 26, the human's shell is fish); setup steps in `README.md` (Development → macOS setup). Agent shells need `export PATH=$HOME/.cargo/bin:$PATH`. Hooks run on the stock `/usr/bin/python3` 3.9: keep them 3.9-compatible (`from __future__ import annotations`, no `match`); `python3 .claude/hooks/test_guard.py` tests the guard. macOS has no `flock` or GNU `timeout`, and its `sed -i` needs `''`: keep scripts portable. `cargo fuzz` needs `+nightly` (on Linux also `--target x86_64-unknown-linux-gnu`).
- **Gates:** `scripts/gates.sh` runs every Rust gate, then the diff's mutants, which are not one. Use `BASE=<previous task branch>` to limit mutants to your diff, and `MUTANTS=0` to skip them, as for any diff whose mutants would take long.
  - It sizes the build from the machine's cores and keeps a memory watchdog on the mutants, so a runaway mutant cannot exhaust the machine; the watchdog stops only its own run's process group, never another agent's, and stops it too if the gates script dies. Write loops that a mutated helper cannot make endless (bound them by the input).
  - Before the tests it prints `fseventsd`'s CPU (macOS) and warns above 50%: a saturated `fseventsd` delivers watch events late, so a failing `files::` / `registry::` watch test on such a host may be the host: re-run once `fseventsd` has settled; the gate is still red and is never treated as passing (R31.1.20).
  - Mutant trees go to `/var/tmp/hive-mutants`: outside the repository, and a short path, since the Unix socket paths the tests create there must fit in 104 bytes on macOS. Never put a `TMPDIR` inside this repository: git in the tests would find this repo by walking up.
- **Integration tests:** they live in one binary, `crates/hive/tests/integration/`. `common::Env` gives a temporary `HOME`/`XDG_*`; on drop it kills any process still carrying that environment.
  - Coverage of a spawned `hive` is recorded only when it exits normally: stop daemons with `common::stop` (SIGTERM) or by dropping the app connection, never SIGKILL.
- **Never run the real `claude`**, not even to test a launcher: `fish -C`, an interactive zsh and `script` (BSD `script` has no `-c` and runs your login shell; util-linux `script -c` on Linux) load the human's shell config, which puts the real `claude` first on `PATH`. For a process named `claude`, build `crates/hive/tests/fixtures/fake_claude.c` with `cc` (`common::Env::fake_claude`): macOS 26 kills a copied system binary (`/bin/dash`, `/bin/sleep`) run from another folder, and Linux coreutils is multicall and refuses to run under another name.
- **Push denied (403, `Permission to hive-ade/hive.git denied to lucasreali-visusai`):** `gh` is the git credential helper and has two accounts; the active one is the work account. Never switch accounts (other repos use the work one); `scripts/ci.sh push | watch | logs <run-id>` passes the personal token to each command, and `scripts/ci.sh push [v<x.y.z>]` on `main` pushes `main` and a release tag. The personal token needs the `workflow` scope to push a change under `.github/workflows/` (added 2026-11-06).
- **Background waits:** `pgrep -f <pattern>` matches the waiting shell's own command line; do not use it to wait for a process to finish.

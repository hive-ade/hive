# The conflict radar (37.11)

Which worktrees of a repository would conflict with each other, or with the main branch, told before anyone merges: `hive::conflicts` (the planner, the runner and what is kept), `daemon::conflicts` (when it runs, who is told), `src/shell/Conflicts.tsx` (the mark and the list). It only reads: Hive never merges anything (#12) and no agent is told (D36.2).

## How

1. **Each worktree is read as a commit.** Clean, it is its `HEAD`. With uncommitted work, the worktree as it is now (staged, unstaged and untracked, never ignored) is written as a tree by the turn snapshots' own code (`snapshot::Store`: Hive's index, Hive's object store, filters and hooks off, `docs/spike/diff-bases.md`), and a commit of that tree on top of `HEAD` with a fixed author and date, so the same work is always the same commit. No ref names it.
2. **Where it left the main branch:** `git merge-base` of the two commits and `git diff-tree --name-only --no-renames` from there. The main branch is the main worktree with its own uncommitted work; in a jj repository whose main worktree is detached, its trunk (28.26), and then the main worktree is a side as the others.
3. **The planner** (`suspects`, `plan`, pure) picks the pairs that may conflict: a side against the main branch when both moved; two sides when they changed a file in common, or one's file is a folder of the other's. Every other pair cannot conflict on a file's text.
4. **The merge:** `git merge-tree --write-tree --name-only --no-messages -z <commit> <commit>` (git 2.38 or later). By its documentation exit 0 is clean, 1 conflicts, anything else an error; the output is the merged tree's id, then each file in conflict, NUL-ended. Git also exits with 1, printing nothing, for a commit it cannot read, so a 1 counts only with a tree. A conflict may name no file (two renames of one folder).
5. **What is told:** per worktree, the others it conflicts with, the main branch first, with the files of each. A file only one of two worktrees changed, which conflicts because the other already has the main branch's change of it, is told of the main branch only.

What git writes for a merge goes to a folder thrown away after each run. Results are kept in memory by the two **commits**, not only their trees: the same two trees merge differently from another base.

## When

- Something changed: a worktree's status (`daemon::State::health_changed`: the 30 s check, the watched worktree, git's registry) or an agent's `Edit`/`Write` hook. The files already uncommitted are looked at too (size and time, no git), since the same counts may hide another edit. A run with no change starts no git.
- 2 s after it, off the runtime's workers, one run at a time for the whole service, only for the current space and only while the window is visible (D18.11). A run is followed by a rest of nine times what it took, 5 s at least: never more than a tenth of the time.
- A repository with no worktree but the main one starts no git. A git older than 2.38, a folder project, a repository git cannot read: nothing is said and nothing logged.

## Bounds

| Bound | Value | Past it |
|---|---|---|
| A run, per repository | 20 s | goes on in the next one |
| A git call of the radar | 10 s (a snapshot's own: 60 s) | that worktree or pair is "not compared" until it changes |
| Worktrees of a repository | 60, the main one always | "not compared" |
| Pairs merged in a run | 500 | go on in the next one |
| Files named per pair | 100 | a count of the rest |
| A repository's report | 1 MiB | "not compared" |
| A repository's store | 256 MiB of objects | deleted, and the repository left alone for 10 min |

A pair left out is never told as free of conflicts: `unchecked` counts it, and the list says "Not compared with 3 other worktrees". The app takes at most 200 others per worktree and 200 files of each from a remote host (`limits::CONFLICTS`).

The store (`<data>/radar/<project>/`) is a cache with no record: deleted when the service starts, when its project leaves the current space, and past its bound.

## Safety

- Nothing of the user's is written: a test compares every file of the worktrees, the index, the refs and the repository's object folder byte for byte before and after.
- The merge runs **in Hive's bare store**, whose alternate is the repository's object folder, with the user's and the system's configuration off: the repository's configuration is never read, so its `merge.<name>.driver`, hooks and `core.fsmonitor` cannot run (checked with a driver that runs when the same command is given in the repository). `GIT_ATTR_SOURCE` still gives the merge the worktree's `.gitattributes`, so the built-in `merge=union`, `ours` and `binary` count.
- Only commit ids are arguments; a worktree's path is a working directory or an environment entry. File and branch names are only read, NUL-ended, and shown without control or bidirectional characters. Nothing is logged.
- Not sent to a guest's app (`roles::audience`).

## Known limits

- A file merged by a custom driver (`merge=<name>`) is merged as text, so it may be told when the driver would have solved it.
- Files kept by a filter (git-lfs) are read as they are on disk, as the snapshots read them.
- A folder renamed on one side while the other adds a file in it is seen only if the two share another file.
- A submodule both sides moved to different commits is told, even when one commit contains the other: Hive's store has no submodule to look into.
- Worktrees without a commit, or sharing none with the main branch, are not compared, and that is not told.

## Measured

2026-12-27, Apple Silicon Mac with 24 GB, git 2.54.0, debug build at `nice 10`, with other agents building (load average 30 to 50, so times are high; CPU is the steadier number). A generated repository: 20 000 files (23 MiB packed), 300 commits, 30 worktrees leaving `main` at different commits, each with 11 files committed and 10 uncommitted. One file is changed by all, the worst case for the planner: 434 of the 465 pairs are merged.

| Run | Time | CPU | Store after |
|---|---|---|---|
| First, 30 worktrees read and every pair merged | 46 s, in 3 runs | 42 s | 649 KiB |
| Nothing changed (30 worktrees looked at) | 4 ms | 2 ms | 649 KiB |
| One worktree edited (1 snapshot, 29 or 30 merges) | 1.4 to 2.3 s, 1.7 s typical | 1.5 s | + 3 KiB |
| One worktree committed | 1.4 s | 1.4 s | same |
| The main branch moved | 2.1 s | 1.9 s | same |

So the first complete answer in such a repository comes after the rests between the runs, some minutes on a loaded machine. An agent that edits without stopping costs at most a tenth of one core's time, and the store some 3 KiB an edit. When the merges' objects were kept in the store it was 110 KiB an edit: that is why they are thrown away.

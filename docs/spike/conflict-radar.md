# The conflict radar (37.11)

Which worktrees of a repository would conflict with each other, or with the main branch, told before anyone merges: `hive::conflicts` (the planner, the runner and what is kept), `daemon::conflicts` (when it runs, who is told), `src/shell/Conflicts.tsx` (the mark and the list). It only reads: Hive never merges anything (#12) and no agent is told (D36.2).

## How

1. **Each worktree is read as a commit.** Clean, it is its `HEAD`. With uncommitted work, the worktree as it is now (staged, unstaged and untracked, never ignored) is written into Hive's object store through a copy of its index: `git status` lists the files, their sizes are summed (past the bound nothing is written), `git update-index` takes those files and `git write-tree` gives the tree, filters and hooks off. A commit of that tree on top of `HEAD` with a fixed author and date follows, so the same work is always the same commit. No ref names it. A repository inside the worktree that it does not follow (another worktree in `.claude/worktrees/`, a clone, one without a commit) is none of its files, and no git runs in a submodule.
2. **Where it left the main branch:** `git merge-base --all` of the two `HEAD`s, then `git diff-tree --raw --no-renames` and the files' sizes (`git cat-file --batch-check`) from there. The main branch is the main worktree with its own uncommitted work; in a jj repository whose main worktree is detached, its trunk (28.26), and then the main worktree is a side as the others.
3. **The pairs that may conflict** (`conflicts::diff`, pure): both changed a file (a renamed file is its old name deleted, so an edit of that one counts); a file of one is a folder of the other's; one added a file in a folder (any folder above it, the root included) the other deleted files from while adding others (it may have renamed it); or the main branch deleted or renamed what one of them changed, or one of these two may have renamed a folder the other added a file in. Every other pair cannot conflict and is not merged.
4. **What the merge would read is weighed first:** the sizes of the files both changed, before and after, and of those only added or deleted, which git compares to find the renamed ones (a deleted and an added file of the same content are one renamed file, one for one, and are not read); and the `.gitattributes` of the folders of all those, as the merge's first commit has them. Past the bounds the merge is not begun. A file both changed with a version over the bound of one file is not merged, and the others are: git is given the attribute `-merge` for it, under its name and every name one side may have renamed it to (a file added there at least half as large and at most twice). A file one side deleted is not merged at all, whatever its size, and one both added conflicts whatever is in it: both are told as any other conflict. When there is such a file, or one side added one, and a folder in which one side added files is wholly gone from the other's commit, the pair is not compared: git moves those files with the folder, to names nobody can tell beforehand. Nor is it when such a file's name has a line's end, or is too long for a line of attributes.
5. **The merge**, with git's memory looked at every 25 ms: past the limit git is stopped, and the pair is not compared until one of the two changes. This is the backstop for what the weighing does not know: a listing of a folder with a million entries, or whatever else a repository may hold. The command: `git merge-tree --write-tree --no-messages -z <commit> <commit>` (git 2.38 or later). By its documentation exit 0 is clean, 1 conflicts, anything else an error; the output is the merged tree's id, then `<mode> <id> <stage>` and the name of each version of each file in conflict, NUL-ended. Git also exits with 1, printing nothing, for a commit it cannot read, so a 1 counts only with a tree. A conflict may name no file (two renames of one folder).
6. **What is told:** per worktree, the others it conflicts with, the main branch first, with the files of each. A file the main branch brought one of two worktrees is told of the main branch only, decided file by file, by git itself. When the two left the main branch at different commits, share no commit of their own, and a file in conflict is one the later never touched, the earlier is merged with the main branch as the later left it too: the same file in conflict with the same versions there is none of the later's work. It is told of the main branch only when the earlier's own merge with the main branch as it is now names it; while that one has no answer, or cannot have one, nothing certain can be told of such a file, and the two are "still to be compared" (or not, with that merge's reason) if nothing else is between them. A test compares this with git's own word over small random trees with edits, renames, deletions and renamed folders. The files not merged for their size are told apart (`large`): "changed by both, too large to compare", never as a conflict. A file is named as it is after the merge, so the marked worktree may not have it (`absent`, by what the two sides changed, no file looked at).

What git writes for a merge goes to a folder thrown away after each run. Answers are kept in memory by pair of worktrees, with the two **commits** they are of, not only their trees: the same two trees merge differently from another base.

## When

- Something changed: a worktree's status (`daemon::State::health_changed`: the 30 s check, the watched worktree, git's registry) or an agent's `Edit`/`Write` hook. The files already uncommitted are looked at too (size and time, no git), since the same counts may hide another edit. A run with no change starts no git.
- 2 s after it, off the runtime's workers, one repository at a time, only for the current space and only while the window is visible (D18.11; a run under way when it is hidden ends within its 20 s). Each repository then rests nine times what **its** run took, 5 s at least: never more than a tenth of the time, and a heavy one makes no other wait for its rest. A worktree that is gone is told of no more at once, whatever the rest, and what was found of one that changed is told as an old answer from then on.
- When only pairs are left to merge (nothing changed for more than five runs), the rest before the next ones doubles, three times at most: 18, 36, then 72 times what the run took, some 1.4 % of the time. A change is looked at after the usual rest, and starts this over.
- A repository with no worktree but the main one starts no git.
- The radar does not look at the power source: the service has no way to tell it (`power.rs` only keeps the Mac awake).

## Whose turn it is

A run reads the main worktree first, then the worktrees read longest ago, for 10 s at most; the rest of its 20 s is for the merges, those answered longest ago first. So what a run left out begins the next one. A pair's last conflict stays, marked `old` ("before the last change"), until the pair is merged again; a pair that was clean before a change is "still to be compared", not clean. What the end of a run cuts stores nothing and is done again; only what had a whole run for itself and was still cut is a failure, tried again at the next change.

## Bounds

| Bound | Value | Past it |
|---|---|---|
| A run, per repository | 20 s, 10 s of it for reading worktrees; then what the merges wrote is deleted (2 s at most here) | goes on in the next one |
| A git call | 10 s, and never past the run | not compared: `failed`, until one of the two changes |
| A git call's output | 16 MiB | not compared: `many` |
| Worktrees of a repository | 60, the main one always | not compared: `many` |
| Pairs merged in a run | 500 | go on in the next one |
| A file whose contents are merged | 1 MiB | that file is told as `large`, the others are compared |
| All the files a merge reads, those not merged included (git loads them all the same) | 32 MiB | not compared: `size` |
| The `.gitattributes` a merge reads | 256 KiB in all | not compared: `size` |
| A conflict's markers (`conflict-marker-size`) | git's seven characters, whatever the repository says (`* !conflict-marker-size` in the store's `info/attributes`) | |
| The memory of a git call, looked at every 25 ms | 512 MiB | git is stopped; not compared: `size` |
| What a worktree holds uncommitted | 32 MiB, 128 MiB in a repository | not compared: `size`; nothing is written |
| Files a side changed, its own commits | 5000 each | not compared: `many` |
| Names kept in memory, every repository's | 32 MiB, 100 bytes more counted for each | a conflict is told with the number of its files; a side, not compared: `many` |
| Files named per pair | 100 | a count of the rest |
| A repository's report | 1 MiB | files are only counted, then not compared: `many` |
| A repository's store | 256 MiB of objects after a run | deleted; what was in it is read again, its answers told as old ones |
| Commits shared by two others, kept | 8192 | asked again |

What a bound left out is never told as free of conflicts: `unchecked` says how many others and why, and so do the list and the row's tooltip ("Not compared with 3 other worktrees: git failed or took too long"). So does a git older than 2.38, and a repository git cannot read. Two histories that cross (they left each other at more than one commit) are not compared either: git would first merge their shared commits together, whose sizes were not weighed. The app takes at most 200 others per worktree, 200 files of each and 6 reasons from a remote host (`limits::CONFLICTS`, `UNCHECKED`).

The store (`<data>/radar/<project>/`) is a cache with no record: deleted when the service starts, when its project leaves the current space, and past its bound.

## Safety

- It runs unasked in the service that owns every terminal, on repositories others wrote: every size is known before a git call that reads by it, git's memory is looked at while it runs (`procs::memory`: the process's footprint on macOS, `RssAnon` on Linux, without the packs it has mapped; nothing on native Windows), and no work in the service grows with the square of the files. The repository's own files that are copied (its index, its `shallow`) must be regular files of a bounded size: a FIFO is an error, never waited on.
- Nothing of the user's is written: a test compares every file of the worktrees, the index, the refs and the repository's object folder byte for byte before and after.
- The merge runs **in Hive's bare store**, whose alternate is the repository's object folder, with the user's and the system's configuration off: the repository's configuration is never read, so its `merge.<name>.driver`, hooks and `core.fsmonitor` cannot run (checked with a driver that runs when the same command is given in the repository). `GIT_ATTR_SOURCE` still gives the merge the worktree's `.gitattributes`, so the built-in `merge=union`, `ours` and `binary` count.
- Only commit ids are arguments; a worktree's path is a working directory or an environment entry. File and branch names are only read, NUL-ended, and shown without control or bidirectional characters. Nothing is logged.
- Not sent to a guest's app (`roles::audience`).

## Known limits

- A file merged by a custom driver (`merge=<name>`) is merged as text, so it may be told when the driver would have solved it.
- Files kept by a filter (git-lfs) are read as they are on disk, as the snapshots read them.
- What a restore set aside in a worktree (`.hive-restore-<n>.tmp`, 37.13) is not its work, untracked or staged, as in the snapshots; once committed it is a file like any other.
- A submodule both sides moved to different commits is told, even when one commit contains the other: Hive's store has no submodule to look into.
- A file larger than 1 MiB that both sides edited is not compared, a lockfile or a generated one included: it is told as one that may conflict.
- A folder's listing is not weighed: one with millions of entries is left to the limit on git's memory (a million entries take 316 MB, by the security review's measurement).
- What the main branch brought one of two worktrees and has since taken back is not told of the two, unless they share another changed file.
- Worktrees without a commit, or sharing none with the main branch, are not compared, and that is not told: the list leaves them out.

## Measured

2026-12-27, Apple Silicon Mac with 24 GB, git 2.54.0, debug build at `nice 10`, with other agents building (load average 12 to 30, so times are high; CPU is the steadier number). A generated repository: 20 000 files, 30 worktrees leaving `main` at different commits, each with 11 files committed and 11 uncommitted. Two files are changed by all, the worst case for the planner: the 435 pairs of two worktrees are all merged; the main branch's 30 cannot conflict. The clock between runs is simulated: each run starts when the last one's rest ends.

| Run | Time | CPU | Store after |
|---|---|---|---|
| First, 30 worktrees read and every pair merged | 33 s, in 2 runs, the second 3 min 22 s after the first | 43 s | 127 KiB |
| Nothing changed (30 worktrees looked at) | 22 ms | 20 ms | 127 KiB |
| One worktree edited (1 worktree read, 29 merges) | 1.6 to 1.8 s | 1.5 to 2.0 s | + 4 KiB |
| The main branch moved | 1.3 s | 1.4 s | same |

**All 30 change all the time**, 24 minutes of simulated clock, 8 runs of 20 s: every one of the 465 pairs had its answer by the fourth run, 10 minutes in, and from then on none waited more than 811 s, four runs, for its next one. 116 to 172 pairs are answered a run. The conflicts of all 435 pairs were told after every run, from both sides, those not merged again yet as `old`. The store grew to 854 KiB.

**Peak memory** in all of that: 22 MB for the process with the radar (the test's, which is not the whole service), 24 MB for the largest git. With 30 worktrees that all changed the same 4000 files, 17 MB of names kept: 44 MB and 29 MB.

That last case is the slowest one: each merge then has 4000 files in conflict and takes some 7 s, so a run answers 2 to 7 pairs, and the 435 would take hours at a tenth of the time. Until then they are told as still to be compared, and while nothing changes those runs take less and less of the time (see When).

**Git's memory at the bound**, by `git merge-tree` alone on files made for it:

| Files both changed | Peak memory of git |
|---|---|
| 1 MiB, lines of one letter | 110 MB |
| 1 MiB, random lines | 46 MB |
| 1 MiB, the worst short lines found | 211 to 249 MB |
| 2 MiB, the same | 418 to 492 MB |
| 16 of 1 MiB | 79 MB |
| 64 of 1 MiB, all renamed | 181 MB |
| 256 of 256 KiB, all renamed | 202 MB, 67 s: stopped at 10 s |

So a merge of files takes 250 MB at worst, one at a time, for 10 s at most. Without the bound, one file of 64 MiB took 7 GB (the security review's measurement).

**What the weighing of files alone did not see**, and the limit on git's memory (looked at every 25 ms, 512 MiB), by `git merge-tree` alone, watched and stopped as the radar does:

| Merge | Without any bound | With the memory limit alone | With the radar's attributes |
|---|---|---|---|
| `* conflict-marker-size=700000000`, one line in conflict | 2106 MB, 18 s | stopped at 698 MB, 0.15 s | 6 MB, 0.03 s |
| A `.gitattributes` of 99 MB | 1892 MB, 3.2 s | stopped at 540 MB, 0.75 s | not begun (256 KiB) |
| A file of 10 MB in short lines, changed by both | 797 MB, 1.9 s | stopped at 548 MB, 0.3 s | 36 MB, 0.08 s (`-merge`) |

Git may pass the limit between two looks: by some 190 MB in the worst of these.

#!/usr/bin/env python3
"""The mutants of what is new on `main` (.github/workflows/mutants-new.yml, TODO 37.23). They block no
merge and no release (the human, 2026-12-28): each push to `main` tests them afterwards, once.

  new_mutants.py diff <patch>  write what is not tested yet to <patch>, print where from (step outputs)
  new_mutants.py choose <linux list> <macos list>  what this run tests, from `cargo mutants --list`'s
                      outputs. Prints step outputs
  new_mutants.py shards <list> <mutants a shard> <most shards>  how many shards. Prints step outputs
  new_mutants.py report  read the run's artifacts (ran/), say what it proved in the run's summary
                      and, on `main`, in the weekly run's issue (`ci.sh survivors`), and write the
                      state the next run starts from; exit 1 unless the run was clean

The state, an artifact (weekly_mutants.NEW_RECORD) of each run on `main`, carried on from the one before:

- `base`: the commit up to which every mutant was tested. Only a run that tested all it was to moves
  it, so what a cancelled, superseded or broken run left is in the next run's diff, whatever was
  pushed meanwhile. With no state to be found (the first run, or 90 days without one, when GitHub
  deletes the artifacts) it is START: more is tested again, nothing is skipped.
- `files`: the files tested further than `base`, each with its commit, by runs that did not end: the
  next one does not repeat them.
- `survivors`: the latest run in which a mutant of each file survived. A survivor counts as tested, so
  it is reported once; the weekly run closes the issue only after testing those files again.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path

import weekly_mutants as weekly

# `main` when its mutants stopped being tested before the merge: CI tested those of every branch
# merged up to here.
START = "1e05e80f9002b87a97a6986f4ebcfb9aacf53ff3"
MACOS_FILES = ("crates/hive/src/macos.rs", "src-tauri/src/macos.rs")
# A macOS mutant took about 3.5 min on 2026-12-28 (62 in 221 min, two at a time): under 2 h a shard.
MACOS_PER_SHARD = 30
MACOS_SHARDS = 16


def git(*args: str) -> bytes:
    return subprocess.run(["git", *args], check=True, stdout=subprocess.PIPE).stdout


def tracked() -> bool:
    """Whether this run is one of `main`'s, whose state is kept and whose survivors go to the issue. One
    by hand, of a branch or since a named commit, only says what it found."""
    return os.environ["GITHUB_REF"] == "refs/heads/main" and not os.environ.get("BASE")


def shards(count: int, per_shard: int, most: int) -> int:
    """How many shards for `count` mutants. At `most`, each takes more: none is left out."""
    return min(-(-count // per_shard), most)


# --- diff -----------------------------------------------------------------------------------------


def in_history(commit: str) -> bool:
    """Whether HEAD holds this commit: a state of another history, or of a later commit, is not ours."""
    known = ["git", "merge-base", "--is-ancestor", commit, "HEAD"]
    return subprocess.run(known, stderr=subprocess.DEVNULL).returncode == 0


def latest_state() -> dict:
    for state in weekly.new_states():
        if all(map(in_history, {state["base"], *state["files"].values()})):
            return state
    return {"base": START, "files": {}, "survivors": {}}


def diff_command(patch: Path) -> None:
    if tracked():
        state = latest_state()
    else:
        named = os.environ.get("BASE")
        if named:
            found = git("rev-parse", "--verify", "--end-of-options", named + "^{commit}")
        else:
            found = git("merge-base", "origin/main", "HEAD")
        state = {"base": found.decode().strip(), "files": {}, "survivors": {}}
    further = state["files"]
    left_out = [f":(exclude,literal){file}" for file in sorted(further)]
    text = git("diff", state["base"], "HEAD", "--", "*.rs", *left_out)
    for file, commit in sorted(further.items()):
        text += git("diff", commit, "HEAD", "--", f":(literal){file}")
    patch.write_bytes(text)
    print("state=" + json.dumps(state))


# --- choose ---------------------------------------------------------------------------------------


def choose_command(linux: str, macos: str) -> None:
    linux_files, macos_files = weekly.sizes(linux), weekly.sizes(macos)
    count = shards(sum(macos_files.values()), MACOS_PER_SHARD, MACOS_SHARDS)
    print("asked=" + json.dumps({**linux_files, **macos_files}))
    print(f"linux={str(bool(linux_files)).lower()}")
    print(f"macos={str(bool(macos_files)).lower()}")
    print(f"macos-n={count}")
    print(f"macos-shards={json.dumps(list(range(count)))}")


def shards_command(listing: str, per_shard: int, most: int) -> None:
    count = sum(weekly.sizes(listing).values())
    n = shards(count, per_shard, most)
    print(f"{count} mutants in {n} shards", file=sys.stderr)
    print(f"n={n}")
    print(f"shards={json.dumps(list(range(n)))}")


# --- report ---------------------------------------------------------------------------------------


def report_command() -> bool:
    env = os.environ
    head = env["GITHUB_SHA"]
    body = [f"Run: {env['RUN']}", ""]
    ran = weekly.Ran(Path("ran"))
    if not env.get("ASKED"):
        verdict = "incomplete"
        body.append("- **Incomplete**: what is new was not found out, so nothing was tested.")
    else:
        asked: dict[str, int] = json.loads(env["ASKED"])
        state: dict = json.loads(env["STATE"])
        base, files = state["base"], state["files"]
        tested = [file for file, count in asked.items() if ran.tested[file] == count]
        complete = len(tested) == len(asked)
        jobs = {env.get("MUTANTS_RESULT"), env.get("MACOS_RESULT")}
        result = "success" if jobs <= {"success", "skipped"} else "failure"
        verdict = weekly.verdict(result, complete, ran)
        where = "New on `main`" if tracked() else "New"
        planned = sum(asked.values())
        body.append(
            f"- {where}, {base[:12]}..{head[:12]}: {weekly.said(verdict, ran.total, planned)}"
        )
        if tracked() and not complete:
            body.append(
                f"  The next run on `main` goes on from here: {len(tested)} of {len(asked)} files "
                "are done."
            )
        survivors = [line for found in ran.survivors.values() for line in found]
        survived = {line.split(":", 1)[0]: int(env["GITHUB_RUN_ID"]) for line in survivors}
        state = {
            "base": head if complete else base,
            "files": {} if complete else {**files, **dict.fromkeys(tested, head)},
            "survivors": {**state["survivors"], **survived},
        }
        if tracked():
            # Before anything that may fail: the next runs start from it.
            Path(f"{weekly.NEW_RECORD}.json").write_text(json.dumps(state))
    clean = verdict == "clean"
    if not clean:
        body += weekly.listed([ran])
    text = "\n".join(body) + "\n"
    weekly.say(text)
    if tracked() and not clean:
        weekly.tell(text, is_clean=False, close=False)
    return clean


def main(args: list[str]) -> None:
    command, rest = args[:1], args[1:]
    if command == ["diff"] and len(rest) == 1:
        diff_command(Path(rest[0]))
    elif command == ["choose"] and len(rest) == 2:
        choose_command(*(Path(arg).read_text() for arg in rest))
    elif command == ["shards"] and len(rest) == 3:
        shards_command(Path(rest[0]).read_text(), int(rest[1]), int(rest[2]))
    elif args == ["report"]:
        sys.exit(0 if report_command() else 1)
    else:
        sys.exit("usage: new_mutants.py diff <patch> | choose <linux> <macos> | shards <list> <per> <most> | report")


if __name__ == "__main__":
    main(sys.argv[1:])

#!/usr/bin/env python3
"""The weekly mutation run of `main` (.github/workflows/mutants-full.yml), some files a week
(TODO 36.21): every mutant at once no longer fits GitHub's 6 hours a job.

  weekly_mutants.py choose <list> [<file>...]  what this run tests, from `cargo mutants --list`'s
                      output: the files named (a manual run), else the week's. Prints step outputs.
  weekly_mutants.py report   read the run's artifacts (mutants.out/, platforms/), say what it proved
                      in the run's summary and, on `main`, in the issue `ci.sh survivors` prints,
                      and write the run's record; exit 1 unless the run was clean

Each run records the files it tested in an artifact (RECORD) and in its summary. The record also
carries on the run each file was last tested by, so none is forgotten when GitHub deletes the older
records, after 90 days. That is all the state there is:

- A run takes the files longest untested first, by those records, up to CAPACITY mutants; a file in
  no record (new or renamed, or all of them after 90 days without a run) comes before the others. So a file left out is
  ahead of every file tested since, however much the code grows: only files never tested can pass it.
  With T mutants a file is tested again within about T / CAPACITY weeks, a week more for each run
  that tested nothing. (A file of more than CAPACITY mutants alone would be taken by itself, and
  would hold the others up if the job limit cut it every week: the largest is a quarter of that.)
- A file counts as tested when all its mutants were, in a run cut short too: such a run is resumed,
  not repeated.
- The issue closes after a clean rotation: the latest runs, back to the first that was not clean,
  tested every file that has mutants now. An incomplete run ends a rotation as survivors do. (One
  longer than the 90 days, three times today's mutants, would not close it: raise CAPACITY.) What
  changes in a file after its week is tested once on `main` (mutants-new.yml, new_mutants.py), which
  reports in the same issue: a file with a survivor there counts for a rotation only from a weekly
  run started after it.
"""

from __future__ import annotations

import io
import json
import os
import re
import subprocess
import sys
import zipfile
import zlib
from collections import Counter
from collections.abc import Iterator
from pathlib import Path

SHARDS = 17  # with the two macOS jobs and the Windows one, the free plan's 20 at once
SECONDS_PER_MUTANT = 80  # measured 2026-12-26: 68 on average, 76 in the slowest shard
SHARD_MINUTES = 240  # of the 360 GitHub allows
CAPACITY = SHARDS * SHARD_MINUTES * 60 // SECONDS_PER_MUTANT

WORKFLOW = "mutants-full.yml"
RECORD = "weekly-tested"  # the artifact, holding `<RECORD>.json`
# The mutants of what is new on `main` (new_mutants.py), and what each of its runs leaves.
NEW_WORKFLOW = "mutants-new.yml"
NEW_RECORD = "mutants-new-state"
RUNS = 200  # looked back at
TITLE = "Weekly mutation testing: surviving mutants"
# `cargo mutants` runs behind each platform's artifacts: two shards of two crates on macOS.
PLATFORMS = {"macos": ("macOS", 4), "windows": ("Windows", 1)}
ISSUE_CHARS = 60_000  # of the 65,536 GitHub takes


# --- the earlier runs -----------------------------------------------------------------------------


def gh(*args: str) -> bytes:
    return subprocess.run(["gh", *args], check=True, stdout=subprocess.PIPE).stdout


def kept_in(archive: bytes, name: str) -> object:
    """What the artifact `name`, a zip of `<name>.json`, holds."""
    return json.loads(zipfile.ZipFile(io.BytesIO(archive)).read(f"{name}.json"))


def record_in(archive: bytes) -> dict | None:
    """The record in an artifact's zip, None when it is not one."""
    try:
        record = kept_in(archive, RECORD)
        ok = isinstance(record["asked"], list) and isinstance(record["tested"], list)
        ok = ok and all(isinstance(run, int) for run in record["last"].values())
        return record if ok and record["commit"] and record["slice"] else None
    except (AttributeError, KeyError, TypeError, ValueError, zipfile.BadZipFile):
        return None


def finished(workflow: str, event: str, name: str) -> Iterator[tuple[dict, bytes | None]]:
    """The finished runs of `workflow` on `main` before this one, by `event` or by hand, newest first,
    each with its artifact `name` if any."""
    fields = "databaseId,event,status,conclusion"
    listed = gh(
        *("run", "list", "--workflow", workflow, "--branch", "main"),
        *("--limit", str(RUNS), "--json", fields),
    )
    repo = os.environ["GH_REPO"]
    kept = json.loads(gh("api", f"repos/{repo}/actions/artifacts?name={name}&per_page=100"))
    records: dict[int, int] = {}
    for artifact in kept["artifacts"]:
        if not artifact["expired"]:
            run = artifact["workflow_run"]["id"]
            records[run] = max(artifact["id"], records.get(run, 0))
    for run in sorted(json.loads(listed), key=lambda run: -run["databaseId"]):
        number = run["databaseId"]
        # A branch of a fork may be called `main` too: only what runs on this one's.
        if run["event"] not in (event, "workflow_dispatch") or run["status"] != "completed":
            continue
        if str(number) == os.environ.get("GITHUB_RUN_ID"):
            continue
        archive = None
        if number in records:
            archive = gh("api", f"repos/{repo}/actions/artifacts/{records[number]}/zip")
        yield run, archive


def history() -> list[dict]:
    """The weekly runs before this one, newest first, each with its record if any."""
    return [
        {
            "id": run["databaseId"],
            "conclusion": run["conclusion"],
            "record": record_in(archive) if archive else None,
        }
        for run, archive in finished(WORKFLOW, "schedule", RECORD)
    ]


def history_or_none() -> list[dict] | None:
    try:
        return history()
    except (subprocess.CalledProcessError, KeyError, TypeError, ValueError) as err:
        print(f"::warning::the earlier runs cannot be read: {err}", file=sys.stderr)
        return None


def new_states() -> Iterator[dict]:
    """What the runs of mutants-new.yml left (new_mutants.py), newest first."""
    for _, archive in finished(NEW_WORKFLOW, "push", NEW_RECORD):
        try:
            state = kept_in(archive or b"", NEW_RECORD)
            found = state["survivors"].values()
            commits = [state["base"], *state["files"].values()]
            if all(isinstance(run, int) for run in found) and all(
                re.fullmatch("[0-9a-f]{40}", commit) for commit in commits
            ):
                yield state
        except (AttributeError, KeyError, TypeError, ValueError, zipfile.BadZipFile):
            continue


def new_survivors_or_none() -> dict[str, int] | None:
    """The latest run of mutants-new.yml in which a mutant of each file survived."""
    try:
        return next(new_states(), {"survivors": {}})["survivors"]
    except (subprocess.CalledProcessError, KeyError, TypeError, ValueError) as err:
        print(f"::warning::the runs of {NEW_WORKFLOW} cannot be read: {err}", file=sys.stderr)
        return None


def clean(record: dict) -> bool:
    """Nothing the run tested survived, and nothing it was to test was left."""
    return all(record.get(part) in ("clean", "absent") for part in ("slice", *PLATFORMS))


def settled(runs: list[dict], commit: str, part: str, file: str | None = None) -> bool:
    """Whether the newest run that was to test `part` (for the slice: `file`) did so at `commit`
    and was clean there: nothing new to test (TODO 9.5). A run that left no record, unless it
    succeeded because it had nothing to test, may have been that one: then no."""
    for run in runs:
        record = run["record"]
        if record is None:
            if run["conclusion"] != "success":
                return False
        elif file in record["asked"] if part == "slice" else record.get(part) != "absent":
            return record["commit"] == commit and record.get(part) == "clean"
    return False


# --- choose ---------------------------------------------------------------------------------------


def sizes(listing: str) -> dict[str, int]:
    """How many mutants each file has, from `cargo mutants --list`."""
    return dict(Counter(line.split(":", 1)[0] for line in listing.splitlines() if line))


def last_tested(runs: list[dict]) -> dict[str, int]:
    """The latest run (its id: they only grow) that tested each file, by the records there are."""
    last: dict[str, int] = {}
    for run in runs:
        for file, number in (run["record"] or {}).get("last", {}).items():
            last[file] = max(number, last.get(file, 0))
    return last


def longest_untested(files: dict[str, int], runs: list[dict]) -> list[str]:
    """`files` in the order they are due. Those due since the same run are mixed by a checksum, or
    a week would hold one module's files, and some modules' tests take much longer than others'."""
    last = last_tested(runs)
    return sorted(files, key=lambda file: (last.get(file, 0), zlib.crc32(file.encode())))


def choose(files: dict[str, int], runs: list[dict]) -> list[str]:
    """The files of a run: longest untested first, each that still fits CAPACITY."""
    chosen: list[str] = []
    total = 0
    for file in longest_untested(files, runs):
        if not chosen or total + files[file] <= CAPACITY:
            chosen.append(file)
            total += files[file]
    return chosen


def choose_command(listing: str, wanted: list[str]) -> None:
    files = sizes(listing)
    if not files:
        sys.exit("weekly_mutants.py: no mutants listed")
    platforms = dict.fromkeys(PLATFORMS, True)
    if wanted:
        unknown = [file for file in wanted if file not in files]
        if unknown:
            sys.exit(f"weekly_mutants.py: no mutants in {unknown[0]!r}")
        # By hand: these files alone.
        chosen = sorted(set(wanted))
        platforms = dict.fromkeys(PLATFORMS, False)
    else:
        runs = history_or_none() or []
        due = files
        if os.environ.get("GITHUB_EVENT_NAME") == "schedule":
            commit = os.environ["GITHUB_SHA"]
            due = {f: n for f, n in files.items() if not settled(runs, commit, "slice", f)}
            platforms = {part: not settled(runs, commit, part) for part in PLATFORMS}
        chosen = choose(due, runs)
    flags = {"slice": bool(chosen), **platforms}
    flags["any"] = any(flags.values())
    for name, flag in flags.items():
        print(f"{name}={str(flag).lower()}")
    print(f"shards={SHARDS}")
    print("asked=" + json.dumps({file: files[file] for file in chosen}))
    print("all=" + json.dumps(sorted(files)))
    print("files<<END", *chosen, "END", sep="\n")


# --- report ---------------------------------------------------------------------------------------


def load(path: Path) -> object:
    """A JSON file, None when it is missing, empty or cut short."""
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return None


class Ran:
    """What the `cargo mutants` runs under a folder tested. One cut short leaves an outcomes.json
    too, with what it had tested; one stopped while writing a file may leave it empty."""

    def __init__(self, folder: Path) -> None:
        self.runs = self.planned = 0
        self.tested: Counter[str] = Counter()
        self.seconds = 0.0
        self.readable = True
        self.survivors: dict[str, list[str]] = {"missed": [], "timeout": []}
        for listed in sorted(folder.rglob("mutants.json")):
            self.runs += 1
            planned = load(listed)
            if isinstance(planned, list):
                self.planned += len(planned)
            else:
                self.readable = False
            outcomes = load(listed.with_name("outcomes.json"))
            for outcome in outcomes.get("outcomes", []) if isinstance(outcomes, dict) else []:
                if outcome["scenario"] != "Baseline":
                    self.tested[outcome["scenario"]["Mutant"]["file"]] += 1
                    self.seconds += sum(p["duration"] for p in outcome["phase_results"])
        for kind, found in self.survivors.items():
            for path in sorted(folder.rglob(f"{kind}.txt")):
                found += [line for line in path.read_text().splitlines() if line.strip()]

    @property
    def total(self) -> int:
        return sum(self.tested.values())


def verdict(result: str, complete: bool, ran: Ran) -> str:
    if not complete:
        return "incomplete"
    if any(ran.survivors.values()):
        return "survivors"
    return "clean" if result == "success" else "failed"


def said(verdict: str, tested: int, planned: int) -> str:
    return {
        "clean": f"no survivors, all {planned} tested.",
        "survivors": f"survivors, listed below; all {planned} tested.",
        "failed": f"all {planned} tested and no survivor listed, but its job **failed**: see the run.",
        "incomplete": f"**incomplete**, {tested} of {planned} tested. "
        "This says nothing about the others.",
    }[verdict]


def rotation_left(
    files: list[str], tested: list[str], runs: list[dict], survived: dict[str, int]
) -> set[str]:
    """Of `files`, those neither this run, clean, nor the clean ones right before it tested since a
    mutant of theirs last `survived` (its run of mutants-new.yml: ids only grow)."""

    def since(tested: list[str], run: int) -> set[str]:
        return {file for file in tested if survived.get(file, 0) < run}

    left = set(files) - since(tested, int(os.environ["GITHUB_RUN_ID"]))
    for run in runs:
        if run["conclusion"] != "success":
            break
        if run["record"]:
            if not clean(run["record"]):
                break
            left -= since(run["record"]["tested"], run["id"])
    return left


def listed(found: list[Ran]) -> list[str]:
    """The survivors, as the issue lists them."""
    body = []
    for kind in ("missed", "timeout"):
        lines = [line for ran in found for line in ran.survivors[kind]]
        shown = lines or ["(none among the mutants tested)"]
        body += ["", f"{kind.capitalize()}:", "```", *shown, "```"]
    return body


def say(text: str) -> None:
    """In the log and the run's summary."""
    print(text)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as summary:
            summary.write(text)


def tell(text: str, is_clean: bool, close: bool) -> None:
    """In the one issue: a comment on the open one, or a new one unless the run was clean."""
    if len(text) > ISSUE_CHARS:
        text = text[:ISSUE_CHARS] + "\n```\n\n**Cut here**: the rest is in the run's summary.\n"
    Path("body.md").write_text(text)
    search = ("--state", "open", "--search", f'in:title "{TITLE}"', "--json", "number")
    opened = json.loads(gh("issue", "list", *search))
    if opened:
        number = str(opened[0]["number"])
        gh("issue", "comment", number, "--body-file", "body.md")
        if close:
            gh("issue", "close", number)
    elif not is_clean:
        gh("issue", "create", "--title", TITLE, "--body-file", "body.md")


def report_command() -> bool:
    env = os.environ
    asked: dict[str, int] = json.loads(env.get("ASKED") or "{}")
    files: list[str] = json.loads(env.get("ALL") or "[]")
    by_hand = bool(env.get("WANTED"))
    body = [f"Run: {env['RUN']}", ""]
    record: dict = {"commit": env["GITHUB_SHA"]}

    ran = Ran(Path("mutants.out/shards"))
    tested = sorted(file for file, count in asked.items() if ran.tested[file] == count)
    planned = sum(asked.values())
    where = f"{len(asked)} of {len(files)} files at {env['GITHUB_SHA'][:12]}"
    if not files:
        record["slice"] = "incomplete"
        body.append("- **Incomplete**: no files were chosen, so nothing was tested.")
    elif not asked:
        record["slice"] = "clean"
        body.append("- No mutants this week: every file was clean at this very commit.")
    else:
        complete = len(tested) == len(asked)
        record["slice"] = verdict(env.get("MUTANTS_RESULT", ""), complete, ran)
        body.append(f"- Mutants of {where}: {said(record['slice'], ran.total, planned)}")
    if ran.total:
        pace = ran.seconds / ran.total
        body.append(f"  {pace:.0f} s a mutant; a week is sized for {SECONDS_PER_MUTANT} s.")
        if pace > SECONDS_PER_MUTANT:
            slow = (
                f"mutants are slower than a week is sized for ({pace:.0f} s, not "
                f"{SECONDS_PER_MUTANT} s). If a whole week is, raise SECONDS_PER_MUTANT in "
                "scripts/weekly_mutants.py before the shards reach GitHub's limit"
            )
            body.append(f"  **Warning**: {slow}.")
            print(f"::warning::{slow}")
    runs = history_or_none()
    last = {**last_tested(runs or []), **dict.fromkeys(tested, int(env["GITHUB_RUN_ID"]))}
    record.update(asked=sorted(asked), tested=tested)
    record["last"] = {file: run for file, run in last.items() if file in files}

    found = [ran]
    whole = True  # the platforms' files are clean at this commit
    for part, (name, runs_expected) in PLATFORMS.items():
        if files and env.get(f"{part.upper()}_WANTED") != "true":
            record[part] = "absent"
            whole = whole and not by_hand
            why = "this one tested files named by hand" if by_hand else "clean at this very commit"
            body.append(f"- {name}'s files: not in this run, {why}.")
            continue
        ran = Ran(Path("platforms") / part)
        found.append(ran)
        complete = ran.readable and ran.runs == runs_expected and ran.total == ran.planned > 0
        record[part] = verdict(env.get(f"{part.upper()}_RESULT", ""), complete, ran)
        body.append(f"- {name}'s files: {said(record[part], ran.total, ran.planned)}")

    is_clean, close = clean(record), False
    if is_clean:
        survived = new_survivors_or_none()
        if runs is None or survived is None:
            body.append("- Rotation: not known, the earlier runs could not be read.")
        elif left := rotation_left(files, tested, runs, survived):
            body.append(
                f"- Rotation: {len(left)} of {len(files)} files still to be tested by a clean run "
                "before this closes."
            )
        else:
            body.append(f"- Rotation: complete, all {len(files)} files tested with no survivor.")
            close = whole
    else:
        body.append("- Rotation: starts again, this run was not clean.")
        body += listed(found)
    if tested:
        body += ["", "<details><summary>Files tested</summary>", "", "```", *tested, "```"]
        body += ["", "</details>"]

    # Before anything that may fail: the next runs start from it.
    Path(f"{RECORD}.json").write_text(json.dumps(record))
    text = "\n".join(body) + "\n"
    say(text)
    if env.get("GITHUB_REF") != "refs/heads/main":
        print("not on main: the issue is left as it is")
        return is_clean
    tell(text, is_clean, close)
    return is_clean


def main(args: list[str]) -> None:
    if args[:1] == ["choose"] and len(args) > 1:
        # A manual run's files come as one input: apart by spaces or commas.
        wanted = [file for arg in args[2:] for file in re.split(r"[\s,]+", arg) if file]
        choose_command(Path(args[1]).read_text(), wanted)
    elif args == ["report"]:
        sys.exit(0 if report_command() else 1)
    else:
        sys.exit("usage: weekly_mutants.py choose <list> [<file>...] | report")


if __name__ == "__main__":
    main(sys.argv[1:])

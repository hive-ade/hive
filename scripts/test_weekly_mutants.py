#!/usr/bin/env python3
"""Tests weekly_mutants.py (run by scripts/test-scripts.sh): the week-by-week choice in memory, then
the commands in a temporary folder with a fake `gh`. Never reaches GitHub."""

from __future__ import annotations

import io
import json
import os
import random
import re
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import weekly_mutants as weekly  # noqa: E402

SCRIPT = Path(weekly.__file__)
HERE, OTHER = "c" * 40, "d" * 40


def record(
    asked, tested=None, verdict="clean", commit=HERE, macos="clean", windows="clean", last=None
):
    tested = asked if tested is None else tested
    return {
        **{"commit": commit, "asked": list(asked), "tested": list(tested), "slice": verdict},
        **{"macos": macos, "windows": windows, "last": last or {}},
    }


def run(record=None, conclusion="success"):
    return {"conclusion": conclusion, "record": record}


def repository(seed=1):
    """As many files and mutants as Hive has: 141 files, about 12 000 mutants, one of 700."""
    rng = random.Random(seed)
    files = {f"crates/hive/src/m{n}.rs": rng.choice([5, 20, 40, 80, 150, 250]) for n in range(140)}
    return {**files, "src-tauri/src/lib.rs": 700}


class Choice(unittest.TestCase):
    def test_a_week_fits_the_capacity_and_is_nearly_full(self):
        files = repository()
        total = sum(files[f] for f in weekly.choose(files, []))
        self.assertLessEqual(total, weekly.CAPACITY)
        self.assertGreater(total, weekly.CAPACITY * 0.97)

    def test_never_tested_first_then_the_longest_untested(self):
        files = dict.fromkeys("abcd", 1)
        newer, older = record("a", last={"a": 3, "b": 2}), record("ac", last={"a": 1, "c": 1})
        runs = [run(newer), run(None), run(older)]
        self.assertEqual(weekly.longest_untested(files, runs), ["d", "c", "b", "a"])

    def test_a_file_that_does_not_fit_leaves_its_place_to_smaller_ones_for_a_week(self):
        big, cap = "big", weekly.CAPACITY
        files = {"old": 10, big: cap - 5, "small": 5}
        runs = [run(record(["small"], last={"small": 3, big: 2, "old": 1}))]
        self.assertEqual(weekly.choose(files, runs), ["old", "small"])
        runs.insert(0, run(record(["old", "small"], last={"old": 4, "small": 4})))
        self.assertEqual(weekly.choose(files, runs)[0], big)

    def test_a_file_over_the_capacity_is_taken_alone(self):
        files = {"huge": weekly.CAPACITY + 1, "a": 1}
        self.assertEqual(weekly.choose(files, [run(record("a"))]), ["huge"])

    def weeks(self, count, growth, broken={}):
        """Runs `count` weeks of a growing repository, those of `broken` testing nothing or half of
        their files: the longest any file waited, in weeks, and what the script's header says. As
        on GitHub, only the last 12 records are left, 90 days."""
        rng = random.Random(7)
        files, runs, worst, bound = repository(), [], 0, 0
        seen = {file: 0 for file in files}  # the week each was last tested in, or came
        for week in range(count):
            chosen = weekly.choose(files, runs)
            kind = broken.get(week)
            tested = [] if kind == "nothing" else chosen[: len(chosen) // 2] if kind else chosen
            last = {**weekly.last_tested(runs), **dict.fromkeys(tested, week + 1)}
            last = {file: when for file, when in last.items() if file in files}
            verdict = "incomplete" if kind else "clean"
            runs = [run(record(chosen, tested, verdict, last=last)), *runs][:12]
            for file in tested:
                seen[file] = week + 1
            worst = max(worst, max(week + 1 - since for since in seen.values()))
            total = sum(files.values())
            bound = max(bound, -(-total // weekly.CAPACITY))
            # The code grows: in its files, in a new one, and one is renamed.
            for file in files:
                files[file] = max(1, round(files[file] * (1 + growth * rng.uniform(0, 2))))
            files[f"crates/hive/src/new{week}.rs"] = 60
            seen[f"crates/hive/src/new{week}.rs"] = week + 1
            old = rng.choice([f for f in files if f != "src-tauri/src/lib.rs"])
            files[f"{old}.moved"] = files.pop(old)
            seen[f"{old}.moved"] = week + 1
            del seen[old]
        return worst, bound

    def test_no_file_starves_as_the_code_grows(self):
        for weeks, growth in ((52, 0), (104, 0.01), (104, 0.02), (52, 0.04)):
            worst, bound = self.weeks(weeks, growth)
            with self.subTest(growth=growth, worst=worst, bound=bound):
                self.assertLessEqual(worst, bound + 2)

    def test_a_failed_week_costs_a_week_not_a_rotation(self):
        worst, bound = self.weeks(52, 0.01, {10: "nothing", 20: "half", 30: "nothing"})
        self.assertLessEqual(worst, bound + 2)


class Settled(unittest.TestCase):
    """A schedule skips what the newest run of it found clean at this very commit (TODO 9.5)."""

    def settled(self, runs, part="slice", file="a"):
        return weekly.settled(runs, HERE, part, file)

    def test_the_newest_run_of_the_file_decides(self):
        clean, red = run(record("a")), run(record("a", verdict="survivors"), "failure")
        self.assertTrue(self.settled([clean, red]))
        self.assertFalse(self.settled([red, clean]))
        self.assertFalse(self.settled([run(record("a", "", "incomplete"), "failure"), clean]))
        self.assertTrue(self.settled([run(record("b", verdict="survivors"), "failure"), clean]))

    def test_another_commit_is_new(self):
        self.assertFalse(self.settled([run(record("a", commit=OTHER)), run(record("a"))]))
        self.assertFalse(self.settled([]))

    def test_a_run_that_left_no_record_may_have_been_the_newest(self):
        self.assertFalse(self.settled([run(None, "cancelled"), run(record("a"))]))
        # One that succeeded without a record had nothing to test.
        self.assertTrue(self.settled([run(None), run(record("a"))]))

    def test_a_platform_only_where_its_job_ran(self):
        by_hand = run(record("a", macos="absent", windows="absent"))
        self.assertFalse(self.settled([by_hand], "macos"))
        self.assertTrue(self.settled([by_hand, run(record("b"))], "macos"))
        red = run(record("b", macos="incomplete"), "failure")
        self.assertFalse(self.settled([by_hand, red, run(record("b"))], "macos"))
        self.assertTrue(self.settled([by_hand, red], "windows"))


FAKE_GH = """#!/usr/bin/env python3
import json, pathlib, re, shutil, sys
here, args = pathlib.Path(__file__).parent.parent, sys.argv[1:]
with open(here / "log", "a") as log:
    log.write(" ".join(args) + "\\n")
if "--body-file" in args:
    shutil.copy(args[args.index("--body-file") + 1], here / "body")
def answer(name):
    if not (here / name).exists():
        sys.exit("gh: HTTP 502")
    sys.stdout.write((here / name).read_text())
if args[:2] == ["run", "list"]:
    answer({"mutants-full.yml": "runs.json", "mutants-new.yml": "new-runs.json"}[args[3]])
elif args[0] == "api" and "?" in args[1]:
    name = re.search(r"[?]name=([a-z-]+)&", args[1])[1]
    answer({"weekly-tested": "artifacts.json", "mutants-new-state": "new-artifacts.json"}[name])
elif args[0] == "api":
    number = re.fullmatch(r"repos/o/r/actions/artifacts/([0-9]+)/zip", args[1])[1]
    sys.stdout.buffer.write((here / f"{number}.zip").read_bytes())
elif args[:2] == ["issue", "list"]:
    sys.stdout.write((here / "open.json").read_text())
"""


class Commands(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        self.work = self.dir / "work"
        (self.dir / "bin").mkdir()
        self.work.mkdir()
        fake = self.dir / "bin/gh"
        fake.write_text(FAKE_GH)
        fake.chmod(0o755)
        self.listing = self.dir / "list"
        self.list({"src/a.rs": 10, "src/b.rs": 10, "src/c.rs": 2000, "src/d.rs": 2000})
        self.open(11)
        self.runs()
        self.new_run()

    def list(self, files):
        lines = [f"{f}:{n}:5: replace f -> bool with true\n" for f in files for n in range(files[f])]
        self.listing.write_text("".join(lines))

    def open(self, *numbers):
        (self.dir / "open.json").write_text(json.dumps([{"number": n} for n in numbers]))

    def runs(self, *earlier, **extra):
        """The earlier runs, newest first: (record or None, conclusion[, event])."""
        runs, artifacts = [], []
        for age, (kept, conclusion, *event) in enumerate(earlier):
            number = 90 - age
            shown = {"databaseId": number, "status": "completed", "conclusion": conclusion}
            runs.append({**shown, "event": event[0] if event else "schedule"})
            if kept is not None:
                self.keep(number * 10, kept)
                artifact = {"id": number * 10, "expired": False, "workflow_run": {"id": number}}
                artifacts.append(artifact)
        # Oldest first, and one of a run not listed: neither the order nor the name is trusted.
        artifacts.append({"id": 7, "expired": False, "workflow_run": {"id": 3}})
        artifacts += extra.get("artifacts", [])
        (self.dir / "runs.json").write_text(json.dumps(runs[::-1] + extra.get("runs", [])))
        (self.dir / "artifacts.json").write_text(json.dumps({"artifacts": artifacts}))

    def new_run(self, number=None, survivors={}):
        """The latest run of mutants-new.yml, if any, and the state it left."""
        shown = {"databaseId": number, "status": "completed", "conclusion": "failure", "event": "push"}
        artifact = {"id": 5000, "expired": False, "workflow_run": {"id": number}}
        self.keep(5000, {"base": OTHER, "files": {}, "survivors": survivors}, "mutants-new-state")
        (self.dir / "new-runs.json").write_text(json.dumps([shown] if number else []))
        kept = {"artifacts": [artifact] if number else []}
        (self.dir / "new-artifacts.json").write_text(json.dumps(kept))

    def keep(self, number, kept, name="weekly-tested"):
        out = io.BytesIO()
        with zipfile.ZipFile(out, "w") as archive:
            text = kept if isinstance(kept, str) else json.dumps(kept)
            archive.writestr(f"{name}.json", text)
        (self.dir / f"{number}.zip").write_bytes(out.getvalue())

    def call(self, *args, **env):
        for old in ("log", "body", "summary"):
            (self.dir / old).unlink(missing_ok=True)
        (self.dir / "log").touch()
        base = {
            "PATH": f"{self.dir}/bin:{os.environ['PATH']}",
            **{"GH_REPO": "o/r", "GITHUB_RUN_ID": "99", "GITHUB_SHA": HERE, "RUN": "https://run"},
            **{"GITHUB_REF": "refs/heads/main", "GITHUB_EVENT_NAME": "schedule"},
            "GITHUB_STEP_SUMMARY": str(self.dir / "summary"),
        }
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args],
            **{"cwd": self.work, "env": {**base, **env}, "capture_output": True, "text": True},
        )

    # choose

    def choose(self, *wanted, **env):
        done = self.call("choose", str(self.listing), *wanted, **env)
        self.assertEqual(done.returncode, 0, done.stderr)
        outputs = dict(line.split("=", 1) for line in done.stdout.splitlines() if "=" in line)
        listed = re.search(r"^files<<END\n(.*?)^END$", done.stdout, re.M | re.S)[1].split("\n")
        self.assertEqual([f for f in listed if f], list(json.loads(outputs["asked"])))
        return outputs

    def chosen(self, *wanted, **env):
        return set(json.loads(self.choose(*wanted, **env)["asked"]))

    def test_the_first_week_takes_what_fits(self):
        got = self.choose()
        self.assertEqual(sum(json.loads(got["asked"]).values()), 2020)
        self.assertEqual(json.loads(got["all"]), ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs"])
        self.assertEqual([got[f] for f in ("slice", "macos", "windows", "any")], ["true"] * 4)
        self.assertEqual(got["shards"], "17")

    def test_the_next_week_takes_the_rest_first(self):
        last = {"src/a.rs": 90, "src/c.rs": 90}
        self.runs((record(["src/a.rs", "src/c.rs"], commit=OTHER, last=last), "success"))
        self.assertEqual(self.chosen(), {"src/b.rs", "src/d.rs", "src/a.rs"})

    def test_what_was_clean_at_this_commit_is_skipped(self):
        everything = ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs"]
        self.runs((record(everything), "success"))
        got = self.choose()
        self.assertEqual([got[f] for f in ("slice", "macos", "windows", "any")], ["false"] * 4)
        # A manual run always tests.
        got = self.choose(GITHUB_EVENT_NAME="workflow_dispatch")
        self.assertEqual([got[f] for f in ("slice", "macos", "windows", "any")], ["true"] * 4)
        # macOS failed there: it runs again, alone.
        self.runs((record(everything, macos="incomplete"), "failure"))
        got = self.choose()
        flags = [got[f] for f in ("slice", "macos", "windows", "any")]
        self.assertEqual(flags, ["false", "true", "false", "true"])

    def test_a_manual_run_without_the_platforms_does_not_skip_them(self):
        everything = ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs"]
        by_hand = record(everything, macos="absent", windows="absent")
        self.runs((by_hand, "success", "workflow_dispatch"))
        got = self.choose()
        flags = [got[f] for f in ("slice", "macos", "windows", "any")]
        self.assertEqual(flags, ["false", "true", "true", "true"])

    def test_an_older_clean_run_beside_a_newer_red_one(self):
        red = record(["src/a.rs"], verdict="survivors")
        self.runs((red, "failure"), (record(["src/a.rs", "src/b.rs"]), "success"))
        self.assertEqual(self.chosen() & {"src/a.rs", "src/b.rs"}, {"src/a.rs"})

    def test_only_this_workflows_finished_runs_on_main_count(self):
        everything = record(["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs"])
        self.runs((everything, "success", "pull_request"))
        self.assertEqual(self.choose()["any"], "true")
        self.keep(5, everything)
        own = {"databaseId": 99, "status": "completed", "conclusion": "success", "event": "schedule"}
        going = {**own, "databaseId": 98, "status": "in_progress", "conclusion": ""}
        both = [{"id": 5, "expired": False, "workflow_run": {"id": n}} for n in (98, 99)]
        self.runs(runs=[own, going], artifacts=both)
        self.assertEqual(self.choose()["any"], "true")

    def test_an_expired_or_broken_record_is_none(self):
        everything = ["src/a.rs", "src/b.rs", "src/c.rs", "src/d.rs"]
        no_last = {k: v for k, v in record(everything).items() if k != "last"}
        for kept in ("", "[]", '{"asked": 1}', "{}", no_last, {**no_last, "last": [1]}):
            self.runs((kept, "success"))
            self.assertEqual(self.choose()["any"], "true")
        gone = {"id": 6, "expired": True, "workflow_run": {"id": 90}}
        self.runs((None, "success"), artifacts=[gone])
        self.assertEqual(self.choose()["any"], "true")

    def test_an_unreadable_history_still_tests(self):
        for name in ("runs.json", "artifacts.json"):
            self.runs((record(["src/c.rs"]), "success"))
            (self.dir / name).unlink()
            self.assertEqual(self.choose()["any"], "true")

    def test_files_by_hand_alone(self):
        got = self.choose("src/b.rs, src/a.rs", GITHUB_EVENT_NAME="workflow_dispatch")
        self.assertEqual(json.loads(got["asked"]), {"src/a.rs": 10, "src/b.rs": 10})
        flags = [got[f] for f in ("slice", "macos", "windows", "any")]
        self.assertEqual(flags, ["true", "false", "false", "true"])
        # An empty input, as a manual run that names none gives it.
        self.assertEqual(self.choose("", GITHUB_EVENT_NAME="workflow_dispatch")["macos"], "true")

    def test_only_listed_files_can_be_named(self):
        for wanted in ("src/none.rs", "src", "$(id)", "src/a.rs\nany=false", "--config=x"):
            done = self.call("choose", str(self.listing), wanted)
            self.assertNotEqual(done.returncode, 0)
            self.assertEqual(done.stdout, "")

    def test_no_mutants_is_an_error_not_a_clean_week(self):
        self.listing.write_text("")
        done = self.call("choose", str(self.listing))
        self.assertEqual((done.returncode, done.stdout), (1, ""))

    # report

    def ran(self, folder, tested, listed=None, seconds=70.5):
        """What cargo-mutants leaves in `folder`: `tested` of its mutants, as a list of files."""
        out = self.work / folder
        out.mkdir(parents=True, exist_ok=True)
        (out / "mutants.json").write_text(json.dumps([{}] * (listed or len(tested))))
        baseline = {"scenario": "Baseline", "phase_results": [{"duration": 900}]}
        phases = [{"duration": 30.5}, {"duration": seconds - 30.5}]
        outcomes = [{"scenario": {"Mutant": {"file": f}}, "phase_results": phases} for f in tested]
        (out / "outcomes.json").write_text(json.dumps({"outcomes": [baseline, *outcomes]}))
        for kind in ("missed", "timeout"):
            (out / f"{kind}.txt").write_text("")
        return out

    def whole(self, **ran):
        """A run that ended: 10 mutants of `a` and 10 of `b` in two shards, and the platforms."""
        for shard in range(2):
            self.ran(f"mutants.out/shards/mutants-shard-{shard}", (["src/a.rs"] + ["src/b.rs"]) * 5, **ran)
            for crate in ("hive", "app"):
                self.ran(f"platforms/macos/mutants-macos-{shard}/{crate}/mutants.out", ["m.rs"] * 4)
        self.ran("platforms/windows/windows/mutants.out", ["w.rs"] * 6)

    def report(self, mutants="success", macos="success", windows="success", **env):
        base = {
            "ASKED": json.dumps({"src/a.rs": 10, "src/b.rs": 10}),
            "ALL": json.dumps(["src/a.rs", "src/b.rs", "src/c.rs"]),
            **{"MUTANTS_RESULT": mutants, "MACOS_RESULT": macos, "WINDOWS_RESULT": windows},
            **{"MACOS_WANTED": "true", "WINDOWS_WANTED": "true", "WANTED": ""},
        }
        done = self.call("report", **{**base, **env})
        self.assertNotIn("Traceback", done.stderr, done.stderr)
        self.log = (self.dir / "log").read_text()
        self.text = (self.dir / "summary").read_text()
        kept = self.work / "weekly-tested.json"
        self.record = json.loads(kept.read_text())
        # The record is one the next runs can read.
        out = io.BytesIO()
        with zipfile.ZipFile(out, "w") as archive:
            archive.write(kept, "weekly-tested.json")
        self.assertEqual(weekly.record_in(out.getvalue()), self.record)
        return done.returncode

    def assert_issue(self, *done):
        calls = {c for c in ("comment", "close", "create") if f"issue {c}" in self.log}
        self.assertEqual(calls, set(done), self.text)
        if calls:
            self.assertEqual((self.dir / "body").read_text(), self.text)

    REST = record(["src/c.rs"], commit=OTHER)

    def test_a_clean_rotation_closes_the_issue(self):
        self.whole()
        self.runs((self.REST, "success"))
        self.assertEqual(self.report(), 0)
        self.assert_issue("comment", "close")
        self.assertIn("Mutants of 2 of 3 files at cccccccccccc: no survivors, all 20", self.text)
        self.assertIn("70 s a mutant", self.text)
        self.assertNotIn("Warning", self.text)
        self.assertIn("src/a.rs\nsrc/b.rs", self.text)
        last = {"src/a.rs": 99, "src/b.rs": 99}
        self.assertEqual(self.record, record(["src/a.rs", "src/b.rs"], last=last))

    def test_the_record_carries_on_when_each_file_was_last_tested(self):
        self.whole()
        self.ran("mutants.out/shards/mutants-shard-1", ["src/a.rs"] * 5, listed=10)
        older = record([], last={"src/a.rs": 60, "src/b.rs": 60, "src/c.rs": 50, "src/gone.rs": 50})
        newer = record([], last={"src/a.rs": 70, "src/b.rs": 70})
        self.runs((newer, "failure"), (older, "success"))
        self.report("cancelled")
        self.assertEqual(self.record["last"], {"src/a.rs": 99, "src/b.rs": 70, "src/c.rs": 50})

    def test_a_clean_week_alone_says_what_is_left(self):
        self.whole()
        self.assertEqual(self.report(), 0)
        self.assert_issue("comment")
        self.assertIn("1 of 3 files still to be tested", self.text)

    def test_a_file_new_or_renamed_since_was_not_tested(self):
        self.whole()
        self.runs((self.REST, "success"))
        files = json.dumps(["src/a.rs", "src/b.rs", "src/renamed.rs"])
        self.assertEqual(self.report(ALL=files), 0)
        self.assert_issue("comment")

    def test_a_run_that_was_not_clean_ends_the_rotation(self):
        self.whole()
        red = record(["src/a.rs"], verdict="incomplete", commit=OTHER)
        for last in ((red, "failure"), (None, "cancelled"), (red, "success"), (self.REST, "failure")):
            self.runs(last, (self.REST, "success"))
            self.assertEqual(self.report(), 0)
            self.assert_issue("comment")
        # One with nothing to test takes nothing away.
        self.runs((None, "success"), (self.REST, "success"))
        self.report()
        self.assert_issue("comment", "close")

    def test_a_file_with_a_newer_survivor_on_main_is_still_to_be_tested(self):
        # This run is 99; the one before, which tested src/c.rs, 90 (mutants-new.yml, TODO 37.23).
        self.whole()
        self.runs((self.REST, "success"))
        for number, survivors, done in (
            (95, {"src/c.rs": 95}, ("comment",)),
            (95, {"src/c.rs": 89, "src/a.rs": 95, "src/gone.rs": 95}, ("comment", "close")),
            (120, {"src/a.rs": 120}, ("comment",)),
        ):
            self.new_run(number, survivors)
            self.assertEqual(self.report(), 0)
            self.assert_issue(*done)
            self.assertEqual("1 of 3 files still to be tested" in self.text, done == ("comment",))

    def test_unreadable_runs_of_main_close_nothing(self):
        self.whole()
        self.runs((self.REST, "success"))
        (self.dir / "new-runs.json").unlink()
        self.assertEqual(self.report(), 0)
        self.assert_issue("comment")
        self.assertIn("Rotation: not known", self.text)

    def test_a_list_too_long_for_an_issue_is_cut_there_only(self):
        self.whole()
        missed = "".join(f"src/a.rs:{n}:5: replace f -> bool with true\n" for n in range(2000))
        (self.work / "mutants.out/shards/mutants-shard-0/missed.txt").write_text(missed)
        self.assertEqual(self.report("failure"), 1)
        self.assertIn("src/a.rs:1999:5", self.text)
        body = (self.dir / "body").read_text()
        self.assertLess(len(body), 65_536)
        self.assertIn("**Cut here**", body)

    def test_an_unreadable_history_closes_nothing(self):
        self.whole()
        (self.dir / "runs.json").unlink()
        self.assertEqual(self.report(), 0)
        self.assert_issue("comment")
        self.assertIn("Rotation: not known", self.text)

    def test_another_branch_touches_no_issue(self):
        self.whole()
        self.runs((self.REST, "success"))
        self.assertEqual(self.report(GITHUB_REF="refs/heads/task/x"), 0)
        self.assert_issue()
        self.assertEqual(self.report("cancelled", GITHUB_REF="refs/heads/task/x"), 1)
        self.assert_issue()

    def test_a_cancelled_shard_is_incomplete_whatever_it_left(self):
        # 2026-12-26: 4826 of 11990 caught, every shard with an outcomes.json, an empty list.
        self.whole()
        self.runs((self.REST, "success"))
        cut = ["src/a.rs"] * 5 + ["src/b.rs"] * 2
        self.ran("mutants.out/shards/mutants-shard-1", cut, listed=10)
        for result in ("cancelled", "success"):
            self.assertEqual(self.report(result), 1)
            self.assert_issue("comment")
            self.assertIn("**incomplete**, 17 of 20 tested", self.text)
            self.assertNotIn("no survivors", self.text.split("macOS")[0])
        # The file it finished is not tested again next week.
        self.assertEqual(self.record["tested"], ["src/a.rs"])
        self.assertEqual(self.record["asked"], ["src/a.rs", "src/b.rs"])
        self.open()
        self.report("cancelled")
        self.assert_issue("create")

    def test_an_empty_or_cut_file_counts_as_nothing_tested(self):
        for text in ("", '{"outcomes": [', "null", "{}"):
            self.whole()
            (self.work / "mutants.out/shards/mutants-shard-1/outcomes.json").write_text(text)
            self.assertEqual(self.report("failure"), 1)
            self.assertIn("**incomplete**, 10 of 20 tested", self.text)
            self.whole()
            broken = self.work / "platforms/macos/mutants-macos-1/hive/mutants.out/mutants.json"
            broken.write_text(text)
            (broken.parent / "outcomes.json").write_text(text)
            self.assertEqual(self.report(), 1)
            self.assertIn("macOS's files: **incomplete**, 12 of 12 tested", self.text)
            self.assert_issue("comment")

    def test_a_run_that_never_started_is_incomplete(self):
        self.assertEqual(self.report("failure", "skipped", "skipped"), 1)
        self.assertIn("**incomplete**, 0 of 20 tested", self.text)
        nothing = {"ASKED": "", "ALL": "", "MACOS_WANTED": "", "WINDOWS_WANTED": ""}
        self.assertEqual(self.report("skipped", "skipped", "skipped", **nothing), 1)
        self.assertIn("no files were chosen", self.text)
        self.assert_issue("comment")

    def test_survivors_are_listed_with_the_platforms(self):
        self.whole()
        missed = "src/a.rs:3:5: replace f -> bool with true"
        (self.work / "mutants.out/shards/mutants-shard-0/missed.txt").write_text(missed + "\n")
        slow = "src/windows.rs:3:5: replace g with ()"
        path = self.work / "platforms/windows/windows/mutants.out/timeout.txt"
        path.write_bytes(slow.encode() + b"\r\n")
        self.assertEqual(self.report("failure", windows="failure"), 1)
        self.assertIn(f"Missed:\n```\n{missed}\n```\n\nTimeout:\n```\n{slow}\n```", self.text)
        verdicts = [self.record[part] for part in ("slice", "macos", "windows")]
        self.assertEqual(verdicts, ["survivors", "clean", "survivors"])

    def test_a_job_that_failed_without_survivors_is_not_clean(self):
        self.whole()
        self.assertEqual(self.report("failure"), 1)
        self.assertIn("its job **failed**", self.text)

    def test_a_platform_that_tested_less_than_it_lists_is_incomplete(self):
        # 2026-12-26: macOS' unmutated baseline failed, and none of its mutants were tested.
        self.whole()
        self.ran("platforms/macos/mutants-macos-0/hive/mutants.out", [], listed=4)
        self.assertEqual(self.report(macos="failure"), 1)
        self.assertIn("macOS's files: **incomplete**, 12 of 16 tested", self.text)

    def test_files_by_hand_leave_the_platforms_out_and_close_nothing(self):
        self.whole()
        self.runs((self.REST, "success"))
        by_hand = {"MACOS_WANTED": "false", "WINDOWS_WANTED": "false"}
        got = self.report("success", "skipped", "skipped", WANTED="src/a.rs src/b.rs", **by_hand)
        self.assertEqual(got, 0)
        self.assert_issue("comment")
        self.assertEqual((self.record["macos"], self.record["windows"]), ("absent", "absent"))
        # Left out because clean at this commit, they do not hold the issue open.
        self.assertEqual(self.report("success", "skipped", "skipped", **by_hand), 0)
        self.assert_issue("comment", "close")

    def test_only_the_platforms_ran(self):
        self.whole()
        everything = record(["src/a.rs", "src/b.rs", "src/c.rs"], macos="incomplete")
        self.runs((everything, "failure"))
        self.assertEqual(self.report("skipped", ASKED="{}"), 0)
        self.assertIn("every file was clean at this very commit", self.text)
        self.assert_issue("comment")

    def test_a_pace_over_the_plan_is_a_warning(self):
        self.whole(seconds=weekly.SECONDS_PER_MUTANT + 1)
        self.assertEqual(self.report(), 0)
        self.assertIn("**Warning**: mutants are slower", self.text)
        self.whole(seconds=weekly.SECONDS_PER_MUTANT)
        self.report()
        self.assertNotIn("Warning", self.text)


if __name__ == "__main__":
    unittest.main()

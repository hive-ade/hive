#!/usr/bin/env python3
"""Tests new_mutants.py (run by scripts/test-scripts.sh) in a scratch repository with a fake `gh`: from
which commit a run on `main` starts whatever became of the earlier ones, into how many shards it is
split, and what it reports. Never reaches GitHub."""

from __future__ import annotations

import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import new_mutants as new  # noqa: E402

SCRIPT = Path(new.__file__)
A, B, MAC = "src/a.rs", "src/b.rs", "crates/hive/src/macos.rs"

FAKE_GH = """#!/usr/bin/env python3
import pathlib, re, shutil, sys
here, args = pathlib.Path(__file__).parent.parent, sys.argv[1:]
with open(here / "log", "a") as log:
    log.write(" ".join(args) + "\\n")
if "--body-file" in args:
    shutil.copy(args[args.index("--body-file") + 1], here / "body")
if args[:2] == ["run", "list"]:
    assert args[2:6] == ["--workflow", "mutants-new.yml", "--branch", "main"]
    if not (here / "runs.json").exists():
        sys.exit("gh: HTTP 502")
    sys.stdout.write((here / "runs.json").read_text())
elif args[0] == "api" and "?" in args[1]:
    assert "name=mutants-new-state&" in args[1]
    sys.stdout.write((here / "artifacts.json").read_text())
elif args[0] == "api":
    number = re.fullmatch(r"repos/o/r/actions/artifacts/([0-9]+)/zip", args[1])[1]
    sys.stdout.buffer.write((here / f"{number}.zip").read_bytes())
elif args[:2] == ["issue", "list"]:
    sys.stdout.write((here / "open.json").read_text())
"""


class Shards(unittest.TestCase):
    def split(self, count, per_shard=40, most=240):
        with tempfile.TemporaryDirectory() as folder:
            listing = Path(folder) / "list"
            listing.write_text(f"{A}:1:1: replace f with ()\n" * count)
            args = [sys.executable, str(SCRIPT), "shards", str(listing), str(per_shard), str(most)]
            done = subprocess.run(args, check=True, capture_output=True, text=True)
        outputs = dict(line.split("=") for line in done.stdout.splitlines())
        self.assertEqual(json.loads(outputs["shards"]), list(range(int(outputs["n"]))))
        return int(outputs["n"])

    def test_sized_by_the_number_of_mutants(self):
        for count, n in ((0, 0), (1, 1), (40, 1), (41, 2), (3000, 75), (9600, 240), (30000, 240)):
            with self.subTest(count=count):
                self.assertEqual(self.split(count), n)

    def test_a_job_stays_well_under_githubs_six_hours(self):
        # 110 s a mutant on Linux; 3.5 min on macOS.
        self.assertLess(3000 / self.split(3000) * 110, 2 * 3600)
        self.assertLess(new.MACOS_PER_SHARD * 214, 2 * 3600)

    def test_the_week_keeps_its_shards(self):
        self.assertEqual(self.split(3060, 25, 17), 17)
        self.assertEqual(self.split(30, 25, 17), 2)


class Runs(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        (self.dir / "bin").mkdir()
        fake = self.dir / "bin/gh"
        fake.write_text(FAKE_GH)
        fake.chmod(0o755)
        self.repo = self.dir / "repo"
        self.repo.mkdir()
        self.git("init", "-q", "-b", "main")
        self.first = self.commit({A: "a0\n", B: "b0\n", MAC: "m0\n", "x.md": "x0\n"})
        self.open(11)
        self.runs()

    def git(self, *args):
        who = ("-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false")
        env = {"PATH": os.environ["PATH"], "HOME": str(self.dir), "GIT_CONFIG_NOSYSTEM": "1"}
        done = subprocess.run(
            ["git", *who, *args], cwd=self.repo, env=env, check=True, capture_output=True, text=True
        )
        return done.stdout.strip()

    def commit(self, files):
        for name, text in files.items():
            path = self.repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "c")
        return self.git("rev-parse", "HEAD")

    def open(self, *numbers):
        (self.dir / "open.json").write_text(json.dumps([{"number": n} for n in numbers]))

    def runs(self, *earlier):
        """The earlier runs, newest first: (state, text or None, conclusion[, what to change])."""
        runs, artifacts = [], []
        for age, (state, conclusion, *change) in enumerate(earlier):
            number = 90 - age
            shown = {"databaseId": number, "status": "completed", "conclusion": conclusion}
            runs.append({**shown, "event": "push", **(change[0] if change else {})})
            if state is not None:
                with zipfile.ZipFile(self.dir / f"{number}.zip", "w") as archive:
                    text = state if isinstance(state, str) else json.dumps(state)
                    archive.writestr("mutants-new-state.json", text)
                kept = {"id": number, "expired": False, "workflow_run": {"id": number}}
                artifacts.append(kept)
        (self.dir / "runs.json").write_text(json.dumps(runs[::-1]))
        (self.dir / "artifacts.json").write_text(json.dumps({"artifacts": artifacts}))

    def call(self, *args, start=None, **env):
        """The script, with START in this repository: its first commit."""
        for old in ("log", "body", "summary"):
            (self.dir / old).unlink(missing_ok=True)
        (self.dir / "log").touch()
        run = "import sys, new_mutants as new; new.START = sys.argv.pop(1); new.main(sys.argv[1:])"
        base = {
            "PATH": f"{self.dir}/bin:{os.environ['PATH']}",
            **{"HOME": str(self.dir), "GIT_CONFIG_NOSYSTEM": "1", "PYTHONDONTWRITEBYTECODE": "1"},
            **{"PYTHONPATH": str(SCRIPT.parent), "GH_REPO": "o/r", "RUN": "https://run"},
            **{"GITHUB_RUN_ID": "99", "GITHUB_REF": "refs/heads/main", "BASE": ""},
            **{"GITHUB_SHA": self.git("rev-parse", "HEAD")},
            "GITHUB_STEP_SUMMARY": str(self.dir / "summary"),
        }
        return subprocess.run(
            [sys.executable, "-c", run, start or self.first, *args],
            **{"cwd": self.repo, "env": {**base, **env}, "capture_output": True, "text": True},
        )

    def diff(self, **env):
        """The state a run starts from, and the lines new since."""
        done = self.call("diff", str(self.dir / "patch"), **env)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(done.stdout.count("\n"), 1)
        lines = (self.dir / "patch").read_text().splitlines()
        added = [line[1:] for line in lines if line.startswith("+") and not line.startswith("+++")]
        return json.loads(done.stdout.split("=", 1)[1]), sorted(added)

    # Where a run starts from.

    def state(self, base, files={}, survivors={}):
        return {"base": base, "files": files, "survivors": survivors}

    def test_never_tested_before_starts_where_ci_stopped_testing(self):
        self.commit({A: "a1\n", "x.md": "x1\n"})
        self.commit({B: "b1\n"})
        self.assertEqual(self.diff(), (self.state(self.first), ["a1", "b1"]))

    def test_the_start_is_a_commit_of_this_repository(self):
        self.assertRegex(new.START, "^[0-9a-f]{40}$")

    def test_a_run_goes_on_from_the_last_tested_commit(self):
        # Clean or with survivors: both were tested to the end.
        done = self.commit({A: "a1\n"})
        self.commit({B: "b1\n"})
        for conclusion in ("success", "failure"):
            state = self.state(done, survivors={A: 90})
            self.runs((state, conclusion), (self.state(self.first), "success"))
            self.assertEqual(self.diff(), (state, ["b1"]))

    def test_a_cancelled_or_superseded_run_skips_nothing(self):
        done = self.commit({A: "a1\n"})
        self.commit({B: "b1\n"})  # its run was cancelled: no state
        self.commit({MAC: "m1\n"})
        self.runs((None, "cancelled"), (None, "failure"), (self.state(done), "success"))
        self.assertEqual(self.diff(), (self.state(done), ["b1", "m1"]))
        self.runs((None, "cancelled"))
        self.assertEqual(self.diff()[1], ["a1", "b1", "m1"])

    def test_an_incomplete_run_is_not_repeated_whole(self):
        cut = self.commit({A: "a1\n", B: "b1\n"})
        state = self.state(self.first, {A: cut})
        self.runs((state, "failure"))
        self.assertEqual(self.diff(), (state, ["b1"]))
        # The file it finished changed since: only from there.
        self.commit({A: "a1\na2\n"})
        self.assertEqual(self.diff(), (state, ["a2", "b1"]))

    def test_a_state_that_is_not_of_this_history_is_passed_over(self):
        self.git("switch", "-q", "-c", "other")
        other = self.commit({A: "other\n"})
        self.git("switch", "-q", "main")
        done = self.commit({A: "a1\n"})
        self.commit({B: "b1\n"})
        good = self.state(done)
        for bad in (
            *(self.state(other), self.state("e" * 40), self.state(done, {A: other})),
            *(self.state("HEAD"), self.state("--output=x"), "", "[]", "{", '{"base": 1}'),
            {**good, "survivors": {A: "x"}},
        ):
            self.runs((bad, "success"), (good, "success"))
            self.assertEqual(self.diff(), (good, ["b1"]), bad)

    def test_only_this_workflows_finished_runs_on_main_count(self):
        done = self.commit({A: "a1\n"})
        for change in ({"event": "pull_request"}, {"status": "in_progress"}, {"databaseId": 99}):
            self.runs((self.state(done), "success", change))
            self.assertEqual(self.diff()[1], ["a1"], change)

    def test_an_unreadable_history_stops_the_run(self):
        # Rather than hours of mutants tested again: the next push tries again.
        (self.dir / "runs.json").unlink()
        self.assertNotEqual(self.call("diff", str(self.dir / "patch")).returncode, 0)

    def test_by_hand(self):
        self.runs((self.state(self.first), "success"))
        done = self.commit({A: "a1\n"})
        self.git("update-ref", "refs/remotes/origin/main", done)
        self.commit({B: "b1\n"})
        # A branch: its own diff.
        self.assertEqual(self.diff(GITHUB_REF="refs/heads/task/x"), (self.state(done), ["b1"]))
        for ref in ("refs/heads/task/x", "refs/heads/main"):
            got = self.diff(GITHUB_REF=ref, BASE=self.first)
            self.assertEqual(got, (self.state(self.first), ["a1", "b1"]))
        self.assertEqual((self.dir / "log").read_text(), "")
        for bad in ("none", "--all", "$(id)"):
            self.assertNotEqual(self.call("diff", str(self.dir / "patch"), BASE=bad).returncode, 0)

    # What it tests.

    def choose(self, linux, macos):
        for name, files in (("linux", linux), ("macos", macos)):
            lines = [f"{f}:{n}:5: replace f with ()\n" for f in files for n in range(files[f])]
            (self.dir / name).write_text("".join(lines))
        done = self.call("choose", str(self.dir / "linux"), str(self.dir / "macos"))
        self.assertEqual(done.returncode, 0, done.stderr)
        got = dict(line.split("=", 1) for line in done.stdout.splitlines())
        return {name: json.loads(value) for name, value in got.items()}

    def test_what_a_run_tests(self):
        nothing = {"linux": False, "macos": False, "macos-n": 0, "macos-shards": []}
        self.assertEqual(self.choose({}, {}), {"asked": {}, **nothing})
        got = self.choose({A: 3000, B: 1}, {MAC: 62})
        self.assertEqual(got["asked"], {A: 3000, B: 1, MAC: 62})
        self.assertEqual((got["linux"], got["macos"]), (True, True))
        self.assertEqual((got["macos-n"], got["macos-shards"]), (3, [0, 1, 2]))

    # What it reports.

    def ran(self, name, tested, listed=None, missed=(), timeout=()):
        out = self.repo / "ran" / name
        out.mkdir(parents=True, exist_ok=True)
        (out / "mutants.json").write_text(json.dumps([{}] * (listed or len(tested))))
        outcomes = [{"scenario": {"Mutant": {"file": f}}, "phase_results": []} for f in tested]
        (out / "outcomes.json").write_text(json.dumps({"outcomes": outcomes}))
        (out / "missed.txt").write_text("".join(line + "\n" for line in missed))
        (out / "timeout.txt").write_text("".join(line + "\n" for line in timeout))

    def report(self, state=None, mutants="success", macos="success", **env):
        (self.repo / "mutants-new-state.json").unlink(missing_ok=True)
        base = {
            "STATE": json.dumps(state or self.state(self.first)),
            "ASKED": json.dumps({A: 4, B: 2, MAC: 2}),
            **{"MUTANTS_RESULT": mutants, "MACOS_RESULT": macos},
        }
        done = self.call("report", **{**base, **env})
        self.assertNotIn("Traceback", done.stderr, done.stderr)
        self.log = (self.dir / "log").read_text()
        self.text = (self.dir / "summary").read_text()
        kept = self.repo / "mutants-new-state.json"
        self.left = json.loads(kept.read_text()) if kept.exists() else None
        return done.returncode

    def whole(self, **survivors):
        self.ran("linux/mutants-shard-0", [A, A, A], **survivors)
        self.ran("linux/mutants-shard-1", [A, B, B])
        self.ran("macos/mutants-macos-0/hive/mutants.out", [MAC, MAC])

    def assert_issue(self, *done):
        calls = {c for c in ("comment", "close", "create") if f"issue {c}" in self.log}
        self.assertEqual(calls, set(done), self.text)
        if calls:
            self.assertEqual((self.dir / "body").read_text(), self.text)

    def test_a_clean_run_moves_the_base_and_says_nothing_in_the_issue(self):
        head = self.commit({A: "a1\n"})
        self.whole()
        state = self.state(self.first, {A: self.first}, {B: 70})
        self.assertEqual(self.report(state), 0)
        self.assertIn(f"{self.first[:12]}..{head[:12]}: no survivors, all 8 tested", self.text)
        self.assert_issue()
        self.assertEqual(self.left, self.state(head, survivors={B: 70}))

    def test_nothing_new_to_test_moves_the_base_too(self):
        head = self.commit({"x.md": "x1\n"})
        self.assertEqual(self.report(None, "skipped", "skipped", ASKED="{}"), 0)
        self.assertEqual(self.left, self.state(head))
        self.assert_issue()

    def test_survivors_are_reported_once_and_move_the_base(self):
        head = self.commit({A: "a1\n"})
        missed, slow = f"{A}:3:5: replace f -> bool with true", f"{B}:4:5: replace g with ()"
        self.whole(missed=[missed], timeout=[slow])
        self.assertEqual(self.report(None, "failure"), 1)
        self.assert_issue("comment")
        self.assertIn(f"Missed:\n```\n{missed}\n```\n\nTimeout:\n```\n{slow}\n```", self.text)
        self.assertEqual(self.left, self.state(head, survivors={A: 99, B: 99}))
        self.open()
        self.report(None, "failure")
        self.assert_issue("create")

    def test_an_incomplete_run_keeps_the_base_and_what_it_finished(self):
        head = self.commit({A: "a1\n"})
        self.whole()
        self.ran("linux/mutants-shard-1", [A], listed=3)
        older = self.state(self.first, {"src/c.rs": self.first, A: self.first})
        for result in ("cancelled", "failure", "success"):
            self.assertEqual(self.report(older, result), 1)
            self.assertIn("**incomplete**, 6 of 8 tested", self.text)
            self.assertIn("2 of 3 files are done", self.text)
            files = {"src/c.rs": self.first, A: head, MAC: head}
            self.assertEqual(self.left, self.state(self.first, files))
            self.assert_issue("comment")
        # And the next run starts from it.
        self.runs((self.left, "failure"))
        self.commit({B: "b1\n"})
        self.assertEqual(self.diff(), (self.left, ["b1"]))

    def test_a_run_that_tested_nothing_is_incomplete(self):
        self.commit({A: "a1\n"})
        self.assertEqual(self.report(None, "failure", "skipped"), 1)
        self.assertIn("**incomplete**, 0 of 8 tested", self.text)
        self.assertEqual(self.left, self.state(self.first))
        # `choose` failed: the state before it stands.
        self.assertEqual(self.report(None, "skipped", "skipped", ASKED="", STATE=""), 1)
        self.assertIn("nothing was tested", self.text)
        self.assertIsNone(self.left)
        self.assert_issue("comment")

    def test_a_job_that_failed_without_survivors_is_not_clean(self):
        self.whole()
        self.assertEqual(self.report(None, "failure"), 1)
        self.assertIn("its job **failed**", self.text)

    def test_by_hand_leaves_no_state_and_no_issue(self):
        self.whole(missed=[f"{A}:3:5: replace f -> bool with true"])
        for env in ({"GITHUB_REF": "refs/heads/task/x"}, {"BASE": self.first}):
            self.assertEqual(self.report(None, "failure", **env), 1)
            self.assertIn("Missed:", self.text)
            self.assertIsNone(self.left)
            self.assertEqual(self.log, "")


if __name__ == "__main__":
    unittest.main()

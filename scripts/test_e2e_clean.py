#!/usr/bin/env python3
"""Tests scripts/e2e_clean.py on real processes: a fake `playwright` in worktrees under a temporary
folder, no browser. It stops only what it started, by pid. Run: python3 scripts/test_e2e_clean.py"""
from __future__ import annotations

import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_clean as e

SCRIPT = os.path.abspath(e.__file__)
# The fake runner: a worker deaf to SIGTERM, and a "browser" in a group of its own, named by
# nothing but its cwd and parent. Their pids go to the file `pids`.
RUNNER = """
import os, subprocess, sys, time
sleep = "import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN); time.sleep(120)"
worker = subprocess.Popen([sys.executable, "-c", sleep])
browser = subprocess.Popen([sys.executable, "-c", sleep], start_new_session=True)
with open("pids.tmp", "w") as f: f.write(f"{os.getpid()} {worker.pid} {browser.pid}")
os.rename("pids.tmp", "pids")
time.sleep(120)
"""


def running(pid: int) -> bool:
    return pid in e.processes()


def until(condition, seconds: float = 15) -> bool:
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if condition():
            return True
        time.sleep(0.05)
    return False


class Clean(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = os.path.realpath(tmp.name)
        self.started, self.children = [], []
        self.addCleanup(self.kill_started)

    def kill_started(self):
        for pid in self.started:
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        for child in self.children:
            child.wait()

    def worktree(self, name: str) -> str:
        path = f"{self.root}/.claude/worktrees/{name}" if name else self.root
        os.makedirs(f"{path}/node_modules/.bin")
        with open(f"{path}/node_modules/.bin/playwright", "w") as f:
            f.write(RUNNER)
        return path

    def run_in(self, path: str) -> list:
        """Starts a run in `path` by a detached script (`&`: its parent is gone, so nothing waits
        for it, even in tests run by Claude Code); its pids: runner, worker, browser, script."""
        command = f'"{sys.executable}" "{path}/node_modules/.bin/playwright" test; echo > next'
        shell = ["/bin/sh", "-c", f"({command}) >/dev/null 2>&1 & echo $!"]
        out = subprocess.run(shell, cwd=path, start_new_session=True, stdout=subprocess.PIPE)
        script = int(out.stdout)
        self.started.append(script)
        self.assertTrue(until(lambda: os.path.exists(f"{path}/pids")))
        with open(f"{path}/pids") as f:
            pids = [int(p) for p in f.read().split()]
        self.started += pids
        return [*pids, script]

    def hook(self, event: dict) -> subprocess.CompletedProcess:
        return subprocess.run(
            [sys.executable, SCRIPT, "hook"],
            input=json.dumps(event).encode(),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            env={**os.environ, "CLAUDE_PROJECT_DIR": self.root},
        )

    def test_clean_stops_one_worktree_whole_and_leaves_the_others(self):
        main, a, b = self.worktree(""), self.worktree("agent-a"), self.worktree("agent-ab")
        in_main, in_a, in_b = self.run_in(main), self.run_in(a), self.run_in(b)
        bystander = subprocess.Popen(["/bin/sleep", "120"], cwd=a, start_new_session=True)
        self.children.append(bystander)
        self.started.append(bystander.pid)
        stopped, left = e.clean(a)
        self.assertEqual(left, [])
        # The script that started the run too: it would go on to its next command.
        self.assertLessEqual(set(in_a), {p.pid for p in stopped})
        self.assertFalse([p for p in in_a if running(p)])
        self.assertFalse(os.path.exists(f"{a}/next"))
        self.assertTrue(all(running(p) for p in [*in_main, *in_b, bystander.pid]))
        # The main checkout holds the agents' worktrees: cleaning it must not reach them.
        e.clean(main)
        self.assertFalse([p for p in in_main if running(p)])
        self.assertTrue(all(running(p) for p in in_b))

    def test_clean_spares_the_command_it_runs_in(self):
        a = self.worktree("agent-a")
        command = (
            f'"{sys.executable}" "{a}/node_modules/.bin/playwright" test & '
            f"while [ ! -f pids ]; do sleep 0.1; done; "
            f'"{sys.executable}" "{SCRIPT}" clean "{a}" | (sleep 1; cat); echo "after $(cat pids)"'
        )
        shell = ["/bin/sh", "-c", command]
        run = subprocess.run(shell, cwd=a, start_new_session=True, stdout=subprocess.PIPE, timeout=60)
        out = run.stdout.decode()
        self.assertIn("0 still alive", out)
        self.assertIn("after ", out)
        self.assertFalse([p for p in out.rsplit("after ", 1)[1].split() if running(int(p))])

    def test_watch_stops_the_tree_at_the_limit(self):
        pids = self.run_in(self.worktree("agent-a"))[:3]
        start = time.monotonic()
        e.watch(pids[0], 2, 0.2)
        self.assertGreaterEqual(time.monotonic() - start, 2)
        self.assertFalse([p for p in pids if running(p)])

    def test_watch_stops_what_a_killed_runner_leaves(self):
        pids = self.run_in(self.worktree("agent-a"))[:3]
        watchdog = subprocess.Popen([sys.executable, SCRIPT, "watch", str(pids[0]), "100"])
        time.sleep(2)
        os.kill(pids[0], signal.SIGKILL)
        self.assertEqual(watchdog.wait(30), 0)
        self.assertFalse([p for p in pids if running(p)])

    def test_subagent_stop_cleans_its_own_worktree_only(self):
        a, b = self.run_in(self.worktree("agent-a1")), self.run_in(self.worktree("agent-b1"))
        for agent in ("", "../b1", "none"):
            event = {"hook_event_name": "SubagentStop", "agent_id": agent}
            self.assertEqual(self.hook(event).returncode, 0)
        self.assertTrue(all(running(p) for p in a + b))
        out = self.hook({"hook_event_name": "SubagentStop", "agent_id": "a1"})
        self.assertIn("leftover test processes stopped", json.loads(out.stdout)["systemMessage"])
        self.assertFalse([p for p in a if running(p)])
        self.assertTrue(all(running(p) for p in b))

    def test_worktree_remove_cleans_first(self):
        a = self.run_in(self.worktree("agent-a1"))

        def bash(command: str) -> int:
            event = {"hook_event_name": "PreToolUse", "tool_name": "Bash", "cwd": self.root}
            return self.hook({**event, "tool_input": {"command": command}}).returncode

        self.assertEqual(bash("git status"), 0)
        self.assertEqual(bash(f"ls {self.root}/.claude/worktrees/agent-a1"), 0)
        self.assertEqual(bash("for w in a b; do git worktree remove $w; done"), 2)
        self.assertTrue(all(running(p) for p in a))
        w = f"M={self.root}; W=$M/.claude/worktrees/agent-a1"
        self.assertEqual(bash(f"{w}; git -C $M worktree remove $W && echo ok"), 0)
        self.assertFalse([p for p in a if running(p)])


class Rules(unittest.TestCase):
    """What is told apart in a process table, without processes."""

    W = "/r/.claude/worktrees/agent-a"

    def table(self, *rows) -> tuple:
        procs = {pid: e.Proc(pid, ppid, pgid, "t", cmd) for pid, ppid, pgid, cmd, _ in rows}
        return procs, {pid: cwd for pid, _, _, _, cwd in rows}

    def left(self, worktree: str, *rows) -> list:
        return [p.pid for p in e.leftovers(*self.table(*rows), worktree)]

    def test_orphaned_worker_and_browser(self):
        worker = f"node {self.W}/node_modules/playwright/lib/worker/workerProcessEntry.js"
        browser = "/h/Library/Caches/ms-playwright/webkit-1"
        found = self.left(
            self.W,
            (10, 1, 9, worker, self.W),
            (20, 1, 20, f"bash {browser}/pw_run.sh --headless", self.W),
            (21, 20, 20, f"{browser}/Playwright --headless", self.W),
            (30, 1, 30, "/h/.cache/ms-playwright/chromium-1/chrome", self.W + "b"),
        )
        self.assertEqual(found, [10, 20, 21])

    def test_the_mcp_server_and_its_browser_are_the_sessions(self):
        found = self.left(
            self.W,
            (10, 5, 5, "node /h/.npm/_npx/1/node_modules/.bin/playwright-mcp", self.W),
            (11, 10, 11, "/h/Library/Caches/ms-playwright/chromium-1/chrome", self.W),
        )
        self.assertEqual(found, [])

    def test_a_dev_server_counts_in_a_linked_worktree_only(self):
        vite = "node {}/node_modules/.bin/vite --port 4510"
        self.assertEqual(self.left(self.W, (10, 1, 10, vite.format(self.W), "/")), [10])
        self.assertEqual(self.left("/r", (10, 1, 10, vite.format("/r"), "/r")), [])

    def test_the_persons_shell_is_left(self):
        runner = f"node {self.W}/node_modules/.bin/playwright test"
        found = self.left(self.W, (10, 1, 10, "fish -l", self.W), (11, 10, 11, runner, self.W))
        self.assertEqual(found, [11])

    def test_awaited_only_under_claude(self):
        claude = (5, 1, 5, "/opt/homebrew/bin/claude --settings x", "/r")
        run = (11, 10, 10, "node x", self.W)
        waited = self.table(claude, (10, 5, 10, "zsh -c x", self.W), run)
        self.assertTrue(e.awaited(*waited, self.W))
        detached = self.table(claude, (10, 1, 10, "zsh cap.sh", self.W), run)
        self.assertFalse(e.awaited(*detached, self.W))
        elsewhere = self.table(claude, (10, 5, 10, "zsh -c x", "/r"))
        self.assertFalse(e.awaited(*elsewhere, self.W))

    def test_removed_worktrees(self):
        cases = {
            "git worktree remove -f /w/a": ["/w/a"],
            'W="/w/a b"; git worktree remove "$W" 2>&1': ["/w/a b"],
            "git worktree unlock .c/x; git worktree remove .c/x && git branch -d t": ["/cwd/.c/x"],
            "git -C /m worktree remove w1; git worktree remove /w/2": ["/m/w1", "/w/2"],
            "git worktree list; echo removed": [],
        }
        for command, paths in cases.items():
            self.assertEqual(e.removed_worktrees(command, "/cwd"), paths, command)


if __name__ == "__main__":
    unittest.main()

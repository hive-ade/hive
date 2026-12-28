#!/usr/bin/env python3
"""Stops the Playwright processes of ONE worktree or ONE run: runner, workers, browsers, dev server.

  e2e_clean.py clean [<worktree>]   stops what is left of the worktree's runs (default: the current
                                    one); exits 1 if something is still alive. Works after the
                                    worktree was deleted.
  e2e_clean.py list [<worktree>]    prints what `clean` would stop, and stops nothing.
  e2e_clean.py watch <pid> <secs>   started by e2e/watchdog.ts for the runner <pid>: stops its
                                    process tree after <secs>, and what it left once it is gone.
  e2e_clean.py hook                 the Claude Code hooks SubagentStop and PreToolUse (Bash), the
                                    event on stdin (.claude/settings.json).

Why Playwright alone is not enough: a worker blocked in a synchronous call (`spawnSync` on a hung
`cwebp`) answers no message, so no test timeout fires, and past `globalTimeout` the runner exits
and leaves the worker and its browser behind.

Never by name: a process is of a worktree by its cwd, or by the path of the Playwright or Vite it
runs. Runs on macOS and Linux, on the stock python3 3.9. Tests: scripts/test_e2e_clean.py
"""
from __future__ import annotations

import json
import os
import re
import signal
import subprocess
import sys
import time
from typing import Callable, NamedTuple

GRACE = 3.0  # seconds between SIGTERM and SIGKILL
# The runner (`…/.bin/playwright test`, not `playwright-mcp`), its workers, and the browsers.
PLAYWRIGHT = re.compile(
    r"\S*/\.bin/playwright\s+test\b|\S*/node_modules/playwright/lib/\S+|^(?:\S*sh )?\S*/ms-playwright/\S+"
)
VITE = re.compile(r"\S*/\.bin/vite(?=\s|$)")
MCP = re.compile(r"playwright-mcp|@playwright/mcp")
NESTED = "/.claude/worktrees/"


class Proc(NamedTuple):
    pid: int
    ppid: int
    pgid: int
    start: str  # with the pid, tells a process from a later one given the same pid
    command: str


Table = dict  # pid -> Proc


def processes() -> Table:
    """This user's live processes."""
    out = subprocess.run(
        ["ps", "-axww", "-o", "pid=,ppid=,pgid=,uid=,stat=,lstart=,command="],
        stdout=subprocess.PIPE, env={**os.environ, "LC_ALL": "C"}, check=True,
    ).stdout.decode(errors="replace")
    table = {}
    for line in out.splitlines():
        f = line.split(None, 10)
        if len(f) == 11 and int(f[3]) == os.getuid() and not f[4].startswith("Z"):
            table[int(f[0])] = Proc(int(f[0]), int(f[1]), int(f[2]), " ".join(f[5:10]), f[10])
    return table


def cwds(table: Table) -> dict:
    """The current directory of each process that shows it, a deleted one included."""
    found = {}
    if os.path.isdir("/proc/self"):
        for pid in table:
            try:
                found[pid] = re.sub(r" \(deleted\)$", "", os.readlink(f"/proc/{pid}/cwd"))
            except OSError:
                pass
        return found
    # lsof exits 1 when any process could not be read: what it printed still counts.
    out = subprocess.run(
        ["lsof", "-w", "-u", str(os.getuid()), "-a", "-d", "cwd", "-Fpn"],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=False,
    ).stdout.decode(errors="replace")
    pid = 0
    for line in out.splitlines():
        if line[0] == "p":
            pid = int(line[1:])
        elif line[0] == "n":
            found[pid] = line[1:]
    return found


def ancestors(table: Table, pid: int) -> list:
    """The parents of `pid`, nearest first."""
    chain = []
    while pid in table and table[pid].ppid not in chain and table[pid].ppid > 1:
        pid = table[pid].ppid
        chain.append(pid)
    return chain


def descendants(table: Table, roots: set) -> set:
    """`roots` and every process under them."""
    found, grew = set(roots), True
    while grew:
        more = {p.pid for p in table.values() if p.ppid in found} - found
        found |= more
        grew = bool(more)
    return found


def inside(path: str, worktree: str) -> bool:
    """`path` is in `worktree`, and not in an agent's worktree that lies under it."""
    if path != worktree and not path.startswith(worktree + "/"):
        return False
    return not path[len(worktree):].startswith(NESTED)


def leftovers(table: Table, cwd: dict, worktree: str) -> list:
    """The processes of the worktree's Playwright runs: the runs, the job (script, pipe) that
    started each one, and all that they started. Never this process nor a parent of it."""
    mine = {os.getpid(), *ancestors(table, os.getpid())}
    linked = NESTED in worktree or os.path.isfile(os.path.join(worktree, ".git"))

    def seed(p: Proc) -> bool:
        match = PLAYWRIGHT.search(p.command)
        # The main checkout's dev server may be the human's (`tauri dev`): only a linked
        # worktree's counts by itself.
        if not match and linked:
            match = VITE.search(p.command)
        if not match:
            return False
        at = cwd.get(p.pid, "")
        if not inside(at, worktree):
            # Its cwd decides when it is another worktree's; elsewhere, the program's path does.
            if NESTED in at or not inside(match.group(0).split()[0], worktree):
                return False
        return not any(MCP.search(table[a].command) for a in [p.pid, *ancestors(table, p.pid)] if a in table)

    seeds = {p.pid for p in table.values() if seed(p)}
    jobs = {table[pid].pgid for pid in seeds}
    # A run started by the very command that cleans shares its job: there only the run's parents
    # count, not what the cleaning is piped to.
    parents = {a for pid in seeds for a in ancestors(table, pid)}
    own = table[os.getpid()].pgid if os.getpid() in table else 0
    job = {
        p.pid for p in table.values()
        if p.pgid in jobs and inside(cwd.get(p.pid, ""), worktree) and (p.pgid != own or p.pid in parents)
    }
    found = descendants(table, (seeds | job) - mine)
    return [table[pid] for pid in sorted(found - mine)]


def stop(find: Callable[[], list]) -> tuple:
    """Stops what `find` returns, SIGTERM then SIGKILL, and looks again for what those started
    meanwhile. Returns what it stopped and what is still alive."""
    stopped = {}
    for _ in range(3):
        victims = {(p.pid, p.start): p for p in find()}
        if not victims:
            break
        stopped.update(victims)
        for sig in (signal.SIGTERM, signal.SIGKILL):
            deadline = time.monotonic() + GRACE
            for p in alive(victims):
                try:
                    os.kill(p.pid, sig)
                except ProcessLookupError:
                    pass
            while alive(victims) and time.monotonic() < deadline:
                time.sleep(0.1)
    return list(stopped.values()), find()


def alive(procs: dict) -> list:
    table = processes()
    return [p for p in procs.values() if p.pid in table and table[p.pid].start == p.start]


def clean(worktree: str) -> tuple:
    def find() -> list:
        table = processes()
        return leftovers(table, cwds(table), worktree)

    return stop(find)


def watch(runner: int, limit: float, interval: float = 1.0) -> None:
    """Follows the runner's process tree, so that what it leaves is known once it is gone."""
    deadline = time.monotonic() + limit
    seen: dict = {}

    def tree() -> list:
        table = processes()
        same = {p.pid for p in alive(seen)}
        if runner in table and not seen:
            same = {runner}
        me = descendants(table, {os.getpid()})
        for pid in descendants(table, same) - me:
            seen[(pid, table[pid].start)] = table[pid]
        return alive(seen)

    while any(p.pid == runner for p in tree()) and time.monotonic() < deadline:
        time.sleep(interval)
    stop(tree)


def awaited(table: Table, cwd: dict, worktree: str) -> bool:
    """A command of the worktree still runs under Claude Code (`run_in_background`): its end
    wakes the agent again. One started with `&` or `nohup` lost that parent: nobody waits for it."""
    mine = {os.getpid(), *ancestors(table, os.getpid())}
    for p in table.values():
        if p.pid not in mine and inside(cwd.get(p.pid, ""), worktree):
            for a in ancestors(table, p.pid):
                if a in table and os.path.basename(table[a].command.split()[0]) == "claude":
                    return True
    return False


def removed_worktrees(command: str, cwd: str) -> list:
    """The paths a shell command gives to `git worktree remove`, its own `VAR=value`s expanded."""
    word = r"""("[^"]*"|'[^']*'|[^\s;&|()<>]+)"""
    values = {n: v.strip("\"'") for n, v in re.findall(rf"(?:^|[\s;&|(])(\w+)={word}", command)}

    def expand(text: str) -> str:
        for _ in range(5):  # a value may name another variable
            text = re.sub(r"\$\{?(\w+)\}?", lambda m: values.get(m.group(1), m.group(0)), text)
        return text

    paths = []
    git = rf"\bgit((?:\s+-C\s+{word})?)\s+worktree\s+remove((?:\s+(?:-f|--force))*)\s+{word}"
    for m in re.finditer(git, command):
        base = expand((m.group(2) or "").strip("\"'"))
        paths.append(os.path.join(cwd, base, expand(m.group(4).strip("\"'"))))
    return paths


def hook(event: dict) -> int:
    root = os.environ.get("CLAUDE_PROJECT_DIR") or event.get("cwd", "")
    root = os.path.realpath(root.split(NESTED)[0])
    if event.get("hook_event_name") == "SubagentStop":
        agent = re.sub(r"^agent-", "", str(event.get("agent_id", "")))
        if not re.fullmatch(r"[\w-]+", agent):
            return 0
        worktree = f"{root}{NESTED}agent-{agent}"
        table = processes()
        if awaited(table, cwds(table), worktree):
            return 0  # this hook runs again when the agent, woken by that command, stops
        worktrees = [worktree]
    else:
        command = str((event.get("tool_input") or {}).get("command", ""))
        worktrees = [os.path.realpath(p) for p in removed_worktrees(command, event.get("cwd") or root)]
        if any("$" in w for w in worktrees):
            print("write the worktree's path out in `git worktree remove <path>`: its leftover"
                  " test processes are stopped first (scripts/e2e_clean.py)", file=sys.stderr)
            return 2
    notes = []
    for worktree in worktrees:
        if worktree == root:
            continue
        stopped, left = clean(worktree)
        if stopped:
            notes.append(f"{len(stopped)} leftover test processes stopped in {worktree}"
                         + (f", {len(left)} still alive" if left else ""))
    if notes:
        print(json.dumps({"systemMessage": "; ".join(notes)}))
    return 0


def show(procs: list) -> None:
    for p in procs:
        print(f"  {p.pid} (parent {p.ppid}, since {p.start}) {p.command[:150]}")


def main(args: list) -> int:
    if args == ["hook"]:
        return hook(json.load(sys.stdin))
    if len(args) == 3 and args[0] == "watch" and int(args[1]) > 1:
        watch(int(args[1]), float(args[2]))
        return 0
    if args and args[0] in ("clean", "list") and len(args) <= 2:
        where = args[1] if len(args) == 2 else subprocess.run(
            ["git", "rev-parse", "--show-toplevel"], stdout=subprocess.PIPE, check=True,
        ).stdout.decode().strip()
        worktree = os.path.realpath(where)
        if args[0] == "list":
            table = processes()
            show(leftovers(table, cwds(table), worktree))
            return 0
        stopped, left = clean(worktree)
        print(f"{worktree}: {len(stopped)} test processes stopped, {len(left)} still alive")
        show(left or stopped)
        return 1 if left else 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

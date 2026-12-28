import { expect, test } from "bun:test";
import type { AgentStatus, Stuck } from "./protocol";
import { stuckLine, stuckLines, stuckLong } from "./stuck";

const NOW = 1_700_000_000_000;
const repeating = (tool: string): Stuck => ({ kind: "repeating", tool, times: 7, secs: 180 });
const long = (tool: string, minutes: number): Stuck => ({
  kind: "long",
  tool,
  since_ms: NOW - minutes * 60_000,
});

test("a sign reads as what repeats, or for how long", () => {
  expect(stuckLine(repeating("Bash"), NOW)).toBe("Same command 7× in 3 min");
  expect(stuckLine(repeating("PowerShell"), NOW)).toBe("Same command 7× in 3 min");
  expect(stuckLine(repeating("Edit"), NOW)).toBe("Same Edit call 7× in 3 min");
  expect(stuckLine(long("Bash", 40.9), NOW)).toBe("40 min in the same command");
  expect(stuckLine(long("mcp__db__query", 60), NOW)).toBe("1 h in the same mcp__db__query call");
  expect(stuckLine(long("Bash", 125), NOW)).toBe("2 h 5 min in the same command");
  // A remote host's clock ahead of this one.
  expect(stuckLine(long("Bash", -3), NOW)).toBe("0 min in the same command");
});

test("the agent's own sign comes first, then each subagent's by its name", () => {
  const sub = (name: string | null, type: string | null, stuck?: Stuck) => ({
    id: `${name}${type}`,
    agent_type: type,
    teammate_name: name,
    state: "working" as const,
    worktree: null,
    activity: null,
    since_ms: 0,
    stuck,
  });
  const status = (stuck: Stuck | undefined, subagents: AgentStatus["subagents"]): AgentStatus => ({
    state: "working",
    urgency: 2,
    pending: false,
    interrupted: false,
    alert: null,
    notify: false,
    activity: null,
    since_ms: 0,
    subagents,
    stuck,
  });
  const all = status(repeating("Bash"), [
    sub("ana", "Explore", repeating("Edit")),
    sub(null, "Plan", undefined),
    sub(null, "Explore", long("Bash", 21)),
    sub(null, null, repeating("Bash")),
  ]);
  expect(stuckLines(all, NOW).split("\n")).toEqual([
    "Same command 7× in 3 min",
    "ana: Same Edit call 7× in 3 min",
    "Explore: 21 min in the same command",
    "subagent: Same command 7× in 3 min",
  ]);
  expect(stuckLines(undefined, NOW)).toBe("");
  expect(stuckLines(status(undefined, []), NOW)).toBe("");
  // Only a time grows.
  expect(stuckLong(all)).toBe(true);
  expect(stuckLong(status(long("Bash", 21), []))).toBe(true);
  expect(stuckLong(status(repeating("Bash"), []))).toBe(false);
  expect(stuckLong(undefined)).toBe(false);
});

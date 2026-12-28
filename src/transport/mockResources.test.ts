import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import type { ServiceMessage } from "../protocol";
import { MOCK_LEFT, MOCK_REFUSED, mockResources } from "./mockResources";

beforeEach(() => void jest.useFakeTimers());
afterEach(() => void jest.useRealTimers());

const place = { cwd: "/r", worktree: "/r" };

function service() {
  const sent: ServiceMessage[] = [];
  const terminals = [
    { ...place, id: 1, agent: null },
    { ...place, id: 2, agent: { id: "s", title: null } },
  ];
  return {
    ...mockResources(
      (m) => void sent.push(m),
      () => terminals,
    ),
    /** The messages since the last call. */
    told: () => sent.splice(0),
  };
}

test("it measures only while it is watched, CPU from the second sample on", async () => {
  const { told, ...fake } = service();
  jest.advanceTimersByTime(5000);
  expect(told()).toEqual([]);
  await fake.watchResources();
  const [first, ...none] = told();
  expect(none).toEqual([]);
  if (first?.type !== "resources") throw new Error("no resources");
  // The most memory first; its sums are its processes'.
  expect(first.terminals.map((t) => t.id)).toEqual([2, 1]);
  const [agents] = first.terminals;
  expect(agents?.processes.map((p) => p.name)).toEqual([
    "claude",
    "node vite",
    "node server-github",
    "fish",
  ]);
  expect(agents?.memory).toBe(agents?.processes.reduce((sum, p) => sum + p.memory, 0) ?? 0);
  expect([agents?.cpu, agents?.processes[0]?.cpu, first.left[0]?.cpu]).toEqual([null, null, null]);
  jest.advanceTimersByTime(500);
  const [second] = told();
  if (second?.type !== "resources") throw new Error("no resources");
  expect(second.terminals[0]?.cpu).toBe(642 + 221 + 12);
  expect(second.left.map((p) => [p.cpu, p.cwd, p.worktree])).toEqual([
    [35, MOCK_LEFT[0]?.at ?? "", MOCK_LEFT[0]?.at ?? ""],
    [4, "/", null],
  ]);
  expect(second.left.map((p) => [p.below, p.below_more])).toEqual([
    [["esbuild"], 0],
    [[], 0],
  ]);
  jest.advanceTimersByTime(4000);
  expect(told()).toHaveLength(2);
  // Asked again, one timer only.
  await fake.watchResources();
  told();
  jest.advanceTimersByTime(500);
  expect(told()).toHaveLength(1);
  await fake.unwatchResources();
  jest.advanceTimersByTime(5000);
  expect(told()).toEqual([]);
});

test("a left process ends, but the one the system keeps", async () => {
  const { told, ...fake } = service();
  const [vite, postgres] = MOCK_LEFT as [(typeof MOCK_LEFT)[0], (typeof MOCK_LEFT)[0]];
  const ended = { type: "process_ended" as const, pid: vite.pid, started: vite.started };
  await fake.endProcess(vite.pid, vite.started + 1);
  await fake.watchResources();
  const listed = () => {
    const last = told().at(-1);
    return last?.type === "resources" ? last.left.map((p) => p.pid) : [];
  };
  expect(listed()).toEqual([vite.pid, postgres.pid]);
  await fake.endProcess(vite.pid, vite.started);
  await fake.endProcess(postgres.pid, postgres.started);
  expect(told()).toEqual([
    { ...ended, error: null },
    { ...ended, pid: postgres.pid, started: postgres.started, error: MOCK_REFUSED },
  ]);
  jest.advanceTimersByTime(500);
  expect(listed()).toEqual([postgres.pid]);
  await fake.unwatchResources();
});

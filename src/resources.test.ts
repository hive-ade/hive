import { afterEach, expect, test } from "bun:test";
import type { HostMessage, ProcessUse, Resources } from "./protocol";
import { apply } from "./reduce";
import { cpuText, memoryText, openResources, processKey } from "./resources";
import { initialState, useHive } from "./store";

afterEach(() => useHive.setState(initialState, true));

const process = (pid: number): ProcessUse => ({ pid, started: 1, name: "node", cpu: 0, memory: 0 });
const sent = (...pids: number[]): Resources => ({
  available: true,
  memory: "resident",
  terminals: [],
  left: pids.map((pid) => ({
    ...process(pid),
    cwd: null,
    worktree: null,
    below: [],
    below_more: 0,
  })),
  left_more: 0,
});
const view = () => useHive.getState().resources;

test("CPU and memory as text: unknown is never 0", () => {
  expect([null, 0, 4, 99, 100, 1504, 12_000].map(cpuText)).toEqual([
    "measuring",
    "0%",
    "0.4%",
    "9.9%",
    "10%",
    "150%",
    "1200%",
  ]);
  const mb = 1024 * 1024;
  expect([0, mb - 1, mb, 1.6 * mb, 1023 * mb, 1023.6 * mb, 1536 * mb].map(memoryText)).toEqual([
    "<1 MB",
    "<1 MB",
    "1 MB",
    "2 MB",
    "1023 MB",
    "1.0 GB",
    "1.5 GB",
  ]);
});

test("only the host it is open on fills the dialog", () => {
  const resources = (host?: string) =>
    apply({ type: "resources", ...sent(1), ...(host && { host }) } as HostMessage);
  resources();
  expect(view()).toBeNull();
  openResources("gpu", "gpu s");
  expect(useHive.getState().modal).toBe("resources");
  resources();
  const ended = { type: "process_ended", pid: 1, started: 1, error: "no" } as const;
  apply({ ...ended, host: "gpu" } as HostMessage);
  expect(view()).toEqual({ host: "gpu", agent: "gpu s", sent: null, ending: {} });
  resources("gpu");
  expect(view()).toEqual({ host: "gpu", agent: "gpu s", sent: sent(1), ending: {} });
  apply(ended);
  expect(view()?.ending).toEqual({});
  openResources(null);
  expect(view()).toEqual({ host: null, agent: null, sent: null, ending: {} });
});

test("an ended process leaves the list at once; why one was not stays until it goes", () => {
  openResources(null);
  apply({ type: "resources", ...sent(1, 2, 3) });
  const [one, two] = [process(1), process(2)].map(processKey) as [string, string];
  apply({ type: "process_ended", pid: 1, started: 1, error: "refused" });
  apply({ type: "process_ended", pid: 2, started: 9, error: null });
  expect(view()?.sent?.left.map((p) => p.pid)).toEqual([1, 2, 3]);
  apply({ type: "process_ended", pid: 2, started: 1, error: null });
  expect(view()?.sent?.left.map((p) => p.pid)).toEqual([1, 3]);
  expect(view()?.ending).toEqual({ [one]: "refused" });
  useHive.setState((s) => ({
    resources: s.resources && { ...s.resources, ending: { [one]: "refused", [two]: null } },
  }));
  apply({ type: "resources", ...sent(1) });
  expect(view()?.ending).toEqual({ [one]: "refused" });
  apply({ type: "resources", ...sent() });
  expect(view()?.ending).toEqual({});
});

import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { notice } from "../../test/notice";
import { type HiveState, initialState, useHive } from "../store";
import { closeTerminal, mountTerminals, openTerminal, terminal } from "../terminals";
import { transport } from "../transport";
import { noSelection, pasteToAgent, reference, referenceTarget, sendReference } from "./reference";
import { savePick } from "./target";

afterEach(() => {
  mock.restore();
  window.localStorage.clear();
  useHive.setState(initialState, true);
});

test("a reference names the path and its lines, with a trailing space", () => {
  expect(reference("src/checkout/validators.ts", { from: 44, to: 46 })).toBe(
    "@src/checkout/validators.ts (lines 44–46) ",
  );
  expect(reference("a.ts", { from: 7, to: 7 })).toBe("@a.ts (line 7) ");
  expect(reference("docs/my notes.md", { from: 1, to: 2 })).toBe(
    '@"docs/my notes.md" (lines 1–2) ',
  );
});

const wt = "/home/u/shop";
const agent = (id: string, terminal: number) => ({
  id,
  terminal,
  project: wt,
  worktree: wt,
  cwd: wt,
});
// Tab 2, active, is a plain terminal of the worktree (a dev server); 1 and 3 run its agents.
const ready: Partial<HiveState> = {
  openFile: { worktree: wt, path: "src/a.ts" },
  selectedLines: { from: 3, to: 5 },
  tabs: [1, 2, 3].map((id) => ({ id, cwd: wt })),
  activeTab: 2,
  agents: { a: agent("a", 1) },
};
const target = (patch: Partial<HiveState>, chosen?: number) =>
  referenceTarget({ ...initialState, ...ready, ...patch }, chosen);
const text = "@src/a.ts (lines 3–5) ";

test("the target is an agent of the file's worktree, never the active plain terminal", () => {
  expect(target({})).toEqual({ terminal: 1, text });
  const two = { a: agent("a", 1), b: agent("b", 3) };
  expect(target({ agents: two })).toEqual({ terminal: 1, text });
  expect(target({ agents: two }, 3)).toEqual({ terminal: 3, text });
  savePick(wt, "b");
  expect(target({ agents: two })).toEqual({ terminal: 3, text });
});

test("without selected lines or an agent in that worktree, it says why", () => {
  expect(target({ selectedLines: null })).toEqual({ why: "Select lines to send their reference" });
  expect(target({ openFile: null })).toEqual({ why: "Select lines to send their reference" });
  expect(noSelection({ openFile: null, selectedLines: null })).toBe(
    "Select lines to send their reference",
  );
  expect(noSelection({ ...initialState, ...ready })).toBeNull();
  expect(target({ agents: {} })).toEqual({ why: "No agent in this worktree" });
  expect(target({}, 2)).toEqual({ why: "That agent has ended" });
});

test("sending pastes the reference without Enter and shows the agent's tab, or says why not", async () => {
  const write = spyOn(transport, "writeTerminal").mockImplementation(async () => {});
  sendReference();
  expect(write).not.toHaveBeenCalled();
  const host = document.body.appendChild(document.createElement("div"));
  const unmount = mountTerminals(host);
  const id = await openTerminal(wt);
  await new Promise((resolve) => setTimeout(resolve, 10));
  write.mockClear();
  const send = (path: string) => {
    const openFile = { worktree: wt, path };
    const agents = { a: agent("a", id) };
    useHive.setState({ ...ready, openFile, agents, tabs: [{ id, cwd: wt }], fileShown: true });
    useHive.setState({ notices: [] });
    sendReference();
    const said = notice();
    // Refused, the user stays at their file (38.15).
    const sent = { fileShown: false, activeTab: id };
    const stayed = { fileShown: true, activeTab: ready.activeTab };
    expect(useHive.getState()).toMatchObject(said ? stayed : sent);
    return said;
  };
  // Its program asked for no bracketed paste (38.15): only a line break could run something.
  expect(send("src/a.ts")).toBeNull();
  expect(send("a\nb.ts")).toStartWith("Cannot paste into the agent: Hive has not seen the program");
  expect(send("a\rb.ts")).toStartWith("Cannot paste into the agent: Hive has not seen the program");
  const key =
    "Cannot paste into the agent: the text holds a control character, which the program would take for a key";
  expect(send("a\x1b.ts")).toBe(key);
  await new Promise<void>((resolve) => terminal(id)?.write("\x1b[?2004h", resolve));
  expect(send("a\x1b[201~\n.ts")).toBe(key);
  expect(write.mock.calls).toEqual([[id, text]]);
  write.mockClear();
  expect(send("src/a.ts")).toBeNull();
  // A line break in a file's name is part of the paste, never an Enter of its own.
  expect(send("a\nb.ts")).toBeNull();
  expect(write.mock.calls).toEqual([
    [id, `\x1b[200~${text}\x1b[201~`],
    [id, '\x1b[200~@"a\rb.ts" (lines 3–5) \x1b[201~'],
  ]);
  closeTerminal(id);
  unmount();
  host.remove();
});

test("a terminal not yet shown knows whether its program takes pasted text", async () => {
  const write = spyOn(transport, "writeTerminal").mockImplementation(async () => {});
  const host = document.body.appendChild(document.createElement("div"));
  const unmount = mountTerminals(host);
  const first = await openTerminal(wt);
  const id = await openTerminal(wt, undefined, null, false);
  await new Promise((resolve) => setTimeout(resolve, 10));
  write.mockClear();
  useHive.setState({ activeTab: first });
  expect(pasteToAgent(id, "a\nb")).toStartWith("Hive has not seen the program");
  expect(useHive.getState().activeTab).toBe(first);
  await new Promise<void>((resolve) => terminal(id)?.write("\x1b[?2004h", resolve));
  expect(terminal(id)?.element).toBeUndefined();
  expect(pasteToAgent(id, "a\nb")).toBeNull();
  expect(useHive.getState().activeTab).toBe(id);
  expect(write.mock.calls).toEqual([[id, "\x1b[200~a\rb\x1b[201~"]]);
  // One this window does not have takes nothing, and says so.
  expect(pasteToAgent(999, "a", true)).toStartWith("Hive has not seen the program");
  closeTerminal(id);
  closeTerminal(first);
  unmount();
  host.remove();
});

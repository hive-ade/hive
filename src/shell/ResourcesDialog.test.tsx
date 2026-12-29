import { afterEach, beforeEach, expect, type Mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { App } from "../App";
import type { HostMessage, ProcessUse, Resources, TerminalUse } from "../protocol";
import { apply } from "../reduce";
import { openResources } from "../resources";
import { initialState, openModal, useHive } from "../store";
import { transport } from "../transport";
import { agentStatus, MOCK_REPOS } from "../transport/mock";

const [shop] = MOCK_REPOS;
const [, fixLogin] = shop.worktrees;
const MB = 1024 * 1024;

let watch: Mock<typeof transport.watchResources>;
let unwatch: Mock<typeof transport.unwatchResources>;
let end: Mock<typeof transport.endProcess>;
beforeEach(() => {
  watch = spyOn(transport, "watchResources").mockResolvedValue();
  unwatch = spyOn(transport, "unwatchResources").mockResolvedValue();
  end = spyOn(transport, "endProcess").mockResolvedValue();
});
afterEach(() => {
  cleanup();
  for (const spy of [watch, unwatch, end]) spy.mockRestore();
  useHive.setState(initialState, true);
});

const process = (pid: number, name: string, cpu: number | null = 10): ProcessUse => ({
  pid,
  started: pid,
  name,
  cpu,
  memory: 5 * MB,
});
const terminal = (id: number, more: Partial<TerminalUse> = {}): TerminalUse => ({
  id,
  cwd: "/tmp/x",
  worktree: null,
  opener: null,
  agent: null,
  cpu: 1230,
  memory: 2048 * MB,
  processes: [process(id * 10, "claude"), process(id * 10 + 1, "node vite")],
  more: 0,
  ...more,
});
const none = { below: [], below_more: 0 };
const vite = { ...process(4201, "node vite"), cwd: fixLogin.path, worktree: fixLogin.id, ...none };

const says = (resources: Partial<Resources>, host?: string) =>
  act(() =>
    apply({
      type: "resources",
      available: true,
      memory: "footprint",
      terminals: [],
      left: [],
      left_more: 0,
      ...resources,
      ...(host && { host }),
    } as HostMessage),
  );
function open(host: string | null = null, agent: string | null = null) {
  render(<App />);
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    apply({ type: "projects", projects: [shop] });
  });
  act(() => openResources(host, agent));
}
const dialog = () => screen.getByRole("dialog", { name: "CPU and memory" });
const cells = (row: HTMLElement) =>
  [...row.querySelectorAll("th, td")].map((cell) => cell.textContent);
const rows = (table: string) =>
  within(screen.getByRole("table", { name: table }))
    .getAllByRole("row")
    .slice(1)
    .map(cells);
const OPEN = "Open terminals";
const LEFT = "Left behind by closed terminals";

test("each terminal shows its sums and unfolds to its processes; it is asked for only while open", async () => {
  open();
  expect(watch.mock.calls).toEqual([[null]]);
  expect(within(dialog()).getByRole("status").textContent).toBe("Reading the processes…");
  says({
    terminals: [
      terminal(1, { agent: { id: "s", title: "fix the login" }, worktree: fixLogin.id }),
      terminal(2, { cpu: null, opener: "Bob", more: 3 }),
      terminal(3, { agent: { id: "t", title: null }, worktree: shop.path }),
    ],
  });
  expect(rows(OPEN)).toEqual([
    ["fix the loginshop / fix-login", "123%", "2.0 GB"],
    ["Terminal/tmp/x, opened by Bob", "measuring", "2.0 GB"],
    ["Claudeshop", "123%", "2.0 GB"],
  ]);
  // Its agent's state, idle until it is known.
  const state = () => screen.getAllByRole("img").map((cell) => cell.getAttribute("aria-label"));
  expect(within(dialog()).getAllByRole("img", { name: "idle" })).toHaveLength(2);
  act(() => {
    const place = { project: shop.id, worktree: fixLogin.path, cwd: fixLogin.path };
    apply({ type: "agent_detected", channel: 1, id: "s", ...place });
    apply({ type: "agent_state", id: "s", ...agentStatus("working"), subagents: [] });
  });
  expect(state()).toContain("working");

  const bob = screen.getByRole("button", { name: /opened by Bob/ });
  expect(bob.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(bob);
  expect(bob.getAttribute("aria-expanded")).toBe("true");
  expect(rows(OPEN).slice(2, 5)).toEqual([
    ["claude 20", "1.0%", "5 MB"],
    ["node vite 21", "1.0%", "5 MB"],
    ["and 3 more, counted above"],
  ]);
  // Unfolded as it is, in a new order too.
  says({ terminals: [terminal(9), terminal(2)] });
  expect(rows(OPEN)).toHaveLength(4);
  fireEvent.click(screen.getAllByRole("button", { name: /Terminal/ })[1] as HTMLElement);
  expect(rows(OPEN)).toHaveLength(2);
  expect(unwatch).not.toHaveBeenCalled();
  fireEvent.click(within(dialog()).getByRole("button", { name: "Close" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(unwatch.mock.calls).toEqual([[null]]);
  expect(watch).toHaveBeenCalledTimes(1);
});

test("opened for an agent, its terminal is unfolded and in view", () => {
  const scrolled = spyOn(HTMLElement.prototype, "scrollIntoView").mockReturnValue();
  open(null, "s");
  says({ terminals: [terminal(1), terminal(2, { agent: { id: "s", title: null } })] });
  expect(rows(OPEN).map(([name]) => name)).toEqual([
    "Terminal/tmp/x",
    "Claude/tmp/x",
    "claude 20",
    "node vite 21",
  ]);
  expect(scrolled).toHaveBeenCalledTimes(1);
  scrolled.mockRestore();
});

test("nothing open and nothing left say so, and what the memory is", () => {
  open();
  says({});
  expect(dialog().textContent).toContain("No terminal is open.");
  expect(dialog().textContent).toContain(`${LEFT}Nothing.`);
  expect(dialog().textContent).toContain("as in Activity Monitor");
  says({ memory: "resident" });
  expect(dialog().textContent).toContain("what processes share is counted in each of them");
  expect(screen.queryByRole("table")).toBeNull();
  // Native Windows.
  says({ available: false });
  expect(dialog().textContent).toContain("Hive cannot read what processes use on Windows.");
  expect(dialog().textContent).not.toContain(LEFT);
});

test("a left process is ended after a confirmation that names it", async () => {
  open();
  const lost = { ...process(7, "postgres"), cwd: null, worktree: null, ...none };
  says({ left: [vite, lost], left_more: 2 });
  expect(rows(LEFT)).toEqual([
    ["node vite 4201shop / fix-login", "1.0%", "5 MB", "End…"],
    ["postgres 7", "1.0%", "5 MB", "End…"],
  ]);
  expect(dialog().textContent).toContain("and 2 more");
  const button = (name: string) => screen.getByRole("button", { name });
  fireEvent.click(button("End postgres (process 7)…"));
  const asked = () => screen.queryByRole("dialog", { name: /^End .*\?$/ });
  expect(asked()?.textContent).toContain(
    "postgres (process 7) was left running by a closed terminal. It may have been started on purpose, and other programs may be using it.",
  );
  expect(asked()?.textContent).not.toContain("What it started");
  fireEvent.click(button("Cancel"));
  expect(asked()).toBeNull();
  expect(end).not.toHaveBeenCalled();

  fireEvent.click(button("End node vite (process 4201)…"));
  expect(asked()?.textContent).toContain("End node vite?");
  expect(asked()?.textContent).toContain("in shop / fix-login. It may have been started");
  // The dialog stays under the question, still measuring.
  expect(unwatch).not.toHaveBeenCalled();
  await act(async () => fireEvent.click(button("End")));
  expect(end.mock.calls).toEqual([[4201, 4201, null]]);
  expect(rows(LEFT)[0]?.[3]).toBe("Ending…");
  act(() => apply({ type: "process_ended", pid: 4201, started: 4201, error: "refused" }));
  expect(screen.getByRole("alert").textContent).toBe("Not ended: refused");
  // Asked again, by the keyboard, it goes, and the keyboard stays in the dialog.
  act(() => button("End node vite (process 4201)…").focus());
  fireEvent.click(button("End node vite (process 4201)…"));
  await act(async () => fireEvent.click(button("End")));
  expect(screen.queryByRole("alert")).toBeNull();
  act(() => apply({ type: "process_ended", pid: 4201, started: 4201, error: null }));
  expect(rows(LEFT)).toHaveLength(1);
  expect(document.activeElement).toBe(within(dialog()).getByRole("button", { name: "Close" }));
  // The app could not even ask.
  end.mockRejectedValue("not connected");
  fireEvent.click(button("End postgres (process 7)…"));
  await act(async () => fireEvent.click(button("End")));
  expect(screen.getByRole("alert").textContent).toBe("Not ended: not connected");
});

test("the confirmation names what may stop with it", () => {
  open();
  const asks = (below: string[], below_more: number) => {
    says({ left: [{ ...vite, below, below_more }] });
    fireEvent.click(screen.getByRole("button", { name: /^End node vite/ }));
    const asked = screen.getByRole("dialog", { name: "End node vite?" }).textContent;
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    return asked;
  };
  expect(asks(["esbuild"], 0)).toContain("What it started may stop with it: esbuild.");
  expect(asks(["esbuild", "sass"], 3)).toContain("stop with it: esbuild, sass, and 3 more.");
});

test("the focus goes to Close only when what had it is gone", () => {
  open();
  const lost = { ...process(7, "postgres"), cwd: null, worktree: null, ...none };
  const button = (name: string) => screen.getByRole("button", { name });
  const [first, second] = ["End node vite (process 4201)…", "End postgres (process 7)…"] as const;
  const close = () => within(dialog()).getByRole("button", { name: "Close" });
  says({ left: [vite, lost] });
  const focused = button(second);
  act(() => focused.focus());
  // Its row moves: it keeps the focus.
  says({ left: [lost, vite] });
  expect(rows(LEFT).map(([name]) => name)).toEqual([
    "postgres 7",
    "node vite 4201shop / fix-login",
  ]);
  expect(document.activeElement).toBe(focused);
  // Another's row goes.
  says({ left: [lost] });
  expect(document.activeElement).toBe(focused);
  // The window behind another: still its place in the dialog.
  fireEvent.blur(focused);
  says({});
  expect(document.activeElement).toBe(close());
  // Nothing in the dialog has the focus (a button clicked in WebKit gets none): left so.
  says({ left: [vite, lost] });
  act(() => button(first).focus());
  act(() => button(first).blur());
  expect(document.activeElement).toBe(document.body);
  says({ left: [lost] });
  expect(document.activeElement).toBe(document.body);
  says({});
  expect(document.activeElement).toBe(document.body);
});

test("an answer that comes once it is closed changes nothing", async () => {
  open();
  says({ left: [vite] });
  let fail = (_: string) => {};
  end.mockReturnValue(new Promise((_, reject) => (fail = reject)));
  fireEvent.click(screen.getByRole("button", { name: /^End node vite/ }));
  await act(async () => fireEvent.click(screen.getByRole("button", { name: "End" })));
  act(() => useHive.setState({ modal: null, resources: null }));
  await act(async () => fail("late"));
  expect(useHive.getState().resources).toBeNull();
  // Shown with nothing to show: no dialog.
  act(() => openModal("resources"));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a host's is asked of it again once its link is back", async () => {
  unwatch.mockRejectedValue("not connected");
  const link = (state: object) =>
    act(async () => apply({ type: "host_link", host: "gpu", ...state } as HostMessage));
  render(<App />);
  await link({ state: "connected" });
  act(() => {
    apply({ type: "projects", projects: [shop], host: "gpu" } as HostMessage);
    openResources("gpu", "gpu s");
  });
  expect(watch.mock.calls).toEqual([["gpu"]]);
  expect(dialog().textContent).toContain("gpu");
  const agent = { id: "s", title: null };
  says({ terminals: [terminal(1, { agent, worktree: fixLogin.id })] }, "gpu");
  expect(rows(OPEN)[0]?.[0]).toBe("Claudeshop / fix-login");
  // Its agent is the host's: unfolded.
  expect(rows(OPEN)).toHaveLength(3);
  await link({ state: "reconnecting", reason: "x", retry_secs: 1 });
  expect(dialog().textContent).toContain("Not connected to gpu. This shows again once it is.");
  expect(unwatch.mock.calls).toEqual([["gpu"]]);
  await link({ state: "connected" });
  expect(watch).toHaveBeenCalledTimes(2);
  // Not what it showed before.
  expect(within(dialog()).getByRole("status").textContent).toBe("Reading the processes…");
});

test("a request that fails says why", async () => {
  watch.mockRejectedValue("not connected");
  open();
  await act(async () => {});
  expect(screen.getByRole("alert").textContent).toBe(
    "Cannot read what the terminals use: not connected",
  );
});

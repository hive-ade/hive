import { afterEach, beforeEach, expect, type Mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { App } from "../App";
import type { AgentStatus, HostMessage } from "../protocol";
import { apply } from "../reduce";
import { initialState, openAgentMenu, openModal, useHive } from "../store";
import { transport } from "../transport";
import { agentStatus, MOCK_REPOS } from "../transport/mock";

let sent: Mock<typeof transport.markAgent>;
beforeEach(() => {
  sent = spyOn(transport, "markAgent").mockResolvedValue();
});
afterEach(() => {
  cleanup();
  sent.mockRestore();
  useHive.setState(initialState, true);
});

const [shop] = MOCK_REPOS as [(typeof MOCK_REPOS)[0]];
const NOTE = "Not waiting for you: nothing to be reminded of";

const says = (status: Partial<AgentStatus>) =>
  act(() =>
    apply({
      type: "agent_state",
      id: "s1",
      ...agentStatus("waiting_you"),
      subagents: [],
      ...status,
    }),
  );

/** The app with the agent "fix login" in terminal 1, in shop's main worktree. */
function open(status: Partial<AgentStatus> = {}) {
  render(<App />);
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    apply({ type: "projects", projects: [shop] });
    useHive.setState({ tabs: [{ id: 1, cwd: shop.path }], activeTab: 1, selection: shop.id });
    const place = { project: shop.id, worktree: shop.path, cwd: shop.path };
    apply({ type: "agent_detected", channel: 1, id: "s1", ...place });
    apply({ type: "agent_title", channel: 1, id: "s1", title: "fix login" });
  });
  says(status);
}

const row = () => document.querySelector(".tree-row.agent .row-main") as HTMLElement;
const tab = () => screen.getByRole("tab", { name: /fix login/ });
const bell = () => document.querySelector(".pending-bell") as HTMLElement;
const menu = () => screen.getByRole("menu", { name: "Agent fix login" });
const items = (of = menu()) =>
  within(of)
    .getAllByRole("menuitem")
    .map((item) => item.textContent);
const TIMELINE = "Timeline…";
const CPU = "CPU and memory…";
const REMIND = ["Remind me in 30 min", "Remind me in 1 h", "Remind me tomorrow"];

test("a seen agent's row has its menu: kept pending, by its keys, the focus back on the row", () => {
  open({ pending: false });
  row().focus();
  fireEvent.contextMenu(row());
  expect(items()).toEqual(["Keep pending", ...REMIND, TIMELINE, CPU]);
  const [keep, half] = within(menu()).getAllByRole("menuitem");
  expect(document.activeElement).toBe(keep as HTMLElement);
  fireEvent.keyDown(menu(), { key: "ArrowDown" });
  expect(document.activeElement).toBe(half as HTMLElement);
  fireEvent.keyDown(menu(), { key: "ArrowUp" });
  fireEvent.click(keep as HTMLElement);
  expect(sent.mock.calls).toEqual([["s1", { kind: "keep" }, null]]);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(row());
});

test("a kept agent is offered to stop; a pending one to be kept, or reminded of at the time chosen", () => {
  open({ kept: true });
  fireEvent.contextMenu(row());
  expect(items()).toEqual(["Stop keeping pending", ...REMIND, TIMELINE, CPU]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Stop keeping pending" }));
  expect(sent.mock.calls).toEqual([["s1", { kind: "clear" }, null]]);
  sent.mockClear();
  says({});
  fireEvent.contextMenu(row());
  expect(items()).toEqual(["Keep pending", ...REMIND, TIMELINE, CPU]);
  const before = Date.now();
  fireEvent.click(screen.getByRole("menuitem", { name: "Remind me in 30 min" }));
  const [id, mark, host] = sent.mock.calls[0] ?? [];
  expect([id, mark?.kind, host]).toEqual(["s1", "remind", null]);
  const at = (mark as { at_ms: number }).at_ms - before - 30 * 60_000;
  expect(at).toBeGreaterThanOrEqual(0);
  expect(at).toBeLessThan(5000);
});

test("while reminded, the row and the tab are muted with the time, and the menu cancels it", () => {
  open({ state: "waiting_permission" });
  expect(bell().textContent).toBe("1");
  const at = new Date();
  at.setHours(23, 59, 0, 0);
  says({ state: "waiting_permission", pending: false, remind_at: at.getTime() });
  expect(bell().textContent).toBe("");
  const label = "waiting for permission, reminder at 23:59";
  expect(screen.getAllByRole("img", { name: label })).toHaveLength(2);
  expect(row().querySelector(".label")?.getAttribute("data-muted")).toBe("true");
  expect(row().closest(".tree-row")?.getAttribute("title")).toContain("\nReminder at 23:59");
  expect(tab().closest("[title]")?.getAttribute("title")).toContain("Reminder");
  fireEvent.contextMenu(row());
  expect(items()).toEqual(["Keep pending", ...REMIND, "Cancel reminderat 23:59", TIMELINE, CPU]);
  fireEvent.click(screen.getByRole("menuitem", { name: /Cancel reminder/ }));
  expect(sent.mock.calls).toEqual([["s1", { kind: "clear" }, null]]);
});

test("the menu of an agent at work says there is nothing, and one that ends closes it", () => {
  open({ ...agentStatus("working") });
  fireEvent.contextMenu(row());
  expect(items()).toEqual([TIMELINE, CPU]);
  // Read after what the menu is about: the agent, its state's cell (36.1).
  const said = (menu().getAttribute("aria-describedby") ?? "").split(" ");
  expect(said.map((id) => document.getElementById(id)?.textContent)).toEqual(["fix login", NOTE]);
  // What it offers at any time: its numbered place (36.16).
  expect(document.activeElement).toBe(
    within(menu()).getByRole("menuitemcheckbox", { name: "Place 1" }),
  );
  // It waits meanwhile: the menu offers it.
  says({});
  expect(items()).toEqual(["Keep pending", ...REMIND, TIMELINE, CPU]);
  expect(document.getElementById(menu().getAttribute("aria-describedby") ?? "")?.textContent).toBe(
    "fix login",
  );
  act(() => apply({ type: "agent_removed", channel: 1, id: "s1" }));
  expect(screen.queryByRole("menu")).toBeNull();
});

test("the tab's menu has them first, only while its agent waits", () => {
  open({ pending: false });
  const tabMenu = () => {
    fireEvent.contextMenu(tab());
    return screen.getByRole("menu", { name: "Terminal" });
  };
  expect(items(tabMenu()).slice(0, 5)).toEqual(["Keep pending", ...REMIND, "Split right"]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Keep pending" }));
  expect(sent.mock.calls).toEqual([["s1", { kind: "keep" }, null]]);
  expect(screen.queryByRole("menu")).toBeNull();
  says({ ...agentStatus("working") });
  expect(items(tabMenu())[0]).toBe("Split right");
});

test("a row of the bell's list opens its agent's menu with the right arrow or a right click", () => {
  open();
  const listed = () => {
    fireEvent.click(bell());
    return within(screen.getByRole("menu", { name: "Notifications" })).getByRole("menuitem");
  };
  bell().focus();
  const item = listed();
  // Another key is the list's own.
  fireEvent.keyDown(item, { key: "ArrowDown" });
  expect(screen.queryByRole("menu", { name: "Agent fix login" })).toBeNull();
  fireEvent.keyDown(item, { key: "ArrowRight" });
  expect(screen.queryByRole("menu", { name: "Notifications" })).toBeNull();
  expect(items()).toEqual(["Keep pending", ...REMIND, TIMELINE, CPU]);
  expect(menu().contains(document.activeElement)).toBe(true);
  fireEvent.keyDown(menu(), { key: "Escape" });
  expect(document.activeElement).toBe(bell());
  fireEvent.contextMenu(listed(), { clientX: 5, clientY: 6 });
  fireEvent.click(screen.getByRole("menuitem", { name: "Remind me tomorrow" }));
  expect(sent.mock.calls[0]?.[1].kind).toBe("remind");
});

test("it opens the agent's timeline, never of a teammate's Hive (37.8)", () => {
  const watch = spyOn(transport, "watchTimeline").mockResolvedValue();
  const unwatch = spyOn(transport, "unwatchTimeline").mockResolvedValue();
  open();
  fireEvent.contextMenu(row());
  fireEvent.click(screen.getByRole("menuitem", { name: TIMELINE }));
  expect(screen.queryByRole("menu")).toBeNull();
  const dialog = screen.getByRole("dialog", { name: "Timeline" });
  expect(dialog.textContent).toContain("fix login");
  expect(watch.mock.calls).toEqual([["s1", null, null]]);
  const host = "alice@gpu";
  const you = { name: "bob", display: "Bob", role: "collaborator" };
  const place = { project: shop.id, worktree: shop.path, cwd: shop.path };
  act(() => {
    openModal(null);
    const link = { state: "connected", owner: "alice", you };
    apply({ type: "host_link", host, ...link } as HostMessage);
    apply({ type: "agent_detected", channel: 9, id: `${host} s2`, ...place, host } as HostMessage);
    openAgentMenu({ agent: `${host} s2`, x: 0, y: 0 });
  });
  const hers = screen.getByRole("menu", { name: "Agent Claude" });
  expect(within(hers).queryByRole("menuitem", { name: TIMELINE })).toBeNull();
  watch.mockRestore();
  unwatch.mockRestore();
});

test("it opens what the agent's terminal takes, never of a teammate's Hive (37.7)", () => {
  const watch = spyOn(transport, "watchResources").mockResolvedValue();
  open();
  fireEvent.contextMenu(row());
  fireEvent.click(screen.getByRole("menuitem", { name: CPU }));
  expect(screen.queryByRole("menu")).toBeNull();
  expect(screen.getByRole("dialog", { name: "CPU and memory" })).not.toBeNull();
  expect(useHive.getState().resources).toMatchObject({ host: null, agent: "s1" });
  watch.mockRestore();
  const host = "alice@gpu";
  const you = { name: "bob", display: "Bob", role: "collaborator" };
  const place = { project: shop.id, worktree: shop.path, cwd: shop.path };
  act(() => {
    openModal(null);
    const link = { state: "connected", owner: "alice", you };
    apply({ type: "host_link", host, ...link } as HostMessage);
    apply({ type: "agent_detected", channel: 9, id: `${host} s2`, ...place, host } as HostMessage);
    openAgentMenu({ agent: `${host} s2`, x: 0, y: 0 });
  });
  const hers = screen.getByRole("menu", { name: "Agent Claude" });
  expect(within(hers).queryByRole("menuitem", { name: CPU })).toBeNull();
});

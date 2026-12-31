import { afterEach, expect, jest, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Profiler } from "react";
import { asMac } from "../../test/mac";
import { notice } from "../../test/notice";
import { LINK_DOWN, unsent } from "../../test/unsent";
import { App } from "../App";
import { apply } from "../reduce";
import { addToInbox, initialState, pendingAgents, useHive } from "../store";
import { transport } from "../transport";
import { agentStatus, MOCK_REPOS } from "../transport/mock";
import { TitleBar } from "./TitleBar";
import { RemoveWorktreeDialog } from "./WorktreeMenu";

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const button = () => screen.queryByTitle("Restart Hive to finish the update");

function offered(agents: string[] = []) {
  const install = spyOn(transport, "installUpdate").mockResolvedValue();
  render(<App />);
  act(() => apply({ type: "welcome", version: "0.1.0", distro: null }));
  for (const id of agents) {
    act(() => {
      apply({ type: "agent_detected", channel: 1, id, project: null, worktree: null, cwd: null });
      apply({ type: "agent_state", id, ...agentStatus("working"), subagents: [] });
    });
  }
  act(() => apply({ type: "update_ready", version: "0.2.0" }));
  return install;
}

test("an install that cannot be sent is shown as an error toast; the button comes back (9.21)", async () => {
  offered().mockRestore();
  const restore = unsent("installUpdate");
  fireEvent.click(button() as HTMLElement);
  expect(button()?.textContent).toBe("Restarting…");
  await waitFor(() => expect(button()?.textContent).toBe("Restart to update to v0.2.0"));
  restore();
  expect(notice()).toBe(LINK_DOWN);
  expect((button() as HTMLButtonElement).disabled).toBe(false);
});

test("no update, no button", () => {
  render(<App />);
  expect(button()).toBeNull();
});

test("the update button installs at once when no agent would end", () => {
  const install = offered();
  expect(button()?.textContent).toBe("Restart to update to v0.2.0");
  fireEvent.click(button() as HTMLElement);
  expect(install).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(button()?.textContent).toBe("Restarting…");
  expect((button() as HTMLButtonElement).disabled).toBe(true);

  // A failure says why and lets the update be tried again.
  act(() => apply({ type: "update_failed", error: "signature mismatch" }));
  expect(notice()).toBe("Update failed: signature mismatch");
  expect((button() as HTMLButtonElement).disabled).toBe(false);
  install.mockRestore();
});

test("with agents running the update asks first, like closing", () => {
  const install = offered(["a"]);
  fireEvent.click(button() as HTMLElement);
  const dialog = screen.getByRole("dialog", { name: "Update Hive?" });
  // Opens on Cancel (32.18): Enter restarts nothing.
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
  expect(dialog.textContent).toContain(
    "1 agent is running. Updating restarts Hive, which ends every terminal and the agents in them.",
  );
  expect(dialog.textContent).not.toContain("Remote hosts");
  // A remote's terminal: the restart says no goodbye, so it keeps running there (26.18 review).
  act(() =>
    useHive.setState((s) => ({ tabs: [...s.tabs, { id: 9, cwd: "/r", host: "gpu-box" }] })),
  );
  expect(dialog.textContent).toContain(
    "Updating restarts Hive, which ends this Mac's terminals and the agents in them.",
  );
  expect(dialog.textContent).toContain(
    "Remote hosts keep their terminals and agents running for the time set in Settings → Hosts.",
  );
  expect(install).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Update now" }));
  expect(install).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(button()?.textContent).toBe("Restarting…");
  install.mockRestore();
});

test("a usage alert in the inbox is about no agent: choosing it only closes the inbox (17.23)", () => {
  render(<App />);
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    useHive.setState({ selection: "x" });
    addToInbox({ agent: null, state: null, at: Date.now() - 5_000, text: "Session usage at 80%" });
  });
  fireEvent.click(document.querySelector(".pending-bell") as HTMLButtonElement);
  const item = screen.getByRole("menuitem", { name: /Session usage at 80%/ });
  expect(item.textContent).toBe("Session usage at 80%5s ago");
  expect((item as HTMLButtonElement).disabled).toBe(false);
  expect(item.title).toBe("");
  expect(item.querySelector(".usage-alert-icon")?.getAttribute("aria-label")).toBe("Usage");
  fireEvent.click(item);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(useHive.getState().selection).toBe("x");
});

test("an alert of a rule goes to its agent while it runs (37.9)", () => {
  render(<App />);
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    apply({
      type: "agent_detected",
      channel: 1,
      id: "a",
      project: null,
      worktree: null,
      cwd: null,
    });
    addToInbox({ ruled: "gone", at: Date.now() - 5_000, text: "Claude matched “A”" });
    addToInbox({ ruled: "a", at: Date.now() - 5_000, text: "Claude matched “B”", space: "Work" });
    useHive.setState({ tabs: [{ id: 1, cwd: "/x" }], activeTab: null });
  });
  const bell = document.querySelector(".pending-bell") as HTMLButtonElement;
  expect(bell.querySelector(".pending-count")).toBeNull();
  fireEvent.click(bell);
  const items = screen.getAllByRole("menuitem") as HTMLButtonElement[];
  expect(items.map((i) => [i.textContent, i.disabled, i.title])).toEqual([
    ["Claude matched “B”Work · 5s ago", false, ""],
    ["Claude matched “A”5s ago", true, "This agent has ended"],
  ]);
  fireEvent.click(items[0] as HTMLButtonElement);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(useHive.getState().activeTab).toBe(1);
});

test("the open inbox renders on a tick only when an item's time text changes (19.15)", () => {
  jest.useFakeTimers();
  try {
    let commits = 0;
    render(
      <Profiler id="app" onRender={() => commits++}>
        <App />
      </Profiler>,
    );
    act(() => {
      apply({ type: "welcome", version: "0.1.0", distro: null });
      addToInbox({ agent: null, state: null, at: Date.now() - 300_000, text: "Usage" });
    });
    // What the app asked for once connected is answered before the count: when a test file run
    // before this one (bun's order is the disk's) connected the mock, it sends the logins.
    act(() => jest.advanceTimersByTime(1));
    fireEvent.click(document.querySelector(".pending-bell") as HTMLButtonElement);
    const meta = () => screen.getAllByRole("menuitem").map((m) => m.textContent);
    commits = 0;
    for (let i = 0; i < 30; i++) act(() => jest.advanceTimersByTime(1000));
    expect([commits, meta()]).toEqual([0, ["Usage5m ago"]]);
    // An item under a minute still updates each second.
    act(() => addToInbox({ agent: null, state: null, at: Date.now() - 10_000, text: "New" }));
    commits = 0;
    for (let i = 0; i < 30; i++) act(() => jest.advanceTimersByTime(1000));
    expect([commits, meta()]).toEqual([30, ["New40s ago", "Usage6m ago"]]);
  } finally {
    jest.useRealTimers();
  }
});

test("the bell's inbox: pending agents, then the alerts; going to an agent", () => {
  render(<App />);
  const bell = () => document.querySelector(".pending-bell") as HTMLButtonElement;
  const dot = () => bell().querySelector(".pending-count");
  const items = () => screen.getAllByRole("menuitem");
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    for (const [channel, id] of [
      [1, "a"],
      [2, "b"],
    ] as const) {
      apply({ type: "agent_detected", channel, id, project: null, worktree: null, cwd: null });
    }
    apply({ type: "agent_title", channel: 1, id: "a", title: "fix login" });
    apply({ type: "agent_state", id: "a", ...agentStatus("waiting_permission"), subagents: [] });
    apply({ type: "agent_state", id: "b", ...agentStatus("working"), subagents: [] });
  });
  // Seen once the bell opens: no count; the empty inbox says so, in a note that is no item.
  act(() => useHive.setState({ agentStates: {} }));
  fireEvent.click(bell());
  expect(dot()).toBeNull();
  expect(bell().getAttribute("aria-expanded")).toBe("true");
  expect(screen.queryAllByRole("menuitem")).toEqual([]);
  const empty = screen.getByRole("menu", { name: "Notifications" });
  expect(empty.querySelector(".inbox-head")?.textContent).toBe(
    "Nothing pendingnext pending F8 go back Ctrl+Shift+R",
  );
  expect(empty.querySelector(".menu-note")?.textContent).toBe("No notifications");
  // Not items, so read with the menu, which holds the focus with no item to take it (34.1).
  const said = (empty.getAttribute("aria-describedby") ?? "")
    .split(" ")
    .map((id) => document.getElementById(id)?.textContent);
  expect(said).toEqual(["Nothing pendingnext pending F8 go back Ctrl+Shift+R", "No notifications"]);
  expect(document.activeElement).toBe(empty);
  // A second click closes it.
  fireEvent.pointerDown(bell());
  fireEvent.click(bell());
  expect(screen.queryByRole("menu")).toBeNull();

  const now = Date.now();
  act(() => {
    const status = agentStatus("waiting_permission", null, now - 3_000);
    apply({ type: "agent_state", id: "a", ...status, subagents: [] });
    addToInbox({ agent: "gone", state: "error", at: now - 120_000, text: "old failed" });
    addToInbox({ agent: "b", state: "waiting_you", at: now - 5_000, text: "Claude finished" });
  });
  expect(dot()).not.toBeNull();
  fireEvent.click(bell());
  expect(dot()).toBeNull();
  const menu = screen.getByRole("menu", { name: "Notifications" });
  // The head counts what is pending; a pending row says since when, as the tree does.
  expect(menu.querySelector(".inbox-head")?.textContent).toBe(
    "1 pendingnext pending F8 go back Ctrl+Shift+R",
  );
  // Its head is read with it; with items there is no note.
  const head = menu.getAttribute("aria-describedby") ?? "";
  expect(document.getElementById(head)?.textContent).toBe(
    "1 pendingnext pending F8 go back Ctrl+Shift+R",
  );
  expect(items().map((i) => [i.textContent, (i as HTMLButtonElement).disabled])).toEqual([
    ["fix loginwaiting for permission3s", false],
    ["Claude finished5s ago", false],
    ["old failed2m ago", true],
  ]);
  expect(items().map((i) => i.querySelector(".state-icon")?.getAttribute("aria-label"))).toEqual([
    "waiting for permission",
    "waiting for you",
    "error",
  ]);
  expect(menu.querySelector("hr")).not.toBeNull();
  // Focus starts on the first item; arrows move; scrolling inside keeps it open.
  expect(document.activeElement).toBe(items()[0] as HTMLElement);
  fireEvent.keyDown(menu, { key: "ArrowDown" });
  expect(document.activeElement).toBe(items()[1] as HTMLElement);
  // A re-render (here a new title) keeps the focus where it is.
  act(() => apply({ type: "agent_title", channel: 1, id: "a", title: "fix login 2" }));
  expect(document.activeElement).toBe(items()[1] as HTMLElement);
  fireEvent.scroll(menu);
  expect(screen.queryByRole("menu")).not.toBeNull();
  // A history item goes to its agent and closes the inbox.
  fireEvent.click(items()[1] as HTMLElement);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(useHive.getState().selection).toBe("b");

  // Esc and a click outside close it; nothing new, no dot.
  fireEvent.click(bell());
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  fireEvent.click(bell());
  fireEvent.pointerDown(document.body);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(dot()).toBeNull();
  // A pending agent goes to it.
  fireEvent.click(bell());
  fireEvent.click(items()[0] as HTMLElement);
  expect(useHive.getState().selection).toBe("a");
});

test("a pending row says what the agent asks, only read, until it is answered (36.10)", () => {
  render(<App />);
  const rows = () => [...document.querySelectorAll<HTMLElement>(".inbox-pending")];
  const asks = "deploy <b>--token</b> x";
  const says = (id: string, status: object) =>
    act(() =>
      apply({
        type: "agent_state",
        id,
        ...agentStatus("waiting_permission"),
        subagents: [],
        ...status,
      }),
    );
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    for (const [channel, id] of [
      [1, "a"],
      [2, "b"],
    ] as const) {
      apply({ type: "agent_detected", channel, id, project: null, worktree: null, cwd: null });
    }
  });
  const since_ms = Date.now() - 3_000;
  // Its wait is that of the question shown, not of the state (another dialog came first).
  says("a", { since_ms: since_ms - 600_000, asks, asks_since_ms: since_ms });
  says("b", { ...agentStatus("waiting_you", null, since_ms) });
  fireEvent.click(document.querySelector(".pending-bell") as HTMLButtonElement);
  expect(rows().map((r) => r.textContent)).toEqual([
    `Claudewaiting for permission3s${asks}`,
    "Claudewaiting for you3s",
  ]);
  // The whole of it is the line's tooltip; on the row, a screen reader would read it twice.
  expect(rows()[0]?.querySelector<HTMLElement>(".inbox-asks")?.title).toBe(asks);
  expect(rows().map((r) => r.title)).toEqual(["", ""]);
  // Text, never markup; and no line for one with nothing to say.
  expect(rows()[0]?.querySelector("b")).toBeNull();
  expect(rows().map((r) => r.querySelector(".inbox-asks") !== null)).toEqual([true, false]);
  // Nothing in the row answers it: the row is the only control.
  expect(rows()[0]?.querySelectorAll("button, input, a")).toHaveLength(0);
  // Another question in the same state replaces it; answered, it is gone.
  says("a", { since_ms, asks: "make" });
  expect(rows()[0]?.querySelector(".inbox-asks")?.textContent).toBe("make");
  says("a", { since_ms });
  expect(rows()[0]?.textContent).toBe("Claudewaiting for permission3s");
});

test("a terminal's inbox item shows that terminal while it is open (17.25)", () => {
  render(<App />);
  const items = () => screen.getAllByRole("menuitem");
  const now = Date.now();
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    useHive.setState({
      tabs: [
        { id: 3, cwd: "/w" },
        { id: 4, cwd: "/v" },
      ],
      activeTab: 4,
    });
    addToInbox({ terminal: 9, failed: false, at: now - 60_000, text: "make: done" });
    addToInbox({ terminal: 3, failed: true, at: now - 5_000, text: "Command failed (exit 2)" });
  });
  fireEvent.click(document.querySelector(".pending-bell") as HTMLButtonElement);
  expect(items().map((i) => [i.textContent, (i as HTMLButtonElement).disabled])).toEqual([
    ["Command failed (exit 2)5s ago", false],
    ["make: done1m ago", true],
  ]);
  expect(items()[1]?.title).toBe("This terminal is closed");
  const icons = document.querySelectorAll(".inbox-terminal");
  expect([...icons].map((i) => i.getAttribute("data-failed"))).toEqual(["true", null]);
  fireEvent.click(items()[0] as HTMLElement);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(useHive.getState().activeTab).toBe(3);
});

test("the badge counts pending agents not seen yet; opening the bell clears it (8.5)", () => {
  render(<App />);
  const bell = () => document.querySelector(".pending-bell") as HTMLButtonElement;
  const badge = () => bell().querySelector(".pending-count")?.textContent ?? null;
  const filled = () => bell().getAttribute("data-pending");
  const state = (id: string, s: Parameters<typeof agentStatus>[0]) =>
    act(() => apply({ type: "agent_state", id, ...agentStatus(s), subagents: [] }));
  const open = () => {
    fireEvent.click(bell());
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  };
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    for (const [channel, id] of [
      [1, "a"],
      [2, "b"],
      [3, "c"],
    ] as const) {
      apply({ type: "agent_detected", channel, id, project: null, worktree: null, cwd: null });
    }
  });
  state("a", "waiting_permission");
  state("b", "waiting_you");
  state("c", "working");
  expect([badge(), filled(), bell().title]).toEqual([
    "2",
    "true",
    "2 pending: notifications (F8: next pending)",
  ]);
  // Agents wait: the bell is amber.
  expect(bell().dataset.waiting).toBe("true");
  // Opening marks them seen: no badge, a plain bell; no navigation.
  open();
  expect([badge(), filled(), bell().title]).toEqual([
    null,
    "false",
    "Notifications (F8: next pending)",
  ]);
  expect(useHive.getState().selection).toBeNull();
  // They stay pending: the inbox still lists them.
  expect(pendingAgents(useHive.getState()).map((a) => a.id)).toEqual(["a", "b"]);
  // Another update in the same pending state is not a new alert.
  state("a", "waiting_permission");
  expect(badge()).toBeNull();
  // A new pending agent counts; so does a new pending reason.
  state("c", "error");
  expect(badge()).toBe("1");
  state("b", "waiting_permission");
  expect(badge()).toBe("2");
  open();
  expect(badge()).toBeNull();
  // Pending again after working counts again, even in the same state.
  state("a", "working");
  expect(badge()).toBeNull();
  state("a", "waiting_permission");
  expect(badge()).toBe("1");
  // An agent that goes away forgets it was seen.
  open();
  act(() => apply({ type: "agent_removed", channel: 2, id: "b" }));
  expect(useHive.getState().pendingSeen).toEqual({ a: "waiting_permission", c: "error" });
});

test("an offer to remove a worktree opens its remove dialog; never removes by itself (17.27)", () => {
  const [shop] = MOCK_REPOS;
  const fix = shop.worktrees[1];
  const remove = spyOn(transport, "removeWorktree").mockResolvedValue();
  // Without the rest of the app, which would ask the mock service for the project's data.
  render(
    <>
      <TitleBar />
      <RemoveWorktreeDialog />
    </>,
  );
  const bell = () => document.querySelector(".pending-bell") as HTMLButtonElement;
  const items = () => screen.getAllByRole("menuitem") as HTMLButtonElement[];
  const offer = (worktree: string, state: "merged" | "closed", text: string) =>
    addToInbox({
      offer: { worktree, number: 12, title: "Fix the login", state },
      at: Date.now() - 60_000,
      text,
      space: "shop",
    });
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    apply({ type: "projects", projects: [shop] });
    offer("/gone", "closed", "#12 closed: remove its worktree?");
    offer(fix.id, "merged", `#12 merged: remove ${fix.name}?`);
  });
  fireEvent.click(bell());
  expect(items().map((i) => [i.textContent, i.disabled, i.title])).toEqual([
    [`#12 merged: remove ${fix.name}?shop · 1m ago`, false, "Fix the login\nRemove the worktree…"],
    ["#12 closed: remove its worktree?shop · 1m ago", true, "This worktree is gone"],
  ]);
  fireEvent.click(items()[0] as HTMLElement);
  expect(screen.queryByRole("menu")).toBeNull();
  const dialog = screen.getByRole("dialog", { name: "Delete worktree" });
  expect(dialog.textContent).toContain(fix.path);
  expect(remove).not.toHaveBeenCalled();
  remove.mockRestore();
});

test("an update failure without an offered update only says why", () => {
  apply({ type: "update_failed", error: "no update to install" });
  expect(useHive.getState()).toMatchObject({
    update: null,
    notices: [{ kind: "error", text: "Update failed: no update to install" }],
  });
});

test("on macOS the bell names ⇧⌘J for the next pending agent (F8 is Play/Pause there)", () => {
  asMac();
  render(<App />);
  const bell = document.querySelector(".pending-bell") as HTMLButtonElement;
  expect(bell.title).toBe("Notifications (⇧⌘J: next pending)");
});

test("the tooltips follow the keymap as it changes (28.7)", () => {
  render(<App />);
  act(() => apply({ type: "projects", projects: MOCK_REPOS }));
  const bell = document.querySelector(".pending-bell") as HTMLButtonElement;
  const keymap = (k: Record<string, unknown>) =>
    act(() => useHive.setState((s) => ({ settings: { ...s.settings, keymap: k } })));
  expect(bell.title).toBe("Notifications (F8: next pending)");
  expect(screen.getByTitle("Add project (Ctrl+Shift+O)")).toBeTruthy();
  keymap({ "next-pending": "Ctrl+Alt+N", "add-project": "Ctrl+Alt+O" });
  expect(bell.title).toBe("Notifications (Ctrl+Alt+N: next pending)");
  expect(screen.getByTitle("Add project (Ctrl+Alt+O)")).toBeTruthy();
  // No shortcut: the tooltip says none.
  keymap({ "next-pending": [], "add-project": [] });
  expect(bell.title).toBe("Notifications");
  expect(screen.getByTitle("Add project")).toBeTruthy();
});

test("the bell's list names the keys that go on and back, as the keymap has them (39.14)", () => {
  render(<App />);
  fireEvent.click(document.querySelector(".pending-bell") as HTMLButtonElement);
  const keys = () =>
    [...document.querySelectorAll(".inbox-next")].map((key) => key.textContent?.trim());
  expect(keys()).toEqual(["next pending F8", "go back Ctrl+Shift+R"]);
  const keymap = (k: Record<string, unknown>) =>
    act(() => useHive.setState((s) => ({ settings: { ...s.settings, keymap: k } })));
  keymap({ "next-pending": [], "go-back": "Ctrl+Alt+B" });
  expect(keys()).toEqual(["go back Ctrl+Alt+B"]);
  keymap({ "next-pending": [], "go-back": [] });
  expect(keys()).toEqual([]);
});

test("a host's summary after a reattach shows that host's spaces; its offer, its worktree (26.18)", () => {
  render(<App />);
  const host = "gpu-box";
  const [shop] = MOCK_REPOS;
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    apply({ type: "host_link", host, state: "connected" });
    apply({ type: "projects", projects: [shop], host });
    addToInbox({
      summary: true,
      at: Date.now() - 5_000,
      text: "2 agents waiting on gpu-box",
      host,
    });
    const offer = {
      worktree: shop.worktrees[1].id,
      number: 3,
      title: "Fix",
      state: "merged",
    } as const;
    addToInbox({ offer, at: Date.now() - 5_000, text: "#3 merged: remove fix-login?", host });
  });
  fireEvent.click(document.querySelector(".pending-bell") as HTMLButtonElement);
  // This Mac has no such worktree: the host's is there.
  const remove = screen.getByRole("menuitem", { name: /#3 merged/ }) as HTMLButtonElement;
  expect(remove.disabled).toBe(false);
  const summary = screen.getByRole("menuitem", { name: /2 agents waiting on gpu-box/ });
  expect(summary.textContent).toBe("2 agents waiting on gpu-box5s ago");
  fireEvent.click(summary);
  expect(screen.queryByRole("menu")).toBeNull();
  expect(useHive.getState().host).toBe(host);
  act(() => useHive.setState({ host: null, stash: {} }));
  act(() => apply({ type: "projects", projects: [shop], host }));
  fireEvent.click(document.querySelector(".pending-bell") as HTMLButtonElement);
  fireEvent.click(screen.getByRole("menuitem", { name: /#3 merged/ }));
  expect(useHive.getState()).toMatchObject({ host, modal: "remove-worktree" });
});

test("the user's mentions are in the inbox: counted, read on opening, a click goes to the comment (29.17)", () => {
  const read = spyOn(transport, "readMention").mockResolvedValue();
  render(<App />);
  const mention = (id: string, ms: number, read: boolean) => ({
    id,
    worktree: "/r",
    comment: 2,
    file: "src/x.rs",
    line: 12,
    by: "bob",
    ms,
    read,
  });
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    apply({ type: "mentions", items: [mention("1", Date.now() - 5_000, false)] });
    apply({ type: "mentions", items: [mention("4", Date.now() - 60_000, true)], host: "gpu" });
  });
  const bell = document.querySelector(".pending-bell") as HTMLButtonElement;
  // One unread: the count says it, but no agent waits, so the bell is not amber (33.2 §5.1).
  expect(bell.getAttribute("aria-label")).toBe("1 pending: notifications");
  expect(bell.dataset.pending).toBe("true");
  expect(bell.dataset.waiting).toBeUndefined();
  fireEvent.click(bell);
  // Opening the inbox reads the unread ones, on their host.
  expect(read.mock.calls).toEqual([["1", null]]);
  const items = screen.getAllByRole("menuitem", { name: /mentioned you/ });
  expect(items.map((i) => i.textContent)).toEqual([
    "bob mentioned you in src/x.rs:125s ago",
    "bob mentioned you in src/x.rs:12gpu · 1m ago",
  ]);
  expect(items[0]?.querySelector(".mention-unread")).not.toBeNull();
  expect(items[1]?.querySelector(".mention-unread")).toBeNull();
  // A click: its host, its file at its line, the Comments view.
  fireEvent.click(items[0] as HTMLElement);
  expect(screen.queryByRole("menu")).toBeNull();
  const s = useHive.getState();
  expect([s.host, s.openFile, s.panelView, s.rightPanel]).toEqual([
    null,
    { worktree: "/r", path: "src/x.rs" },
    "comments",
    "files",
  ]);
  read.mockRestore();
});

test("a mention's item selects its worktree, in its space, from wherever the user is (29.17)", () => {
  const selectSpace = spyOn(transport, "selectSpace").mockResolvedValue();
  render(<App />);
  const [shop, api] = MOCK_REPOS;
  const env = { git_name: null, git_email: null, gh_account: null, claude_account: null };
  const worktree = shop?.worktrees[1]?.path as string;
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    apply({ type: "projects", projects: MOCK_REPOS });
    apply({
      type: "spaces",
      spaces: [
        { id: "work", name: "Work", projects: [api?.id as string], env },
        { id: "shop", name: "Shop", projects: [shop?.id as string], env },
      ],
      current: "work",
    });
    useHive.setState({ selection: api?.id ?? null });
    const at = { worktree, comment: 1, file: "src/a.ts", line: 4, by: "bob", ms: 1, read: true };
    apply({ type: "mentions", items: [{ id: "1", ...at }] });
  });
  fireEvent.click(document.querySelector(".pending-bell") as HTMLButtonElement);
  fireEvent.click(screen.getByRole("menuitem", { name: /mentioned you/ }));
  expect(selectSpace).toHaveBeenCalledWith("shop");
  const s = useHive.getState();
  expect([s.selection, s.openFile, s.panelView]).toEqual([
    worktree,
    { worktree, path: "src/a.ts" },
    "comments",
  ]);
  selectSpace.mockRestore();
});

test("a host's mentions go at its welcome, a new link and its removal; the others stay (29.17)", () => {
  const item = (id: string) => ({
    id,
    worktree: "/r",
    comment: 1,
    file: "a",
    line: 1,
    by: "bob",
    ms: 1,
    read: false,
  });
  const keys = () => Object.keys(useHive.getState().mentions).sort();
  act(() => {
    apply({ type: "mentions", items: [item("1")] });
    apply({ type: "host_link", host: "gpu", state: "connected" });
    apply({ type: "mentions", items: [item("2")], host: "gpu" });
    apply({ type: "host_link", host: "box", state: "connected" });
    apply({ type: "mentions", items: [item("3")], host: "box" });
  });
  expect(keys()).toEqual(["", "box", "gpu"]);
  // This Mac's service welcomes again (a restart): its list comes anew.
  act(() => apply({ type: "welcome", version: "1", distro: null }));
  expect(keys()).toEqual(["box", "gpu"]);
  // A link that drops keeps its list until it is up again (taken off the list, unshared).
  const down = { reason: "gone", retry_secs: 5 };
  act(() => apply({ type: "host_link", host: "gpu", state: "reconnecting", ...down }));
  expect(keys()).toEqual(["box", "gpu"]);
  act(() => apply({ type: "host_link", host: "gpu", state: "connected" }));
  expect(keys()).toEqual(["box"]);
  // A joined Hive removed.
  act(() => apply({ type: "host_link", host: "box", state: "removed" }));
  expect(keys()).toEqual([]);
});

test("on a shared Hive the bell's menu switches alerts for every shared agent (29.16)", () => {
  render(<App />);
  act(() => apply({ type: "welcome", version: "0.1.0", distro: null }));
  const bell = document.querySelector(".pending-bell") as HTMLButtonElement;
  const setting = () => screen.queryByRole("menuitemcheckbox", { name: /every shared agent/ });
  // No shared host: nothing to choose.
  fireEvent.click(bell);
  expect(setting()).toBeNull();
  fireEvent.click(bell);
  act(() => apply({ type: "host_link", host: "gpu", state: "connected", shared: true }));
  fireEvent.click(bell);
  const item = setting() as HTMLButtonElement;
  expect(item.getAttribute("aria-checked")).toBe("false");
  // Said in words at its end, so it reads as a choice when off too.
  expect(item.querySelector(".inbox-meta")?.textContent).toBe("off");
  // The keys reach it as any item.
  fireEvent.keyDown(item, { key: "ArrowDown" });
  expect(document.activeElement).toBe(item);
  // Switched on, the menu stays open; off again.
  fireEvent.click(item);
  expect(useHive.getState().alertEvery).toBe(true);
  expect(setting()?.getAttribute("aria-checked")).toBe("true");
  expect(setting()?.querySelector(".inbox-meta")?.textContent).toBe("on");
  fireEvent.click(setting() as HTMLButtonElement);
  expect(useHive.getState().alertEvery).toBe(false);
});

test("the bell's count arrives when a call takes it from none; the list's new rows too (33.23)", () => {
  render(<App />);
  const bell = () => document.querySelector(".pending-bell") as HTMLButtonElement;
  const count = () => bell().querySelector(".pending-count") as HTMLElement | null;
  const send = (id: string, ...status: Parameters<typeof agentStatus>) =>
    act(() => apply({ type: "agent_state", id, ...agentStatus(...status), subagents: [] }));
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    for (const [channel, id] of [
      [1, "a"],
      [2, "b"],
      [3, "c"],
    ] as const) {
      apply({ type: "agent_detected", channel, id, project: null, worktree: null, cwd: null });
    }
  });
  // A snapshot's pending agent (no alert): the count is drawn still.
  send("a", "waiting_you");
  expect(count()?.dataset.arrive).toBeUndefined();
  fireEvent.click(bell());
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  expect(count()).toBeNull();
  // A call from none to some: it arrives.
  send("b", "waiting_permission", null, 0, "action");
  expect(count()?.textContent).toBe("1");
  expect(count()?.dataset.arrive).toBe("true");
  // A second call only changes the number, in the same element.
  const first = count();
  send("c", "error", null, 0, "action");
  expect(count()?.textContent).toBe("2");
  expect(count()).toBe(first);
  // Opened, the list draws its rows still; a row whose call comes while it is open arrives.
  fireEvent.click(bell());
  const cell = (name: string) =>
    screen
      .getAllByRole("menuitem")
      .find((i) => i.querySelector(".label")?.textContent === name)
      ?.querySelector(".state-icon") as HTMLElement;
  const rows = document.querySelectorAll(".inbox-pending .state-icon");
  expect(rows).toHaveLength(3);
  for (const row of rows) {
    expect((row as HTMLElement).dataset.arrive).toBeUndefined();
  }
  act(() => apply({ type: "agent_title", channel: 1, id: "a", title: "late" }));
  send("a", "waiting_answer", null, 0, "action");
  expect(cell("late").dataset.arrive).toBe("true");
});

import { afterEach, expect, spyOn, test } from "bun:test";
import {
  act,
  cleanup,
  createEvent,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { Terminal } from "@xterm/xterm";
import { asMac } from "../../test/mac";
import { App } from "../App";
import type { Agent, AgentState, Alert, ProgressState } from "../protocol";
import { apply } from "../reduce";
import { goToAgent } from "../shortcuts";
import {
  addTab,
  initialState,
  moveTab,
  select,
  setEdit,
  setOpenFile,
  setSplit,
  unsplit,
  useHive,
} from "../store";
import * as tabsModule from "../tabs";
import { closeTerminal, dismissClosed, openTerminal, terminal } from "../terminals";
import { transport } from "../transport";
import { agentStatus, MOCK_REPOS } from "../transport/mock";
import { toText } from "../viewer/buffer";

const [shop, api] = MOCK_REPOS;
const [shopMain, fixLogin] = shop.worktrees;
const [apiMain] = api.worktrees;

afterEach(() => {
  for (const tab of useHive.getState().tabs) closeTerminal(tab.id);
  // Nor kept for their Undo: a later test's tab of the same id has no xterm.
  dismissClosed();
  cleanup();
  useHive.setState(initialState, true);
});

function show() {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop, api] }));
}

const bar = () => within(document.querySelector(".tabs") as HTMLElement);
const tab = (name: string) => bar().getByRole("tab", { name: new RegExp(`^${name}`) });
const plus = () => screen.getByRole("button", { name: "New terminal or file" });
/** Clicks "+" and the menu's `item`. */
function newTab(item: string) {
  fireEvent.click(plus());
  fireEvent.click(screen.getByRole("menuitem", { name: item }));
}

test("the + menu opens a new file in the selected worktree", () => {
  show();
  fireEvent.click(screen.getByRole("button", { name: "fix-login" }));
  expect(plus().getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(plus());
  expect(plus().getAttribute("aria-expanded")).toBe("true");
  const menu = screen.getByRole("menu", { name: "New tab" });
  expect(
    within(menu)
      .getAllByRole("menuitem")
      .map((i) => i.textContent),
  ).toEqual(["Terminal", "New file…"]);
  // Words alone (R's menus, 36.1).
  expect(menu.querySelectorAll("svg").length).toBe(0);
  // "+" again closes it.
  fireEvent.click(plus());
  expect(screen.queryByRole("menu")).toBeNull();

  newTab("New file…");
  expect(screen.queryByRole("menu")).toBeNull();
  expect(useHive.getState()).toMatchObject({
    modal: "file-name",
    fileDialog: { worktree: fixLogin.id, folder: "", path: null, kind: "file" },
  });
});

test("the + menu from the keyboard: down opens it, arrows move, Esc gives the focus back", () => {
  show();
  fireEvent.click(screen.getByRole("button", { name: "fix-login" }));
  plus().focus();
  fireEvent.keyDown(plus(), { key: "ArrowDown" });
  const item = (name: string) => screen.getByRole("menuitem", { name });
  expect(document.activeElement).toBe(item("Terminal"));
  fireEvent.keyDown(item("Terminal"), { key: "ArrowDown" });
  expect(document.activeElement).toBe(item("New file…"));
  fireEvent.keyDown(item("New file…"), { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(document.activeElement).toBe(plus());
});

test("New terminal opens one in the selected worktree, shown in its tab", async () => {
  const open = spyOn(transport, "openTerminal");
  show();
  const button = screen.getByTitle("New terminal or file") as HTMLButtonElement;
  expect(button.disabled).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "fix-login" }));
  newTab("Terminal");
  expect(open.mock.calls[0][0]).toBe(fixLogin.path);
  await waitFor(() => expect(tab("fix-login").getAttribute("aria-selected")).toBe("true"));
  expect(tab("fix-login").closest(".tab")?.getAttribute("title")).toBe(fixLogin.path);
  open.mockRestore();
});

test("with an agent selected (F8), New terminal opens one in the agent's worktree", () => {
  const open = spyOn(transport, "openTerminal");
  show();
  const button = screen.getByTitle("New terminal or file") as HTMLButtonElement;
  const agent = { type: "agent_detected", channel: 9, cwd: "/x" } as const;
  act(() => {
    apply({ ...agent, id: "s", project: shop.id, worktree: fixLogin.id });
    select("s");
  });
  newTab("Terminal");
  expect(open.mock.calls.map((call) => call[0])).toEqual([fixLogin.path]);
  // An agent outside every project has no worktree to open one in.
  act(() => {
    apply({ ...agent, id: "out", project: null, worktree: null });
    select("out");
  });
  expect(button.disabled).toBe(true);
  open.mockRestore();
});

test("a store update builds the tab bar once, and the tabs keep their order and keys (19.17)", () => {
  show();
  act(() => {
    addTab(1, shopMain.path);
    addTab(2, shopMain.path);
  });
  const built = spyOn(tabsModule, "barItems");
  try {
    act(() => useHive.setState({ focused: !useHive.getState().focused }));
    // React reads the one selector four times per update here (useSyncExternalStore's checks);
    // a second selector building the bar again made it seven.
    expect(built).toHaveBeenCalledTimes(4);
  } finally {
    built.mockRestore();
  }
  expect(
    bar()
      .getAllByRole("tab")
      .map((t) => t.textContent),
  ).toEqual(["main", "main"]);
});

test("tabs switch and show exit and missing hooks", () => {
  show();
  act(() => {
    addTab(1, shopMain.path);
    addTab(2, apiMain.path);
    addTab(3, "/somewhere/else");
  });
  // Only the selected worktree's tabs show: the last one opened selected its own place.
  const tabs = () => bar().getAllByRole("tab");
  expect(tabs().map((t) => t.textContent)).toEqual(["/somewhere/else"]);
  // With nothing selected every tab shows, by its worktree's name (no project: a tab bar
  // shows one worktree's tabs).
  act(() => select(null));
  expect(tabs().map((t) => t.textContent)).toEqual(["main", "main", "/somewhere/else"]);
  expect(tabs().map((t) => t.getAttribute("aria-selected"))).toEqual(["false", "false", "true"]);

  fireEvent.click(tabs()[0]);
  expect(tabs().map((t) => t.getAttribute("aria-selected"))).toEqual(["true"]);
  expect(useHive.getState().selection).toBe(shopMain.path);
  act(() => select(null));

  act(() => apply({ type: "badge", channel: 2, text: "db" }));
  expect(tabs()[1].textContent).toBe("maindb");
  act(() => apply({ type: "unhooked_agent", channel: 1 }));
  act(() => apply({ type: "unhooked_agent", channel: 2 }));
  act(() => apply({ type: "terminal_exited", channel: 2, code: 3 }));
  act(() => apply({ type: "terminal_exited", channel: 3, code: null }));
  // A terminal whose claude runs without Hive's hooks says so in words (39.14), until that
  // claude is over; an exited one has only its exit to say.
  expect(tabs()[0].textContent).toBe("mainnot followed");
  expect(screen.getByText("not followed").title).toStartWith(
    "Hive cannot follow this Claude: it runs without Hive's hooks",
  );
  act(() => apply({ type: "unhooked_agent_over", channel: 1 }));
  expect(tabs()[0].textContent).toBe("main");
  expect(tabs()[1].textContent).toBe("mainexited");
  expect(screen.getAllByText("exited").map((b) => b.getAttribute("title"))).toEqual([
    "Exit code: 3",
    "Exit code: none (killed)",
  ]);
});

test("a terminal another app drives says who types on its tab (29.14b)", () => {
  show();
  act(() => addTab(2, shopMain.path));
  act(() =>
    apply({
      type: "driving",
      channel: 2,
      driver: "bob",
      driver_name: "Bob",
      you: false,
      terminal: 101,
      cols: 100,
      rows: 30,
    }),
  );
  const badge = screen.getByText("Bob is typing");
  expect(badge.getAttribute("title")).toBe("Bob is driving this terminal");
  act(() =>
    apply({
      type: "driving",
      channel: 2,
      driver: "dev",
      driver_name: "Dev",
      you: true,
      terminal: 101,
      cols: 100,
      rows: 30,
    }),
  );
  expect(screen.queryByText("Dev is typing")).toBeNull();
});

test("a program's progress shows on its tab until it clears or the terminal exits (17.25)", () => {
  show();
  act(() => addTab(1, shopMain.path));
  const bar1 = () => screen.queryByRole("progressbar");
  const progress = (state: ProgressState, value = 0) =>
    act(() => apply({ type: "terminal_progress", channel: 1, state, value }));
  expect(bar1()).toBeNull();
  const seen: (string | null)[][] = [];
  for (const [state, value] of [
    ["normal", 40],
    ["error", 70],
    ["paused", 10],
    ["indeterminate", 0],
  ] as const) {
    progress(state, value);
    const hint = bar1() as HTMLElement;
    seen.push([
      hint.getAttribute("aria-label"),
      hint.getAttribute("aria-valuenow"),
      hint.dataset.state ?? null,
      // The fill, scaled to the value (a transform, so a new value moves on the compositor).
      (hint.querySelector(".tab-progress-fill") as HTMLElement).style.transform,
    ]);
  }
  expect(seen).toEqual([
    ["Progress 40%", "40", "normal", "scaleX(0.4)"],
    ["Failed at 70%", "70", "error", "scaleX(0.7)"],
    ["Paused at 10%", "10", "paused", "scaleX(0.1)"],
    ["Busy", null, "indeterminate", "scaleX(0)"],
  ]);
  progress("none");
  expect(bar1()).toBeNull();
  progress("normal", 5);
  act(() => apply({ type: "terminal_exited", channel: 1, code: 0 }));
  expect(bar1()).toBeNull();
});

test("a tab running Claude shows the agent's state and its session's name", () => {
  show();
  act(() => addTab(4, fixLogin.path));
  const tab = () => bar().getByRole("tab");
  expect(tab().querySelector(".tab-name")?.textContent).toBe("fix-login");
  const agent = { type: "agent_detected", channel: 4, id: "s", project: shop.id } as const;
  act(() => apply({ ...agent, worktree: fixLogin.id, cwd: fixLogin.path }));
  // Idle until its first state; the worktree's name until the session has one.
  expect(tab().querySelector("[role=img]")?.getAttribute("aria-label")).toBe("idle");
  act(() => {
    apply({
      type: "agent_state",
      id: "s",
      state: "working",
      urgency: 2,
      pending: false,
      interrupted: false,
      alert: null,
      notify: false,
      subagents: [],
      activity: null,
      since_ms: 0,
    });
    apply({ type: "agent_title", channel: 4, id: "s", title: "Fix the login redirect" });
  });
  expect(tab().querySelector("[role=img]")?.getAttribute("aria-label")).toBe("working");
  // A 🟠 already seen (not pending) is drawn muted, as in the sidebar (15.6).
  const waiting = { type: "agent_state", id: "s", ...agentStatus("waiting_you"), subagents: [] };
  act(() => apply({ ...waiting, type: "agent_state", pending: false }));
  expect(tab().querySelector("[role=img]")?.getAttribute("aria-label")).toBe(
    "waiting for you, seen",
  );
  act(() => apply({ ...waiting, type: "agent_state" }));
  expect(tab().querySelector("[role=img]")?.hasAttribute("data-muted")).toBe(false);
  expect(tab().querySelector(".tab-name")?.textContent).toBe("Fix the login redirect");
  expect(tab().closest(".tab")?.getAttribute("title")).toBe(
    `Fix the login redirect\n${fixLogin.path}`,
  );
  expect(
    screen.getByRole("button", { name: "Close terminal Fix the login redirect" }),
  ).toBeDefined();
  // The session ended: the tab is the worktree's again.
  act(() => apply({ type: "agent_removed", channel: 4, id: "s" }));
  expect(tab().querySelector(".tab-name")?.textContent).toBe("fix-login");
  expect(useHive.getState().agentTitles).toEqual({});
});

test("an agent's cell on its tab arrives only for a status with the service's alert (33.23)", () => {
  const state = (s: AgentState, alert: Alert | null = null, extra = {}) =>
    act(() =>
      apply({
        type: "agent_state",
        id: "a",
        ...agentStatus(s, null, 0, alert),
        subagents: [],
        ...extra,
      }),
    );
  const cell = () => bar().getByRole("tab").querySelector(".state-icon") as Element;
  // A status that already carries an alert when the tab is first drawn does not arrive.
  act(() => addTab(5, fixLogin.path));
  const agent = { type: "agent_detected", channel: 5, id: "a", project: shop.id } as const;
  act(() => apply({ ...agent, worktree: fixLogin.id, cwd: fixLogin.path }));
  state("waiting_permission", "action");
  show();
  expect(cell().hasAttribute("data-arrive")).toBe(false);
  // Working again: at once. Asking again, with an alert: a new cell, which arrives.
  state("working");
  expect(cell().hasAttribute("data-arrive")).toBe(false);
  state("error", "action");
  const called = cell();
  expect([called.getAttribute("data-state"), called.hasAttribute("data-arrive")]).toEqual([
    "error",
    true,
  ]);
  // An interrupted wait carries no alert: at once, the same cell redrawn (no new arrival).
  state("waiting_you", null, { interrupted: true });
  expect([cell(), cell().getAttribute("data-state")]).toEqual([called, "waiting_you"]);
  // A second call is a new cell, which arrives again.
  state("waiting_permission", "action");
  expect(cell()).not.toBe(called);
  expect(cell().hasAttribute("data-arrive")).toBe(true);
});

test("the close button closes the terminal, held for its Undo, and removes its tab", async () => {
  const close = spyOn(transport, "holdTerminal");
  show();
  const id = await openTerminal(fixLogin.path);
  fireEvent.click(await screen.findByRole("button", { name: "Close terminal fix-login" }));
  expect(close.mock.calls).toEqual([[id]]);
  expect(bar().queryByRole("tab")).toBeNull();
  close.mockRestore();
});

test("the open file has its tab after the terminals, shown in place of the terminal", () => {
  show();
  act(() => addTab(1, shopMain.path));
  act(() => setOpenFile({ worktree: shopMain.path, path: "src/app.ts" }));
  const host = () => document.querySelector(".terminal-host") as HTMLElement;
  const tabs = () =>
    bar()
      .getAllByRole("tab")
      .map((t) => t.getAttribute("aria-selected"));
  expect(
    bar()
      .getAllByRole("tab")
      .map((t) => t.textContent),
  ).toEqual(["main", "app.ts"]);
  // Opened, it is the preview tab (11.1): its name in italics, and said so; a double click keeps it.
  const name = () => tab("app.ts").querySelector(".tab-name") as HTMLElement;
  expect(tab("app.ts").closest(".tab")?.getAttribute("title")).toBe(
    "src/app.ts\nPreview: opening another file replaces it",
  );
  expect(tab("app.ts").getAttribute("aria-description")).toBe("Preview");
  expect(name().hasAttribute("data-preview")).toBe(true);
  fireEvent.doubleClick(tab("app.ts"));
  expect(tab("app.ts").closest(".tab")?.getAttribute("title")).toBe("src/app.ts");
  expect(tab("app.ts").hasAttribute("aria-description")).toBe(false);
  expect(name().hasAttribute("data-preview")).toBe(false);
  expect(tabs()).toEqual(["false", "true"]);
  expect(host().hidden).toBe(true);
  expect(screen.getByRole("region", { name: "src/app.ts" })).toBeDefined();

  fireEvent.click(tab("main"));
  expect(tabs()).toEqual(["true", "false"]);
  expect(host().hidden).toBe(false);
  expect(screen.queryByRole("region", { name: "src/app.ts" })).toBeNull();

  fireEvent.click(tab("app.ts"));
  expect(tabs()).toEqual(["false", "true"]);
  // A terminal in another worktree selects it: only its tab shows, the file's goes with main.
  act(() => addTab(2, fixLogin.path));
  expect(
    bar()
      .getAllByRole("tab")
      .map((t) => t.textContent),
  ).toEqual(["fix-login"]);
  expect(screen.queryByRole("region", { name: "src/app.ts" })).toBeNull();
  act(() => select(shopMain.id));
  expect(
    bar()
      .getAllByRole("tab")
      .map((t) => t.textContent),
  ).toEqual(["main", "app.ts"]);
  // Coming back shows the tab shown when the worktree was left (28.19): the file.
  expect(tabs()).toEqual(["false", "true"]);
  // Leaving the worktree while its file is shown hides the file; coming back shows it again.
  act(() => select(fixLogin.id));
  expect(useHive.getState().fileShown).toBe(false);
  act(() => select(shopMain.id));
  expect(tabs()).toEqual(["false", "true"]);
  // Left while its terminal shows, it shows that terminal again.
  fireEvent.click(tab("main"));
  act(() => select(fixLogin.id));
  expect(useHive.getState().fileShown).toBe(false);
  act(() => select(shopMain.id));
  expect(tabs()).toEqual(["true", "false"]);
});

test("a worktree without terminals says so and opens one", () => {
  const open = spyOn(transport, "openTerminal").mockResolvedValue(5);
  show();
  act(() => addTab(1, shopMain.path));
  act(() => select(fixLogin.id));
  expect(bar().queryByRole("tab")).toBeNull();
  expect(screen.getByText("No terminal in fix-login")).toBeDefined();
  expect((document.querySelector(".terminal-host") as HTMLElement).hidden).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "New terminal" }));
  expect(open.mock.calls[0]?.[0]).toBe(fixLogin.path);
  open.mockRestore();
});

test("a worktree without terminals opens a chat too: a terminal with claude typed in it", async () => {
  const open = spyOn(transport, "openTerminal").mockResolvedValue(5);
  const write = spyOn(transport, "writeTerminal");
  show();
  act(() => select(fixLogin.id));
  fireEvent.click(screen.getByRole("button", { name: "New chat" }));
  expect(open.mock.calls[0]?.[0]).toBe(fixLogin.path);
  await waitFor(() => expect(write.mock.calls).toEqual([[5, "claude\r"]]));
  open.mockRestore();
  write.mockRestore();
});

test("unsaved edits put a dot in place of the file tab's ×, named for screen readers", () => {
  show();
  act(() => setOpenFile({ worktree: shopMain.path, path: "src/app.ts" }));
  const buffer = {
    worktree: shopMain.path,
    path: "src/app.ts",
    doc: toText("one\n"),
    saved: toText("one\n"),
    version: "v",
    conflict: null,
    saving: null,
    error: null,
    recheck: 0,
  };
  act(() => setEdit(buffer));
  const clean = screen.getByRole("button", { name: "Close file app.ts" });
  expect(clean.hasAttribute("data-dirty")).toBe(false);
  expect(clean.querySelector(".dirty")).toBeNull();

  act(() => setEdit({ ...buffer, doc: toText("two\n") }));
  const dirty = screen.getByRole("button", { name: "Close file app.ts (unsaved changes)" });
  expect(dirty.hasAttribute("data-dirty")).toBe(true);
  expect(dirty.querySelector(".dirty")).not.toBeNull();
  // The dot is on the × only, not a second marker in the label.
  expect(tab("app.ts").querySelector(".dirty")).toBeNull();
});

test("a tab's menu splits it right, marks both tabs and shows a divider; Unsplit and Close end it", async () => {
  const close = spyOn(transport, "closeTerminal");
  show();
  act(() => {
    addTab(1, fixLogin.path);
    addTab(2, fixLogin.path);
    addTab(3, fixLogin.path);
  });
  const menu = () => screen.getByRole("menu", { name: "Terminal" });
  const tabs = () => bar().getAllByRole("tab");
  fireEvent.contextMenu(tabs()[0] as HTMLElement);
  fireEvent.click(within(menu()).getByRole("menuitem", { name: "Split right" }));
  await waitFor(() => expect(useHive.getState().splits).toEqual([{ left: 1, right: 2 }]));
  expect(screen.queryByRole("menu")).toBeNull();
  // The focused pane's tab is the active one; the other pane's is marked beside it.
  expect(tabs().map((t) => t.closest(".tab")?.getAttribute("data-split") ?? null)).toEqual([
    "view",
    null,
    null,
  ]);
  expect(tabs()[1]?.getAttribute("aria-selected")).toBe("true");
  const divider = screen.getByRole("separator", { name: "Resize the split terminals" });
  expect(divider.getAttribute("aria-valuenow")).toBe("50");
  fireEvent.keyDown(divider, { key: "ArrowLeft" });
  expect(useHive.getState().splitPercent).toBe(48);
  const body = screen.getByRole("region", { name: "Terminals" }).querySelector(".terminal-body");
  expect((body as HTMLElement).style.getPropertyValue("--split")).toBe("0.48");

  fireEvent.contextMenu(tabs()[0] as HTMLElement);
  fireEvent.click(within(menu()).getByRole("menuitem", { name: "Unsplit" }));
  await waitFor(() => expect(useHive.getState().splits).toEqual([]));
  expect(screen.queryByRole("separator", { name: "Resize the split terminals" })).toBeNull();

  fireEvent.contextMenu(tabs()[2] as HTMLElement);
  fireEvent.click(within(menu()).getByRole("menuitem", { name: "Close terminal" }));
  expect(close).toHaveBeenCalledWith(3);
  expect(tabs()).toHaveLength(2);
  // Esc closes the menu without doing anything.
  fireEvent.contextMenu(tabs()[0] as HTMLElement);
  fireEvent.keyDown(menu(), { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  close.mockRestore();
});

test("the terminal bar has no button for the side panel (26.12)", () => {
  show();
  expect(screen.queryByTitle(/^Files, diff and sessions/)).toBeNull();
  const terminals = within(screen.getByRole("region", { name: "Terminals" }));
  expect(terminals.queryByTitle(/\(Ctrl\+Shift\+B\)/)).toBeNull();
});

/** Opens a terminal in fix-login from the + menu; returns its id and xterm instance. */
async function openShown() {
  show();
  fireEvent.click(screen.getByRole("button", { name: "fix-login" }));
  newTab("Terminal");
  await waitFor(() => expect(tab("fix-login").getAttribute("aria-selected")).toBe("true"));
  const id = useHive.getState().activeTab as number;
  const inside = document.querySelector(`[data-terminal="${id}"] .xterm-screen`) as HTMLElement;
  return { id, term: terminal(id) as Terminal, inside };
}

test("`/clear` in a selected agent's terminal keeps it shown and focused (20.3)", async () => {
  const { id, term } = await openShown();
  const host = document.querySelector(".terminal-host") as HTMLElement;
  const place = { project: shop.id, worktree: fixLogin.id, cwd: fixLogin.path };
  act(() => apply({ type: "agent_detected", channel: id, id: "old", ...place }));
  // The inbox and the palette select the agent itself.
  act(() => goToAgent(useHive.getState().agents.old as Agent));
  term.focus();
  const focused = document.activeElement;
  expect(focused?.closest(`[data-terminal="${id}"]`)).not.toBeNull();
  act(() => {
    apply({ type: "agent_removed", channel: id, id: "old" });
    apply({ type: "agent_detected", channel: id, id: "new", ...place });
  });
  expect(useHive.getState()).toMatchObject({ selection: fixLogin.id, activeTab: id });
  expect(bar().getByRole("tab", { selected: true }).textContent).toContain("fix-login");
  expect(host.hidden).toBe(false);
  expect(document.activeElement).toBe(focused);
});

const paneMenu = () => screen.getByRole("menu", { name: "Terminal" });
const paneItems = () =>
  within(paneMenu())
    .getAllByRole("menuitem")
    .map((i) => i.textContent);

test("a right click in a terminal opens its menu: Copy, Paste, Clear and Split, with their keys", async () => {
  const copy = spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  const read = spyOn(navigator.clipboard, "readText").mockResolvedValue("pasted");
  const write = spyOn(transport, "writeTerminal");
  const { id, term, inside } = await openShown();
  const clear = spyOn(term, "clear");
  const host = document.querySelector(".terminal-host") as HTMLElement;
  const item = (name: RegExp) => within(paneMenu()).getByRole("menuitem", { name });

  // The host around the panes has no menu (the window's handler blocks the WebView's).
  fireEvent.contextMenu(host);
  expect(screen.queryByRole("menu")).toBeNull();

  // Nor does a field laid over the terminal: the WebView's own, to paste in it (36.12).
  const field = (inside.closest(".terminal-pane") as HTMLElement).appendChild(
    document.createElement("input"),
  );
  expect(fireEvent.contextMenu(field)).toBe(true);
  expect(screen.queryByRole("menu")).toBeNull();
  field.remove();

  expect(fireEvent.contextMenu(inside, { clientX: 40, clientY: 50 })).toBe(false);
  expect(paneItems()).toEqual([
    "Copy Ctrl+Shift+C",
    "Paste Ctrl+Shift+V",
    "Clear",
    "Split right Ctrl+Shift+D",
  ]);
  // Words alone (R's menus, 36.1).
  expect(paneMenu().querySelectorAll("svg").length).toBe(0);
  // Nothing selected: Copy is disabled.
  expect((item(/^Copy/) as HTMLButtonElement).disabled).toBe(true);
  // The focus goes to the first item that can take it, so Esc and the arrows work.
  expect(document.activeElement).toBe(item(/^Paste/));
  fireEvent.click(item(/^Clear/));
  expect(clear).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("menu")).toBeNull();

  await new Promise<void>((resolve) => term.write("\r\nhello world", resolve));
  const row = term.buffer.active.cursorY;
  term.select(0, row, 5);
  fireEvent.contextMenu(inside);
  fireEvent.click(item(/^Copy/));
  expect(copy.mock.calls).toEqual([["hello"]]);

  fireEvent.contextMenu(inside);
  fireEvent.click(item(/^Paste/));
  await waitFor(() => expect(write).toHaveBeenCalledWith(id, "pasted"));
  expect(read).toHaveBeenCalledTimes(1);

  fireEvent.contextMenu(inside);
  fireEvent.click(item(/^Split right/));
  await waitFor(() => expect(useHive.getState().splits[0]).toMatchObject({ left: id }));
  fireEvent.contextMenu(inside);
  expect(item(/^Unsplit/)).toBeDefined();
  // Esc closes it without doing anything.
  fireEvent.keyDown(paneMenu(), { key: "Escape" });
  expect(screen.queryByRole("menu")).toBeNull();
  expect(clear).toHaveBeenCalledTimes(1);
  copy.mockRestore();
  read.mockRestore();
  write.mockRestore();
});

test("on macOS the terminal menu shows the Mac keys, ⌘K for Clear", async () => {
  asMac();
  const { inside } = await openShown();
  fireEvent.contextMenu(inside);
  expect(paneItems()).toEqual(["Copy ⌘C", "Paste ⌘V", "Clear ⌘K", "Split right ⇧⌘D"]);
});

test("with more than one Claude account, the tab's tooltip and the menus name the terminal's (21.7)", async () => {
  const { id, inside } = await openShown();
  const opened = (account: string) =>
    ({ type: "terminal_opened", channel: id, worktree: fixLogin.id, account }) as const;
  act(() => apply(opened("Default")));
  const tip = () => tab("fix-login").closest(".tab")?.getAttribute("title");
  const note = () => paneMenu().querySelector(".menu-note")?.textContent ?? null;
  // Only the default account: nothing to tell apart.
  expect(tip()).toBe(fixLogin.path);
  fireEvent.contextMenu(inside);
  expect(note()).toBeNull();
  fireEvent.keyDown(paneMenu(), { key: "Escape" });

  // Two accounts in use by the spaces (22.5).
  const { settings } = useHive.getState();
  const dir = "/home/me/.claude-work";
  const accounts = [{ name: "Work", config_dir: dir }];
  const env = { git_name: null, git_email: null, gh_account: null };
  const spaces = [
    { id: "a", name: "A", projects: [shop.id, api.id], env: { ...env, claude_account: null } },
    { id: "b", name: "B", projects: [], env: { ...env, claude_account: dir } },
  ];
  act(() => {
    apply({
      type: "settings",
      settings: { ...settings, claude: { ...settings.claude, accounts } },
    });
    apply({ type: "spaces", spaces, current: "a" });
  });
  expect(tip()).toBe(`${fixLogin.path}\nClaude account: Default`);
  fireEvent.contextMenu(inside);
  expect(note()).toBe("Claude account: Default");
  // Not an item: the arrows and the focus skip it.
  expect(paneItems()[0]).toBe("Copy Ctrl+Shift+C");
  fireEvent.keyDown(paneMenu(), { key: "Escape" });
  // The tab's own menu too, with the name the service sent.
  act(() => apply(opened("Work")));
  expect(tip()).toBe(`${fixLogin.path}\nClaude account: Work`);
  fireEvent.contextMenu(tab("fix-login"));
  expect(note()).toBe("Claude account: Work");
});

test("the tab's tooltip has its agent's model and effort (36.18)", async () => {
  const { id } = await openShown();
  const tip = () => screen.getByRole("tab", { name: /fix-login/ }).parentElement?.title;
  const usage = { context_tokens: 9, context_limit: 300_000, output_tokens: 9 };
  const runs = { model: "claude-opus-5-5", effort: "max" } as const;
  act(() => {
    const place = { project: shop.id, worktree: fixLogin.id, cwd: fixLogin.path };
    apply({ type: "agent_detected", channel: id, id: "s1", ...place });
    apply({ type: "agent_usage", id: "another", ...usage, ...runs });
  });
  expect(tip()).toBe(fixLogin.path);
  act(() => apply({ type: "agent_usage", id: "s1", ...usage, ...runs }));
  expect(tip()).toBe(`${fixLogin.path}\nModel: claude-opus-5-5 · Effort: max`);
  act(() => apply({ type: "agent_removed", channel: id, id: "s1" }));
  expect(tip()).toBe(fixLogin.path);
});

test("the tab's tooltip says that its agent or a subagent looks stuck (37.6)", async () => {
  const { id } = await openShown();
  const tip = () => screen.getByRole("tab", { name: /fix-login/ }).parentElement?.title;
  const place = { project: shop.id, worktree: fixLogin.id, cwd: fixLogin.path };
  const long = { kind: "long", tool: "Bash", since_ms: Date.now() - 40 * 60_000 } as const;
  const status = { ...agentStatus("working"), subagents: [], stuck: long };
  act(() => {
    apply({ type: "agent_detected", channel: id, id: "s1", ...place });
    apply({ type: "agent_state", id: "s1", ...status });
  });
  expect(tip()).toBe(`${fixLogin.path}\n40 min in the same command`);
  act(() => void apply({ type: "agent_state", id: "s1", ...status, stuck: undefined }));
  expect(tip()).toBe(fixLogin.path);
});

/** Four terminals of fix-login, 1 and 2 a pair, 3 and 4 the pair shown with 4 focused (20.5). */
function twoPairs() {
  show();
  act(() => {
    for (const id of [1, 2, 3, 4]) addTab(id, fixLogin.path);
    setSplit({ left: 1, right: 2 });
    setSplit({ left: 3, right: 4 });
  });
  const boxes = () =>
    bar()
      .getAllByRole("tab")
      .map((t) => t.closest(".tab") as HTMLElement);
  return { boxes };
}

test("a pair's tabs are drawn as one group, the partner in view or just paired, described (20.5)", () => {
  const { boxes } = twoPairs();
  const attrs = (name: string) => boxes().map((b) => b.getAttribute(name));
  expect(attrs("data-pair")).toEqual(["left", "right", "left", "right"]);
  expect(attrs("data-split")).toEqual(["paired", "paired", "view", null]);
  expect(attrs("data-active")).toEqual(["false", "false", "false", "true"]);
  // The split icon on each group's first tab only.
  expect(boxes().map((b) => !!b.querySelector(".tab-split"))).toEqual([true, false, true, false]);
  const label = bar().getAllByRole("tab")[0] as HTMLElement;
  expect(label.getAttribute("aria-description")).toBe("Split with fix-login");
  expect(boxes()[0]?.getAttribute("title")).toBe(`${fixLogin.path}\nSplit with fix-login`);
  // Over a file, no pair is in view.
  act(() => setOpenFile({ worktree: fixLogin.id, path: "a.ts" }));
  expect(attrs("data-split").slice(0, 4)).toEqual(["paired", "paired", "paired", "paired"]);
  // Unpaired, a tab is plain again.
  act(() => unsplit(1));
  expect(boxes()[0]?.hasAttribute("data-pair")).toBe(false);
  expect(label.hasAttribute("aria-description")).toBe(false);
});

test("a paired tab's menu replaces its pane with another tab of the worktree, or swaps sides (20.5)", () => {
  const { boxes } = twoPairs();
  act(() => addTab(5, fixLogin.path));
  act(() => addTab(9, apiMain.path));
  act(() => select(fixLogin.id));
  const menu = () => screen.getByRole("menu", { name: "Terminal" });
  const items = () =>
    within(menu())
      .getAllByRole("menuitem")
      .map((i) => i.textContent);
  // A tab in no pair has neither item.
  fireEvent.contextMenu(bar().getAllByRole("tab")[4] as HTMLElement);
  expect(items()).toEqual(["Split right", "Pin tab", "Close terminal"]);
  fireEvent.keyDown(menu(), { key: "Escape" });

  fireEvent.contextMenu(bar().getAllByRole("tab")[3] as HTMLElement);
  expect(items()).toEqual(["Unsplit", "Replace with", "Swap sides", "Pin tab", "Close terminal"]);
  const replace = within(menu()).getByRole("menuitem", { name: "Replace with" });
  expect(replace.getAttribute("aria-expanded")).toBe("false");
  fireEvent.keyDown(replace, { key: "ArrowDown" });
  fireEvent.keyDown(replace, { key: "ArrowRight" });
  // Its submenu: the worktree's other tabs, those of this pair left out, the first focused.
  const sub = screen.getByRole("menu", { name: "Replace with" });
  const others = within(sub).getAllByRole("menuitem");
  // Of the same name, they say their place in the bar (25.1).
  expect(others.map((i) => i.textContent)).toEqual([
    "fix-login (tab 1)",
    "fix-login (tab 2)",
    "fix-login (tab 5)",
  ]);
  expect(document.activeElement).toBe(others[0] as HTMLElement);
  fireEvent.click(replace);
  expect(screen.queryByRole("menu", { name: "Replace with" })).toBeNull();
  fireEvent.click(replace);
  fireEvent.click(
    within(screen.getByRole("menu", { name: "Replace with" })).getAllByRole(
      "menuitem",
    )[2] as HTMLElement,
  );
  expect(screen.queryByRole("menu")).toBeNull();
  expect(useHive.getState().splits).toEqual([
    { left: 1, right: 2 },
    { left: 3, right: 5 },
  ]);
  expect(useHive.getState().activeTab).toBe(5);

  fireEvent.contextMenu(bar().getAllByRole("tab")[0] as HTMLElement);
  fireEvent.click(within(menu()).getByRole("menuitem", { name: "Swap sides" }));
  expect(useHive.getState().splits).toEqual([
    { left: 3, right: 5 },
    { left: 2, right: 1 },
  ]);
  expect(boxes().map((b) => b.getAttribute("data-pair"))).toEqual([
    "left",
    "right",
    "left",
    "right",
    null,
  ]);

  // With no other terminal to take its place, Replace with is disabled.
  act(() => {
    for (const id of [3, 4, 5]) closeTerminal(id);
  });
  fireEvent.contextMenu(bar().getAllByRole("tab")[0] as HTMLElement);
  const none = within(menu()).getByRole("menuitem", { name: "Replace with" }) as HTMLButtonElement;
  expect(none.disabled).toBe(true);
});

test("the submenu opens on the menu's left when the window has no room on its right (20.5)", () => {
  twoPairs();
  const item = { left: 700, right: window.innerWidth - 10, top: 40 };
  const rect = spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(
    item as DOMRect,
  );
  // 200 wide, and narrower wherever the window's right edge squeezes it.
  const width = spyOn(HTMLElement.prototype, "offsetWidth", "get").mockImplementation(function (
    this: HTMLElement,
  ) {
    return Number.parseFloat(this.style.left) === 0 ? 200 : 60;
  });
  fireEvent.contextMenu(bar().getAllByRole("tab")[0] as HTMLElement);
  fireEvent.click(screen.getByRole("menuitem", { name: "Replace with" }));
  const place = () => {
    const { left, top } = screen.getByRole("menu", { name: "Replace with" }).style;
    return [left, top];
  };
  expect(place()).toEqual([`${700 - 4 - 200}px`, "36px"]);
  // With room, on its right (36.1: fixed in the window, so its menu's scrolling cuts nothing).
  fireEvent.click(screen.getByRole("menuitem", { name: "Replace with" }));
  item.right = 300;
  fireEvent.click(screen.getByRole("menuitem", { name: "Replace with" }));
  expect(place()).toEqual(["304px", "36px"]);
  rect.mockRestore();
  width.mockRestore();
});

test("a tab dragged onto the terminals highlights the pane it would take and takes it (20.5)", () => {
  const { boxes } = twoPairs();
  const host = document.querySelector(".terminal-host") as HTMLElement;
  const body = host.parentElement as HTMLElement;
  spyOn(body, "getBoundingClientRect").mockReturnValue({ left: 0, width: 200 } as DOMRect);
  const data = { setData() {}, effectAllowed: "", dropEffect: "" };
  const drag = (type: "dragStart" | "dragOver" | "drop" | "dragLeave", el: HTMLElement, x = 0) => {
    const event = createEvent[type](el);
    Object.assign(event, { dataTransfer: data, clientX: x });
    fireEvent(el, event);
    return event;
  };
  const highlight = () => document.querySelector(".pane-drop")?.getAttribute("data-side") ?? null;
  // Nothing dragged: no highlight.
  drag("dragOver", host, 150);
  expect(highlight()).toBeNull();

  drag("dragStart", boxes()[0] as HTMLElement);
  // The split's divider is at 50%: x 150 is over the right pane.
  expect(drag("dragOver", host, 150).defaultPrevented).toBe(true);
  expect(highlight()).toBe("right");
  drag("dragOver", host, 50);
  expect(highlight()).toBe("left");
  drag("dragLeave", host);
  expect(highlight()).toBeNull();
  drag("dragOver", host, 150);
  drag("drop", host, 150);
  expect(highlight()).toBeNull();
  expect(useHive.getState().splits).toEqual([{ left: 3, right: 1 }]);
  fireEvent.dragEnd(boxes()[0] as HTMLElement);
  // A drop with nothing dragged does nothing.
  drag("drop", host, 150);
  expect(useHive.getState().splits).toEqual([{ left: 3, right: 1 }]);
});

test("the tablist owns every tab, in the strip's order, and nothing else: each × is beside its tab (39.14)", () => {
  show();
  const tablist = screen.getByRole("tablist", { name: "Open terminals and files" });
  const owned = () => {
    const ids = tablist.getAttribute("aria-owns") ?? "";
    return ids.split(" ").map((id) => document.getElementById(id));
  };
  act(() => {
    addTab(1, shopMain.path);
    addTab(2, shopMain.path);
    setOpenFile({ worktree: shopMain.path, path: "a b/c.ts" });
    const viewTab = { plugin: "hello", view: "log", worktree: shopMain.path, host: null };
    const text = toText("t");
    const prompt = {
      ...{ prompt: "p", host: null, terminal: 1, worktree: shopMain.path, original: text },
      ...{ doc: text, saved: text, ended: false, away: false, error: null },
    };
    useHive.setState({ viewTabs: [viewTab], prompts: [prompt] });
  });
  const tabs = bar().getAllByRole("tab");
  expect(tabs).toHaveLength(5);
  expect(owned()).toEqual(tabs);
  expect(tablist.childElementCount).toBe(0);
  // Each tab's × follows it in the page, so Tab goes from one to the other.
  const closes = tabs.map((tab) => tab.nextElementSibling?.className);
  expect(closes).toEqual(tabs.map(() => "tab-close"));
  act(() => moveTab("tab:2", "tab:1", false));
  expect(owned()).toEqual(bar().getAllByRole("tab"));
  expect(owned()).not.toEqual(tabs);
});

test("a tab dropped on the bar past the last tab, or on +, goes to the end (34.2)", () => {
  show();
  act(() => {
    for (const id of [1, 2, 3]) addTab(id, fixLogin.path);
  });
  const order = () => {
    const s = useHive.getState();
    return tabsModule.barItems(s).map((item) => tabsModule.barKey(s, item));
  };
  const [one, two, three] = order();
  const data = { setData() {}, effectAllowed: "", dropEffect: "" };
  const drag = (type: "dragStart" | "dragOver" | "drop", el: HTMLElement) => {
    const event = createEvent[type](el);
    Object.assign(event, { dataTransfer: data });
    fireEvent(el, event);
    return event;
  };
  const tab = (i: number) => bar().getAllByRole("tab")[i]?.closest(".tab") as HTMLElement;
  const plus = screen.getByRole("button", { name: "New terminal or file" });
  const strip = plus.parentElement as HTMLElement;
  // "+" sits on the bar, outside the strip.
  expect(bar().queryByRole("button", { name: "New terminal or file" })).toBeNull();
  drag("dragStart", tab(0));
  expect(drag("dragOver", plus).defaultPrevented).toBe(true);
  drag("drop", plus);
  expect(order()).toEqual([two, three, one]);
  fireEvent.dragEnd(tab(2));
  drag("dragStart", tab(0));
  expect(drag("dragOver", strip).defaultPrevented).toBe(true);
  drag("drop", strip);
  expect(order()).toEqual([three, one, two]);
  fireEvent.dragEnd(tab(2));
  // On a tab, the tab's own drop decides (here before it), not the bar's beneath it.
  drag("dragStart", tab(2));
  drag("drop", tab(0));
  expect(order()).toEqual([two, three, one]);
  fireEvent.dragEnd(tab(0));
});

test("the strip keeps the shown tab in sight as widths change, unless the user scrolled it away (38.15)", () => {
  const own = globalThis.ResizeObserver;
  const observers: { fire: () => void; on: Element[] }[] = [];
  globalThis.ResizeObserver = class {
    on: Element[] = [];
    constructor(readonly fire: () => void) {
      observers.push(this);
    }
    observe(el: Element) {
      this.on.push(el);
    }
    unobserve() {}
    disconnect() {
      this.on = [];
    }
  } as unknown as typeof ResizeObserver;
  try {
    show();
    act(() => addTab(1, fixLogin.path));
    const strip = document.querySelector(".tabs") as HTMLElement;
    const shown = strip.querySelector('.tab[data-active="true"]') as HTMLElement;
    // A strip 100 px wide; the shown tab at 80 of what scrolls in it.
    let wide = 60;
    let at = 0;
    Object.defineProperty(strip, "scrollLeft", {
      get: () => at,
      set: (to: number) => {
        at = to;
      },
    });
    const box = (left: number, width: number) => ({ left, right: left + width, width }) as DOMRect;
    strip.getBoundingClientRect = () => box(0, 100);
    shown.getBoundingClientRect = () => box(80 - at, wide);
    const resized = () => {
      for (const o of observers) if (o.on.includes(shown)) o.fire();
    };
    const scrolled = (to: number) => {
      at = to;
      fireEvent.scroll(strip);
    };
    resized();
    expect(at).toBe(40);
    // Its name grows: still whole.
    wide = 80;
    resized();
    expect(at).toBe(60);
    // Grown again before the event of that scroll came: not the user's doing.
    wide = 90;
    fireEvent.scroll(strip);
    resized();
    expect(at).toBe(70);
    // The user looks at the other tabs: a new name moves nothing.
    scrolled(0);
    wide = 70;
    resized();
    expect(at).toBe(0);
    // Back at it, it is kept in sight again; wider than the strip, by its start.
    scrolled(50);
    wide = 120;
    resized();
    expect(at).toBe(80);
    fireEvent.scroll(strip);
    wide = 60;
    at = 90;
    resized();
    expect(at).toBe(80);
  } finally {
    globalThis.ResizeObserver = own;
  }
});

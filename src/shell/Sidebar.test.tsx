import { afterEach, expect, jest, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Profiler } from "react";
import { App } from "../App";
import type {
  AgentState,
  BackgroundAlert,
  BackgroundCommand,
  BackgroundStatus,
  Project,
  Running,
  ServiceMessage,
  Stuck,
  Subagent,
} from "../protocol";
import { apply } from "../reduce";
import { initialState, setVisible, useHive } from "../store";
import { closeTerminal } from "../terminals";
import { transport } from "../transport";
import { agentStatus, MOCK_FOLDER, MOCK_GROUP, MOCK_REPOS } from "../transport/mock";
import { MOCK_SHARED_TERMINALS } from "../transport/mockShared";
import * as icons from "./icons";
import { elapsed, sharedIn } from "./Sidebar";
import * as cells from "./StateCell";
import { STATE_LABEL } from "./StateCell";

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const [shop, api] = MOCK_REPOS;
const tree = () => screen.getByRole("navigation", { name: "Projects" });

test("projects show their worktrees with the service's names and paths", () => {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop, api] }));
  const rows = [...tree().querySelectorAll(".tree-row")].map((r) => [
    r.className,
    r.textContent,
    r.getAttribute("title"),
  ]);
  expect(rows).toEqual([
    ["tree-row project", "shop", "/home/user/projects/shop"],
    ["tree-row worktree", "main", "/home/user/projects/shop"],
    [
      "tree-row worktree",
      "fix-login↑3↓1+4−1",
      "/home/user/projects/shop/.claude/worktrees/fix-login",
    ],
    [
      "tree-row worktree",
      "feat-checkout↑1+48−2",
      "/home/user/projects/shop/.claude/worktrees/feat-checkout",
    ],
    ["tree-row project", "api", "/home/user/projects/api"],
    // The main worktree's changes too; a clean one shows none.
    ["tree-row worktree", "main+44−7", "/home/user/projects/api"],
    [
      "tree-row worktree",
      "refactor-auth↓2+24−49merged",
      "/home/user/projects/api/.claude/worktrees/refactor-auth",
    ],
  ]);
  expect(tree().textContent).not.toContain("No projects");
});

test("a project collapses and expands", () => {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop] }));
  const chevron = screen.getByRole("button", { name: "Collapse shop" });
  expect(chevron.getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(chevron);
  expect(screen.queryByRole("button", { name: "fix-login" })).toBeNull();
  const expand = screen.getByRole("button", { name: "Expand shop" });
  expect(expand.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(expand);
  expect(screen.getByRole("button", { name: "fix-login" })).toBeDefined();
});

test("clicking a row selects it", () => {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop] }));
  const worktree = screen.getByRole("button", { name: "fix-login" });
  fireEvent.click(worktree);
  expect(useHive.getState().selection).toBe(shop.worktrees[1].id);
  expect(worktree.getAttribute("aria-current")).toBe("true");
  expect(worktree.parentElement?.dataset.selected).toBe("true");
  fireEvent.click(screen.getByRole("button", { name: "shop" }));
  expect(useHive.getState().selection).toBe(shop.id);
  expect(worktree.getAttribute("aria-current")).toBe("false");
});

test("a project whose worktrees cannot be listed says why", () => {
  render(<App />);
  const error = "git worktree list --porcelain -z failed: fatal: cannot change to '/gone'";
  act(() => apply({ type: "projects", projects: [{ ...shop, worktrees: [], error }] }));
  expect(tree().querySelector(".tree-error")?.textContent).toBe(error);
});

test("with no project the tree says how to add one; with no service, what it waits for (34.1)", () => {
  render(<App />);
  const empty = () => tree().querySelector(".hint");
  expect(empty()?.textContent).toBe("Projects show once the service connects");
  act(() => {
    apply({ type: "welcome", version: "0.1.0", distro: null });
    apply({ type: "projects", projects: [] });
  });
  expect(empty()?.className).toBe("hint tree-empty");
  expect(
    [...(empty()?.children ?? [])].map((c) => [c.textContent, c.querySelector("kbd")?.textContent]),
  ).toEqual([
    ["No projects", undefined],
    ["Add a repository with ProjectCtrl+Shift+O", "Ctrl+Shift+O"],
  ]);
  // A Viewer of a teammate's Hive adds none: only what it is.
  act(() => {
    useHive.setState({
      host: "alice",
      links: { alice: { state: "connected", since: 0, owner: "alice", you: { role: "viewer" } } },
    } as never);
  });
  expect(empty()?.textContent).toBe("No projects");
});

test("refresh asks the service for the projects again", () => {
  const list = spyOn(transport, "listProjects");
  render(<App />);
  fireEvent.click(screen.getByTitle("Refresh worktrees"));
  expect(list).toHaveBeenCalledTimes(1);
  list.mockRestore();
});

test("an agent shows under the worktree it was placed in and shows its tab when clicked", async () => {
  render(<App />);
  const fixLogin = shop.worktrees[1];
  act(() => {
    apply({ type: "projects", projects: [shop] });
    // The terminal was opened in main; the service placed the agent by its own cwd.
    useHive.setState({
      tabs: [
        { id: 1, cwd: shop.path },
        { id: 2, cwd: shop.path },
      ],
      activeTab: 2,
    });
    const placed = { project: shop.id, worktree: fixLogin.id, cwd: `${fixLogin.path}/src` };
    apply({ type: "agent_detected", channel: 1, id: "s1", ...placed });
    apply({ type: "agent_detected", channel: 9, id: "s2", ...placed });
    apply({
      type: "agent_detected",
      channel: 2,
      id: "s3",
      project: null,
      worktree: null,
      cwd: "/tmp",
    });
  });
  const rows = [...tree().querySelectorAll(".tree-row")].map((r) => [r.className, r.textContent]);
  expect(rows).toEqual([
    ["tree-row project", "shop"],
    ["tree-row worktree", "main"],
    ["tree-row worktree", "fix-login↑3↓1+4−1"],
    ["tree-row agent", "Claudeidle"],
    ["tree-row agent", "Claudeidle"],
    ["tree-row worktree", "feat-checkout↑1+48−2"],
  ]);
  const [agent, orphan] = screen.getAllByRole("button", { name: "idle Claude" });
  // Just the state and the name: no provider icon before the title.
  expect(agent.querySelectorAll("svg")).toHaveLength(1);
  expect(agent.querySelector("svg")?.parentElement?.classList.contains("state-icon")).toBe(true);
  expect(agent.parentElement?.getAttribute("title")).toBe(`${fixLogin.path}/src`);
  expect(agent.getAttribute("aria-current")).toBe("false");
  fireEvent.click(agent);
  expect(useHive.getState().activeTab).toBe(1);
  expect(agent.getAttribute("aria-current")).toBe("true");
  expect(agent.parentElement?.dataset.selected).toBe("true");
  // An agent whose tab is gone does nothing.
  fireEvent.click(orphan);
  expect(useHive.getState().activeTab).toBe(1);
  act(() => apply({ type: "agent_removed", channel: 1, id: "s1" }));
  expect(screen.getAllByRole("button", { name: "idle Claude" })).toHaveLength(1);
  // Once the agent names its session, the row shows that name instead.
  act(() => apply({ type: "agent_title", channel: 9, id: "s2", title: "Fix the login redirect" }));
  expect(screen.getByRole("button", { name: "idle Fix the login redirect" })).toBeTruthy();
  // `hive badge` in its terminal shows on the row.
  act(() => apply({ type: "badge", channel: 9, text: "db" }));
  const badge = screen.getByText("db");
  expect(badge.className).toBe("tab-badge label-badge");
  expect(badge.parentElement?.getAttribute("aria-current")).toBe("false");
});

test("with more than one Claude account, an agent's tooltip names its terminal's (21.7)", () => {
  render(<App />);
  const fixLogin = shop.worktrees[1];
  const cwd = `${fixLogin.path}/src`;
  act(() => {
    apply({ type: "projects", projects: [shop] });
    apply({ type: "terminal_opened", channel: 1, worktree: fixLogin.id, account: "Work" });
    apply({
      type: "agent_detected",
      channel: 1,
      id: "s1",
      project: shop.id,
      worktree: fixLogin.id,
      cwd,
    });
  });
  const tip = () => tree().querySelector(".tree-row.agent")?.getAttribute("title");
  // Only the default account: its folder alone.
  expect(tip()).toBe(cwd);
  const { settings } = useHive.getState();
  const dir = "/home/me/.claude-work";
  const accounts = [{ name: "Work", config_dir: dir }];
  act(() =>
    apply({
      type: "settings",
      settings: { ...settings, claude: { ...settings.claude, accounts } },
    }),
  );
  // An account added but not in use by a space: still one account in use (22.5).
  expect(tip()).toBe(cwd);
  const env = { git_name: null, git_email: null, gh_account: null };
  const spaces = [
    { id: "a", name: "A", projects: [shop.id], env: { ...env, claude_account: null } },
    { id: "b", name: "B", projects: [], env: { ...env, claude_account: dir } },
  ];
  act(() => apply({ type: "spaces", spaces, current: "a" }));
  expect(tip()).toBe(`${cwd}\nClaude account: Work`);
});

test("a note is a line of its worktree's or agent's tooltip (36.12)", () => {
  render(<App />);
  const fixLogin = shop.worktrees[1];
  const at = { project: shop.id, worktree: fixLogin.id, cwd: fixLogin.path };
  act(() => {
    apply({ type: "projects", projects: [shop] });
    apply({ type: "agent_detected", channel: 1, id: "s1", ...at });
    apply({
      type: "notes",
      items: [
        { target: { kind: "worktree", path: fixLogin.path }, text: "for the demo" },
        { target: { kind: "session", id: "s1" }, text: "test the login" },
      ],
    });
  });
  const tips = (kind: string) =>
    [...tree().querySelectorAll(`.tree-row.${kind}`)].map((row) => row.getAttribute("title"));
  expect(tips("worktree")).toContain(`${fixLogin.path}\nNote: for the demo`);
  expect(tips("worktree")).toContain(shop.worktrees[0].path);
  expect(tips("agent")).toEqual([`${fixLogin.path}\nNote: test the login`]);
});

test("agents and their subagents show the state the service sent, named for screen readers", () => {
  render(<App />);
  const none = { activity: null, since_ms: 0 };
  const [main, fixLogin] = shop.worktrees;
  const at = (w: typeof main) => ({ project: shop.id, worktree: w.id, cwd: w.path });
  act(() => {
    apply({ type: "projects", projects: [shop] });
    useHive.setState({ tabs: [{ id: 1, cwd: shop.path }], activeTab: null });
    apply({ type: "agent_detected", channel: 1, id: "s1", ...at(fixLogin) });
    apply({ type: "agent_detected", channel: 2, id: "s2", ...at(main) });
    apply({
      type: "agent_state",
      id: "s1",
      ...agentStatus("waiting_permission"),
      subagents: [
        {
          id: "a1",
          agent_type: "Explore",
          teammate_name: null,
          state: "working",
          worktree: null,
          ...none,
        },
        {
          id: "a2",
          agent_type: null,
          teammate_name: null,
          state: "waiting_permission",
          worktree: null,
          ...none,
        },
      ],
    });
    apply({ type: "agent_state", id: "s2", ...agentStatus("ended"), subagents: [] });
  });
  const rows = [...tree().querySelectorAll(".tree-row.agent")].map((r) => [
    r.querySelector(".state-icon")?.getAttribute("aria-label"),
    r.querySelector(".state-label")?.textContent,
    r.querySelector(".label")?.textContent,
  ]);
  expect(rows).toEqual([
    ["ended", "ended", "Claude"],
    ["waiting for permission", "waiting for permission", "Claude"],
  ]);
  // Each subagent is one quiet line under its agent (9.35): its state's icon and its type.
  const lines = () =>
    [...tree().querySelectorAll(".subagent-line")].map((l) => [
      l.querySelector(".state-icon")?.getAttribute("aria-label"),
      l.querySelector(".subagent-type")?.textContent,
    ]);
  expect(lines()).toEqual([
    ["working", "Explore"],
    ["waiting for permission", "subagent"],
  ]);
  const s1 = tree().querySelectorAll(".tree-row.agent")[1] as HTMLElement;
  expect(s1.parentElement?.querySelectorAll(".subagent-line")).toHaveLength(2);
  // Every state has its own shape.
  const shapes = new Set<string>();
  for (const state of Object.keys(STATE_LABEL) as AgentState[]) {
    act(() => apply({ type: "agent_state", id: "s2", ...agentStatus(state), subagents: [] }));
    // s2 is the first agent (main comes before fix-login).
    const icon = within(tree().querySelector(".tree-row.agent") as HTMLElement).getByRole("img", {
      name: STATE_LABEL[state],
    });
    expect(icon.getAttribute("data-state")).toBe(state);
    shapes.add(icon.innerHTML.replace(/<title>.*<\/title>/, ""));
  }
  expect(shapes.size).toBe(9);
  // A subagent line is no control: nothing in it takes the focus, and clicking it or asking
  // for its menu changes nothing (no conversation, selection or tab).
  const line = tree().querySelector(".subagent-line") as HTMLElement;
  expect(line.querySelector("button, [tabindex]")).toBeNull();
  expect(line.hasAttribute("tabindex")).toBe(false);
  const place = () => {
    const s = useHive.getState();
    return [s.selection, s.activeTab, s.fileShown, s.menu, s.projectMenu];
  };
  const before = place();
  fireEvent.click(line);
  fireEvent.click(line.querySelector(".subagent-type") as HTMLElement);
  fireEvent.contextMenu(line);
  expect(place()).toEqual(before);
  // Its agent's row still shows the agent's terminal.
  fireEvent.click(within(s1).getByRole("button"));
  expect(useHive.getState().activeTab).toBe(1);
  // Subagents that ended leave the tree.
  act(() => apply({ type: "agent_state", id: "s1", ...agentStatus("idle"), subagents: [] }));
  expect(tree().querySelector(".subagent-line")).toBeNull();
});

test("elapsed time reads in seconds, minutes, then hours", () => {
  const at = (ms: number) => elapsed(1_000_000, 1_000_000 + ms);
  expect([-5, 0, 59_999, 60_000, 3_599_999, 3_600_000, 90_000_000].map(at)).toEqual([
    "0s",
    "0s",
    "59s",
    "1m",
    "59m",
    "1h",
    "25h",
  ]);
});

test("rows show the time in the state and the activity, all ticking on one timer", () => {
  const now = 5_000_000;
  const clock = spyOn(Date, "now").mockReturnValue(now);
  const timers = spyOn(globalThis, "setInterval");
  const stops = spyOn(globalThis, "clearInterval");
  const ticks = () => timers.mock.calls.filter(([, ms]) => ms === 1000);
  try {
    render(<App />);
    const [main] = shop.worktrees;
    act(() => {
      apply({ type: "projects", projects: [shop] });
      apply({ type: "agent_detected", channel: 1, id: "s1", project: shop.id, ...at(main) });
      apply({
        type: "agent_state",
        id: "s1",
        ...agentStatus("with_subagents", "Editing src/x.ts", now - 125_000),
        subagents: [
          {
            id: "a1",
            agent_type: "Explore",
            teammate_name: null,
            state: "working",
            worktree: null,
            activity: "Reading src/y.ts",
            since_ms: now - 5_000,
          },
          {
            id: "a2",
            agent_type: "Plan",
            teammate_name: null,
            state: "idle",
            worktree: null,
            activity: null,
            since_ms: now - 65_000,
          },
        ],
      });
    });
    // After the state's name: what it is doing, then the time in the state.
    const meta = () =>
      [...tree().querySelectorAll(".state-line")].map((line) =>
        [...line.querySelectorAll(".state-activity, .state-time")]
          .map((m) => m.textContent)
          .join(" · "),
      );
    // A subagent's line: its type, its activity (none while idle), then its time.
    const lines = () =>
      [...tree().querySelectorAll(".subagent-line")].map((l) =>
        [...l.querySelectorAll(":scope > span:not(.state-icon)")].map(
          (s) => `${s.className}=${s.textContent}`,
        ),
      );
    expect(meta()).toEqual(["Editing src/x.ts · 2m"]);
    expect(lines()).toEqual([
      ["subagent-type=Explore", "subagent-activity=Reading src/y.ts", "subagent-time=5s"],
      ["subagent-type=Plan", "subagent-time=1m"],
    ]);
    expect(ticks()).toHaveLength(1);
    clock.mockReturnValue(now + 3_600_000);
    act(() => (ticks()[0][0] as () => void)());
    expect(meta()).toEqual(["Editing src/x.ts · 1h"]);
    expect(lines().map((l) => l.at(-1))).toEqual(["subagent-time=1h", "subagent-time=1h"]);
    // Hidden, the timer stops (D18.11); shown again, the rows catch up at once on a new one.
    act(() => setVisible(false));
    expect(stops).toHaveBeenCalledTimes(1);
    act(() => useHive.setState({ focused: true }));
    expect(ticks()).toHaveLength(1);
    clock.mockReturnValue(now + 7_200_000);
    act(() => setVisible(true));
    expect(meta()).toEqual(["Editing src/x.ts · 2h"]);
    expect(ticks()).toHaveLength(2);
    // The context used shows once the service sent it, on the agent's row only.
    const ctx = () => [...tree().querySelectorAll(".state-ctx")].map((m) => m.textContent);
    expect(ctx()).toEqual([]);
    const usage = { context_tokens: 84_400, context_limit: 200_000, output_tokens: 9 };
    act(() => apply({ type: "agent_usage", id: "s1", ...usage }));
    expect(ctx()).toEqual(["ctx 42%"]);
    // The window the service sent (1M for Opus 5.5), rounded down.
    const long = { context_tokens: 52_900, context_limit: 1_000_000, output_tokens: 9 };
    act(() => apply({ type: "agent_usage", id: "s1", ...long }));
    expect(ctx()).toEqual(["ctx 5%"]);
    act(() => apply({ type: "agent_usage", id: "s1", ...long, context_tokens: 105_900 }));
    expect(ctx()).toEqual(["ctx 10%"]);
    // The last row gone, the timer stops.
    expect(stops).toHaveBeenCalledTimes(1);
    cleanup();
    expect(stops).toHaveBeenCalledTimes(2);
  } finally {
    clock.mockRestore();
    timers.mockRestore();
    stops.mockRestore();
  }
});

const at = (w: (typeof shop.worktrees)[number]) => ({ worktree: w.id, cwd: w.path });

test("an agent waiting for you shows how long its prompt cache lasts (36.17)", () => {
  jest.useFakeTimers();
  try {
    render(<App />);
    const [main] = shop.worktrees;
    const state = (state: AgentState) =>
      act(() => {
        const status = agentStatus(state, null, Date.now());
        apply({ type: "agent_state", id: "s1", ...status, subagents: [] });
      });
    const context = (context_tokens: number) =>
      act(() => {
        const rest = { context_limit: 1_000_000, output_tokens: 9 };
        apply({ type: "agent_usage", id: "s1", context_tokens, ...rest });
      });
    const cache = (left: number | null, recache_tokens: number | null = 84_400) =>
      act(() => {
        const expires_at = left === null ? null : Math.floor(Date.now() / 1000) + left;
        apply({ type: "agent_cache", id: "s1", cache: { expires_at, recache_tokens } });
      });
    const pass = (seconds: number) => act(() => jest.advanceTimersByTime(seconds * 1000));
    const note = () => tree().querySelector(".state-cache");
    act(() => {
      apply({ type: "projects", projects: [shop] });
      apply({ type: "agent_detected", channel: 1, id: "s1", project: shop.id, ...at(main) });
    });
    state("waiting_you");
    // An older Claude Code says nothing of it.
    expect(note()).toBeNull();
    cache(9 * 60 - 1);
    expect(note()?.textContent).toBe("cache 8 min");
    // The row's tooltip has it too, after its folder: it stays there with no room on the line.
    const tooltip = () => tree().querySelector(".tree-row.agent")?.getAttribute("title");
    expect(tooltip()).toBe(
      `${main?.path}\nThe prompt cache goes cold in 8 min: a prompt after that reads 84k tokens again`,
    );
    // Between the state and its time.
    expect(note()?.parentElement?.previousElementSibling?.className).toBe("state-label");
    expect(note()?.parentElement?.nextElementSibling?.className).toBe("state-time");
    pass(7 * 60);
    expect(note()?.textContent).toBe("cache 1 min");
    pass(60);
    expect(note()?.textContent).toBe("cache <1 min");
    // Cold, a small session says nothing; a large one does.
    pass(60);
    expect(note()).toBeNull();
    expect(tooltip()).toBe(main?.path);
    // By the tokens read again, known before the transcript's usage; never by its context, which
    // is still the old one right after a compaction, when those tokens are not known.
    cache(null, 100_000);
    expect(note()?.textContent).toBe("cache cold");
    expect(tooltip()).toContain("the next prompt reads 100k tokens again");
    context(500_000);
    cache(null, null);
    expect(note()).toBeNull();
    cache(null, 100_000);
    // Each state that waits for you, and no other.
    const waiting = [
      "waiting_permission",
      "waiting_plan",
      "waiting_answer",
      "waiting_you",
    ] as const;
    for (const waits of waiting) {
      state(waits);
      expect(note()?.textContent).toBe("cache cold");
    }
    for (const other of ["working", "with_subagents", "idle", "error", "ended"] as const) {
      state(other);
      expect(note()).toBeNull();
    }
    state("waiting_you");
    act(() => apply({ type: "agent_cache", id: "s1", cache: null }));
    expect(note()).toBeNull();
  } finally {
    cleanup();
    jest.useRealTimers();
  }
});

test("an agent's tooltip has all its parts, each once: folder, account, note, model, cache, reminder", () => {
  render(<App />);
  const { path: cwd, id: worktree } = shop.worktrees[1];
  const { settings } = useHive.getState();
  const dir = "/home/me/.claude-work";
  const env = { git_name: null, git_email: null, gh_account: null, claude_account: null };
  const used = { context_tokens: 9, context_limit: 300_000, output_tokens: 9 };
  const status = { ...agentStatus("waiting_you", null, Date.now()), pending: false };
  const messages: ServiceMessage[] = [
    { type: "projects", projects: [shop] },
    {
      type: "settings",
      settings: {
        ...settings,
        claude: { ...settings.claude, accounts: [{ name: "Work", config_dir: dir }] },
      },
    },
    {
      type: "spaces",
      spaces: [
        { id: "a", name: "A", projects: [shop.id], env },
        { id: "b", name: "B", projects: [], env: { ...env, claude_account: dir } },
      ],
      current: "a",
    },
    { type: "terminal_opened", channel: 1, worktree, account: "Work" },
    { type: "agent_detected", channel: 1, id: "s1", project: shop.id, worktree, cwd },
    { type: "agent_usage", id: "s1", ...used, model: "claude-opus-5-5", effort: "high" },
    { type: "agent_cache", id: "s1", cache: { expires_at: null, recache_tokens: 200_000 } },
    { type: "notes", items: [{ target: { kind: "session", id: "s1" }, text: "test it" }] },
    { type: "agent_state", id: "s1", ...status, subagents: [], remind_at: Date.now() + 60_000 },
  ];
  act(() => messages.forEach((message) => void apply(message)));
  const tip = tree().querySelector(".tree-row.agent")?.getAttribute("title");
  expect(tip?.split("\n")).toEqual([
    cwd,
    "Claude account: Work",
    "Note: test it",
    "Model: claude-opus-5-5 · Effort: high",
    expect.stringContaining("the next prompt reads 200k tokens again"),
    expect.stringMatching(/remind/i),
  ]);
});

test("an agent's tooltip has its model and effort, each subagent's its own (36.18)", () => {
  render(<App />);
  const [main] = shop.worktrees;
  const subagent = (id: string, more: Partial<Subagent>) => ({
    id,
    agent_type: "Explore",
    teammate_name: null,
    state: "working" as const,
    worktree: null,
    activity: null,
    since_ms: Date.now(),
    ...more,
  });
  const usage = (more: Running) =>
    act(() => {
      const rest = { context_tokens: 60_000, context_limit: 300_000, output_tokens: 9 };
      apply({ type: "agent_usage", id: "s1", ...rest, ...more });
    });
  act(() => {
    apply({ type: "projects", projects: [shop] });
    apply({ type: "agent_detected", channel: 1, id: "s1", project: shop.id, ...at(main) });
    const subagents = [
      subagent("a1", { model: "claude-haiku-4-5", effort: "low", worktree: "/own" }),
      subagent("a2", { model: "claude-sonnet-5" }),
      subagent("a3", {}),
    ];
    const status = agentStatus("waiting_you", null, Date.now());
    apply({ type: "agent_state", id: "s1", ...status, subagents });
  });
  const row = () => tree().querySelector<HTMLElement>(".tree-row.agent");
  // An older Claude Code, its transcript not read yet: its folder alone.
  expect(row()?.title).toBe(`${main?.path}`);
  usage({ model: "claude-opus-5-5", effort: "high" });
  expect(row()?.title).toBe(`${main?.path}\nModel: claude-opus-5-5 · Effort: high`);
  // Before the prompt cache's line; the row itself shows only the share of the exact window.
  const cache = { expires_at: Math.floor(Date.now() / 1000) + 510, recache_tokens: null };
  act(() => apply({ type: "agent_cache", id: "s1", cache }));
  expect(row()?.title.split("\n")[1]).toBe("Model: claude-opus-5-5 · Effort: high");
  expect(row()?.title.split("\n")[2]).toStartWith("The prompt cache");
  expect(row()?.textContent).toContain("ctx 20%");
  expect(row()?.textContent).not.toContain("opus");
  // `/model` to one without effort.
  usage({ model: "claude-haiku-4-5" });
  expect(row()?.title.split("\n")[1]).toBe("Model: claude-haiku-4-5");
  const lines = [...tree().querySelectorAll<HTMLElement>(".subagent-line")].map((l) => l.title);
  expect(lines).toEqual([
    "/own\nModel: claude-haiku-4-5 · Effort: low",
    "Model: claude-sonnet-5",
    "",
  ]);
});

test("an agent and a subagent that look stuck each have a quiet sign in words (37.6)", () => {
  render(<App />);
  const [main] = shop.worktrees;
  const minutesAgo = (n: number) => Date.now() - n * 60_000;
  const again: Stuck = { kind: "repeating", tool: "Bash", times: 5, secs: 180 };
  const long: Stuck = { kind: "long", tool: "Edit", since_ms: minutesAgo(65) };
  const say = (own?: Stuck, sub?: Stuck) =>
    act(() => {
      const explorer: Subagent = {
        id: "a1",
        agent_type: "Explore",
        teammate_name: null,
        state: "working",
        worktree: null,
        activity: null,
        since_ms: Date.now(),
        stuck: sub,
      };
      const status = agentStatus("working", null, Date.now());
      apply({ type: "agent_state", id: "s1", ...status, subagents: [explorer], stuck: own });
    });
  act(() => {
    apply({ type: "projects", projects: [shop] });
    apply({ type: "agent_detected", channel: 1, id: "s1", project: shop.id, ...at(main) });
  });
  const row = () => tree().querySelector<HTMLElement>(".tree-row.agent") as HTMLElement;
  const line = () => tree().querySelector<HTMLElement>(".subagent-line") as HTMLElement;
  const signs = () => within(tree()).queryAllByRole("img", { name: /same/i });
  say();
  expect(signs()).toHaveLength(0);
  say(again);
  const words = "Same command 5× in 3 min";
  expect(within(row()).getByRole("img", { name: words }).title).toBe(words);
  // In the row's own name, so a screen reader says it with the agent.
  expect(within(row()).getByRole("button", { name: /working.*Same command 5×/ })).toBeTruthy();
  expect(row().title).toBe(`${main?.path}\n${words}`);
  expect(signs()).toHaveLength(1);
  say(undefined, long);
  expect(within(line()).getByRole("img", { name: "1 h 5 min in the same Edit call" })).toBeTruthy();
  expect(row().title).toBe(`${main?.path}\nExplore: 1 h 5 min in the same Edit call`);
  expect(signs()).toHaveLength(1);
  // It asks nothing of the user.
  expect(document.querySelector(".pending-count")).toBeNull();
});

test("a tick renders only the rows whose time text changed (19.15)", () => {
  jest.useFakeTimers();
  try {
    let commits = 0;
    render(
      <Profiler id="app" onRender={() => commits++}>
        <App />
      </Profiler>,
    );
    const [main] = shop.worktrees;
    const state = (ago: number, sub: number) =>
      apply({
        type: "agent_state",
        id: "s1",
        ...agentStatus("with_subagents", null, Date.now() - ago),
        subagents: [
          {
            id: "a1",
            agent_type: "Explore",
            teammate_name: null,
            state: "working",
            worktree: null,
            activity: null,
            since_ms: Date.now() - sub,
          },
        ],
      });
    act(() => {
      apply({ type: "projects", projects: [shop] });
      apply({ type: "agent_detected", channel: 1, id: "s1", project: shop.id, ...at(main) });
      state(300_000, 300_000);
    });
    const times = () =>
      [...tree().querySelectorAll(".state-time, .subagent-time")].map((m) => m.textContent);
    // Both at 5 minutes: 30 ticks change no text, so nothing renders.
    commits = 0;
    for (let i = 0; i < 30; i++) act(() => jest.advanceTimersByTime(1000));
    expect([commits, times()]).toEqual([0, ["5m", "5m"]]);
    // A subagent under a minute still updates each second.
    act(() => state(300_000, 10_000));
    commits = 0;
    for (let i = 0; i < 30; i++) act(() => jest.advanceTimersByTime(1000));
    expect([commits, times()]).toEqual([30, ["5m", "40s"]]);
  } finally {
    jest.useRealTimers();
  }
});

test("a 🟠 the service no longer counts as pending is drawn muted, in its row and rolled up", () => {
  render(<App />);
  const [main, fixLogin] = shop.worktrees;
  act(() => apply({ type: "projects", projects: [shop] }));
  const agent = (id: string, worktree: string, state: AgentState, pending?: boolean) => {
    const placed = { project: shop.id, worktree, cwd: worktree };
    apply({ type: "agent_detected", channel: 1, id, ...placed });
    const status = { ...agentStatus(state), ...(pending === undefined ? {} : { pending }) };
    apply({ type: "agent_state", id, ...status, subagents: [] });
  };
  act(() => {
    agent("seen", main.id, "waiting_you", false);
    agent("unseen", fixLogin.id, "waiting_you");
  });
  const row = (worktree: string) =>
    screen.getByRole("button", { name: worktree }).closest("li")?.querySelector(".tree-row.agent");
  const drawn = (el: Element | null | undefined) =>
    [".state-icon", ".label", ".state-label"].map((part) =>
      el?.querySelector(part)?.hasAttribute("data-muted"),
    );
  // Icon, title and "waiting for you" muted; the icon says so to screen readers.
  expect(drawn(row("main"))).toEqual([true, true, true]);
  expect(row("main")?.querySelector(".state-icon")?.getAttribute("aria-label")).toBe(
    "waiting for you, seen",
  );
  expect(drawn(row("fix-login"))).toEqual([false, false, false]);
  // Only a 🟠: another state not pending is drawn as usual.
  act(() => agent("seen", main.id, "working"));
  expect(drawn(row("main"))).toEqual([false, false, false]);
  // Collapsed, an unseen 🟠 wins over a seen one; with only seen ones, the rollup is muted.
  act(() => agent("seen", main.id, "waiting_you", false));
  fireEvent.click(screen.getByRole("button", { name: "Collapse shop" }));
  const rollup = () =>
    screen
      .getByRole("button", { name: /^shop\b/ })
      .closest(".tree-row")
      ?.querySelector(".state-icon");
  expect(rollup()?.hasAttribute("data-muted")).toBe(false);
  act(() => agent("unseen", fixLogin.id, "waiting_you", false));
  expect(rollup()?.getAttribute("aria-label")).toBe("waiting for you, seen");
  // A dialog still outranks them.
  act(() => agent("unseen", fixLogin.id, "waiting_permission"));
  expect(rollup()?.getAttribute("data-state")).toBe("waiting_permission");
});

test("a collapsed node shows the most urgent state inside; the bell counts pending agents", () => {
  render(<App />);
  const [main, fixLogin] = shop.worktrees;
  const agent = (id: string, worktree: (typeof main)["id"] | null, state?: AgentState) => {
    const project = MOCK_REPOS.find((p) => p.worktrees.some((w) => w.id === worktree));
    const placed = { project: project?.id ?? null, worktree, cwd: worktree };
    apply({ type: "agent_detected", channel: 1, id, ...placed });
    if (state) apply({ type: "agent_state", id, ...agentStatus(state), subagents: [] });
  };
  // In the title bar: a bell with the number of pending agents.
  const counter = () => document.querySelector(".pending-bell") as HTMLButtonElement;
  act(() => apply({ type: "projects", projects: [shop, api] }));
  expect([counter().textContent, counter().title]).toEqual([
    "",
    "Notifications (F8: next pending)",
  ]);
  act(() => {
    agent("s1", main.id, "working");
    agent("s2", fixLogin.id, "idle");
    agent("s3", api.worktrees[0].id, "error");
    agent("s4", api.worktrees[1].id);
  });
  expect(counter().textContent).toBe("1");
  act(() => {
    agent("s2", fixLogin.id, "waiting_you");
    agent("s5", null, "waiting_permission");
  });
  // An agent outside every project still counts.
  expect(counter().textContent).toBe("3");
  expect(counter().getAttribute("aria-label")).toBe("3 pending: notifications");

  // The rollup sits in the row, after the name and its badges.
  const rollupOf = (button: HTMLElement) =>
    button.closest(".tree-row")?.querySelector(".state-icon") ?? null;
  const rollup = (name: string) =>
    rollupOf(screen.getByRole("button", { name: new RegExp(`^${name}\\b`) }));
  // Expanded nodes show nothing; a worktree without agents has nothing to collapse.
  expect(rollup("shop")).toBeNull();
  expect(screen.queryByRole("button", { name: "Collapse feat-checkout" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Collapse fix-login" }));
  expect(rollup("fix-login")?.getAttribute("data-state")).toBe("waiting_you");
  expect(screen.getAllByRole("button", { name: /Claude/ })).toHaveLength(3);
  // A main worktree collapses apart from its project (they share an id).
  fireEvent.click(screen.getAllByRole("button", { name: "Collapse main" })[1]);
  const apiMain = screen.getAllByRole("button", { name: "main" })[1] as HTMLElement;
  expect(rollupOf(apiMain)?.getAttribute("data-state")).toBe("error");
  expect(screen.getByRole("button", { name: "refactor-auth" })).toBeDefined();
  // No state yet: nothing to show.
  fireEvent.click(screen.getByRole("button", { name: "Collapse refactor-auth" }));
  expect(rollup("refactor-auth")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Collapse shop" }));
  fireEvent.click(screen.getByRole("button", { name: "Collapse api" }));
  expect(rollup("shop")?.getAttribute("aria-label")).toBe("waiting for you");
  expect(rollup("api")?.getAttribute("data-state")).toBe("error");
  // The service's urgency decides, not the order the agents came in.
  act(() => agent("s1", main.id, "waiting_permission"));
  expect(rollup("shop")?.getAttribute("data-state")).toBe("waiting_permission");

  // The bell's inbox lists the pending agents first; clicking one goes to it, as F8 does.
  fireEvent.click(counter());
  fireEvent.click(screen.getAllByRole("menuitem")[0] as HTMLElement);
  expect(useHive.getState().selection).toBe("s1");
  expect(screen.getByRole("button", { name: /^shop/ }).querySelector(".state-icon")).toBeNull();
});

test("the agent F8 picks is selected and scrolled into view", () => {
  const scroll = spyOn(HTMLElement.prototype, "scrollIntoView");
  render(<App />);
  const placed = { project: shop.id, worktree: shop.worktrees[1].id, cwd: null };
  act(() => {
    apply({ type: "projects", projects: [shop] });
    apply({ type: "agent_detected", channel: 7, id: "s1", ...placed });
  });
  const row = tree().querySelector(".tree-row.agent") as HTMLElement;
  expect(row.dataset.selected).toBe("false");
  expect(scroll).not.toHaveBeenCalled();
  act(() => useHive.setState({ selection: "s1" }));
  expect(row.dataset.selected).toBe("true");
  expect(scroll).toHaveBeenCalledWith({ block: "nearest" });
  scroll.mockRestore();
});

test("arrow keys move in the tree and collapse or expand a project", () => {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop, api] }));
  const row = (name: string, i = 0) => screen.getAllByRole("button", { name })[i];
  const key = (key: string) => fireEvent.keyDown(document.activeElement as Element, { key });
  // Keys outside the rows are not the tree's.
  screen.getByTitle("Refresh worktrees").focus();
  key("ArrowDown");
  expect(document.activeElement).toBe(screen.getByTitle("Refresh worktrees"));

  row("shop").focus();
  key("ArrowUp");
  expect(document.activeElement).toBe(row("shop"));
  key("ArrowDown");
  expect(document.activeElement).toBe(row("main"));
  // A worktree has nothing to collapse.
  key("ArrowLeft");
  expect(row("fix-login")).toBeDefined();
  key("ArrowUp");
  key("ArrowRight");
  expect(row("fix-login")).toBeDefined();
  key("ArrowLeft");
  expect(screen.queryByRole("button", { name: "fix-login" })).toBeNull();
  key("ArrowLeft");
  expect(screen.queryByRole("button", { name: "fix-login" })).toBeNull();
  key("ArrowDown");
  expect(document.activeElement).toBe(row("api"));
  key("ArrowUp");
  key("ArrowRight");
  expect(row("fix-login")).toBeDefined();
  // Other keys (Enter clicks the row, which selects it) are left alone.
  key("Tab");
  expect(document.activeElement).toBe(row("shop"));
});

test("a teammate's line shows its name, over its type", () => {
  render(<App />);
  const [main] = shop.worktrees;
  const line = (id: string, teammate_name: string | null) =>
    ({
      id,
      agent_type: "general-purpose",
      teammate_name,
      state: "idle",
      worktree: null,
      activity: null,
      since_ms: 0,
    }) as const;
  act(() => {
    apply({ type: "projects", projects: [shop] });
    apply({
      type: "agent_detected",
      channel: 1,
      id: "s1",
      project: shop.id,
      worktree: main.id,
      cwd: main.path,
    });
    apply({
      type: "agent_state",
      id: "s1",
      ...agentStatus("waiting_you"),
      subagents: [line("t1", "researcher"), line("t2", null)],
    });
  });
  const lines = [...tree().querySelectorAll(".subagent-line")].map((l) => [
    l.querySelector(".state-icon")?.getAttribute("aria-label"),
    l.querySelector(".subagent-type")?.textContent,
  ]);
  expect(lines).toEqual([
    ["idle", "researcher"],
    ["idle", "general-purpose"],
  ]);
});

test("an agent's background commands are quiet lines after its subagents until they leave", () => {
  render(<App />);
  const [main] = shop.worktrees;
  const now = Date.now();
  const sub = {
    id: "a1",
    agent_type: "Explore",
    teammate_name: null,
    state: "working",
    worktree: null,
    activity: null,
    since_ms: 0,
  } as const;
  const command = (id: string, fields: Partial<BackgroundCommand> = {}): BackgroundCommand => ({
    id,
    kind: "shell",
    command: `${id} --watch`,
    description: null,
    by: null,
    since_ms: now - 125_000,
    ...fields,
  });
  const state = (background?: BackgroundCommand[]) =>
    act(() =>
      apply({
        type: "agent_state",
        id: "s1",
        ...agentStatus("waiting_you"),
        subagents: [sub],
        ...(background ? { background } : {}),
      }),
    );
  act(() => {
    apply({ type: "projects", projects: [shop] });
    apply({
      type: "agent_detected",
      channel: 1,
      id: "s1",
      project: shop.id,
      worktree: main.id,
      cwd: main.path,
    });
  });
  const ended = (status: BackgroundStatus, exit: number | null, alert: BackgroundAlert) => ({
    status,
    exit,
    ms: now,
    alert,
  });
  state([
    command("dev", { description: "Start the dev server" }),
    command("tests", { by: "a1" }),
    command("gone", { by: "a9", command: "" }),
    command("mon", { kind: "monitor", command: "", description: null }),
    command("ok", { ended: ended("completed", 0, "quiet") }),
    command("stop", { ended: ended("stopped", null, "quiet") }),
    command("left", { ended: ended("unknown", null, "quiet") }),
    command("bad", { ended: ended("completed", 3, "failed") }),
    command("err", { ended: ended("failed", null, "failed") }),
  ]);
  const lines = () =>
    [...tree().querySelectorAll<HTMLElement>(".background-line")].map((l) => [
      l.querySelector(".subagent-type")?.textContent ?? null,
      l.querySelector(".subagent-activity")?.textContent,
      l.querySelector(".subagent-time")?.textContent,
      l.title,
      l.dataset.ended ?? null,
      l.hasAttribute("data-failed"),
    ]);
  expect(lines()).toEqual([
    [null, "Start the dev server", "2m", "dev --watch", null, false],
    ["Explore", "tests --watch", "2m", "tests --watch", null, false],
    ["subagent", "Background command", "2m", "", null, false],
    [null, "Monitor", "2m", "", null, false],
    // How it ended, for the style: only a stopped one is struck (34.1).
    [null, "ok --watch", "done", "ok --watch", "completed", false],
    [null, "stop --watch", "stopped", "stop --watch", "stopped", false],
    [null, "left --watch", "ended", "left --watch", "unknown", false],
    [null, "bad --watch", "exit 3", "bad --watch", "completed", true],
    [null, "err --watch", "failed", "err --watch", "failed", true],
  ]);
  // After the subagent's line, in the same list; nothing in it takes the focus.
  const all = [...tree().querySelectorAll(".subagent-line")];
  expect(all[0]?.classList.contains("background-line")).toBe(false);
  expect(all.slice(1).every((l) => l.classList.contains("background-line"))).toBe(true);
  expect(tree().querySelector(".background-line button, .background-line [tabindex]")).toBeNull();
  // Gone from the list, gone from the row; with no subagent either, no list at all.
  state([command("dev")]);
  expect(lines()).toHaveLength(1);
  state();
  expect(lines()).toEqual([]);
  act(() => apply({ type: "agent_state", id: "s1", ...agentStatus("idle"), subagents: [] }));
  expect(tree().querySelector(".tree-row.agent")?.parentElement?.querySelector("ul")).toBeNull();
  act(() =>
    apply({
      type: "agent_state",
      id: "s1",
      ...agentStatus("idle"),
      subagents: [],
      background: [command("solo")],
    }),
  );
  expect(lines().map((l) => l[1])).toEqual(["solo --watch"]);
});

test("a subagent's own worktree has no row; its path is the subagent line's tooltip", () => {
  render(<App />);
  const [main, , featCheckout] = shop.worktrees;
  const sub = (id: string, worktree: string | null) =>
    ({
      id,
      agent_type: "Explore",
      teammate_name: null,
      state: "working",
      worktree,
      activity: null,
      since_ms: 0,
    }) as const;
  // The worktrees the service says subagents own, where no agent or terminal of the human's is.
  const owned = (...worktrees: string[]) => apply({ type: "subagent_worktrees", worktrees });
  act(() => {
    apply({ type: "projects", projects: [shop] });
    useHive.setState({ tabs: [{ id: 1, cwd: main.path }], activeTab: null });
    const placed = { project: shop.id, worktree: main.id, cwd: main.path };
    apply({ type: "agent_detected", channel: 1, id: "s1", ...placed });
    const subagents = [sub("a1", featCheckout.id), sub("a2", null)];
    apply({ type: "agent_state", id: "s1", ...agentStatus("with_subagents"), subagents });
    owned(featCheckout.id);
  });
  const rows = () =>
    [...tree().querySelectorAll(".tree-row")].map((r) => [
      r.className,
      r.querySelector(".label")?.textContent,
    ]);
  expect(rows()).toEqual([
    ["tree-row project", "shop"],
    ["tree-row worktree", "main"],
    ["tree-row agent", "Claude"],
    ["tree-row worktree", "fix-login"],
  ]);
  const titles = [...tree().querySelectorAll<HTMLElement>(".subagent-line")].map((l) => l.title);
  expect(titles).toEqual([featCheckout.path, ""]);
  const checkout = () => screen.queryAllByRole("button", { name: "feat-checkout" });
  expect(checkout()).toHaveLength(0);
  // Once the service leaves it out (an agent or a terminal of the human's is there), it shows
  // as a normal worktree, at project level.
  act(() => owned());
  expect(checkout()).toHaveLength(1);
  expect(rows()).toContainEqual(["tree-row worktree", "feat-checkout"]);
  act(() => owned(featCheckout.id));
  expect(checkout()).toHaveLength(0);
  // A lost service takes them with it.
  act(() => apply({ type: "disconnected", reason: "gone", bundled: false }));
  expect(useHive.getState().subagentWorktrees).toEqual([]);
  expect(checkout()).toHaveLength(1);
});

test("a worktree's + opens a new chat there: a terminal running claude", async () => {
  const open = spyOn(transport, "openTerminal").mockResolvedValue(4);
  const write = spyOn(transport, "writeTerminal").mockResolvedValue();
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop, api] }));
  const [, fixLogin] = shop.worktrees;
  fireEvent.click(screen.getByRole("button", { name: "New chat in fix-login" }));
  await waitFor(() => expect(write).toHaveBeenCalledWith(4, "claude\r"));
  expect(open.mock.calls[0]?.[0]).toBe(fixLogin.path);
  expect(useHive.getState().selection).toBe(fixLogin.path);
  closeTerminal(4);
  open.mockRestore();
  write.mockRestore();
});

test("a worktree's status shows as badges explained by their tooltips", () => {
  render(<App />);
  const [main, login] = shop.worktrees;
  const one = {
    changes: 1,
    added: 3,
    removed: 0,
    ahead: 1,
    behind: 1,
    merged: false,
    last_commit_ms: 0,
  };
  const worktrees = [
    { ...main, status: null },
    { ...login, status: one },
  ];
  act(() => apply({ type: "projects", projects: [{ ...shop, worktrees }] }));
  const badges = (path: string) =>
    [...(tree().querySelector(`.tree-row.worktree[title="${path}"] .health`)?.children ?? [])].map(
      (b) => [b.textContent, b.getAttribute("title")],
    );
  // No status, no badges.
  expect(tree().querySelectorAll(".health")).toHaveLength(1);
  expect(badges(login.path)).toEqual([
    ["↑1", "1 commit not on the main worktree's branch"],
    ["↓1", "1 commit on the main worktree's branch not here"],
    // A side with no lines shows nothing, as a file's counts; the tooltip says both.
    ["+3", "1 changed file, +3 −0 lines"],
  ]);
  const counts = tree().querySelector(`.tree-row.worktree[title="${login.path}"] .health-lines`);
  expect([...(counts?.children ?? [])].map((c) => [c.className, c.textContent])).toEqual([
    ["count-added", "+3"],
    ["count-removed", ""],
  ]);
  act(() => apply({ type: "projects", projects: [shop, api] }));
  expect(badges(login.path)).toEqual([
    ["↑3", "3 commits not on the main worktree's branch"],
    ["↓1", "1 commit on the main worktree's branch not here"],
    ["+4−1", "2 changed files, +4 −1 lines"],
  ]);
  expect(badges(api.worktrees[1].path)).toEqual([
    ["↓2", "2 commits on the main worktree's branch not here"],
    // A binary file adds no lines.
    ["+24−49", "5 changed files, +24 −49 lines"],
    ["merged", "Every commit is on the main worktree's branch"],
  ]);
  // A clean main worktree shows none.
  expect(badges(shop.path)).toEqual([]);
  // The service sends a worktree's new status alone.
  const clean = { ...one, changes: 0, added: 0, removed: 0, ahead: 0, behind: 0, merged: true };
  act(() => apply({ type: "worktree_status", path: login.path, status: clean }));
  expect(badges(login.path)).toEqual([["merged", "Every commit is on the main worktree's branch"]]);
  // Only removed lines.
  const removed = { ...clean, changes: 1, removed: 2 };
  act(() => apply({ type: "worktree_status", path: login.path, status: removed }));
  expect(badges(login.path)).toEqual([
    ["−2", "1 changed file, +0 −2 lines"],
    ["merged", "Every commit is on the main worktree's branch"],
  ]);
  // Changes that add no lines (binary or empty files) do not look clean: their file count.
  const binary = { ...clean, changes: 2 };
  act(() => apply({ type: "worktree_status", path: login.path, status: binary }));
  expect(badges(login.path)).toEqual([
    ["●2", "2 changed files"],
    ["merged", "Every commit is on the main worktree's branch"],
  ]);
});

test("a hook event re-renders only its own agent's row, not other worktrees' rows", () => {
  render(<App />);
  const [main, fixLogin] = shop.worktrees;
  const at = (w: typeof main) => ({ project: shop.id, worktree: w.id, cwd: w.path });
  act(() => {
    apply({ type: "projects", projects: [shop, api] });
    apply({ type: "agent_detected", channel: 1, id: "s1", ...at(fixLogin) });
    apply({ type: "agent_detected", channel: 2, id: "s2", ...at(main) });
    apply({ type: "agent_detected", channel: 3, id: "s3", ...at(main) });
  });
  // Each worktree row draws one branch icon and each agent row one state cell per render.
  const branch = spyOn(icons, "BranchIcon");
  const state = spyOn(cells, "StateCell");
  try {
    act(() => apply({ type: "agent_state", id: "s1", ...agentStatus("working"), subagents: [] }));
    expect(branch).not.toHaveBeenCalled();
    expect(state).toHaveBeenCalledTimes(1);
    expect(state.mock.calls[0]?.[0]).toEqual({ state: "working", muted: false, arrive: false });
    // A status for one worktree re-renders that row only.
    const status = {
      changes: 1,
      added: 1,
      removed: 0,
      ahead: 0,
      behind: 0,
      merged: false,
      last_commit_ms: 1,
    };
    act(() => apply({ type: "worktree_status", path: api.worktrees[1].path, status }));
    expect(branch).toHaveBeenCalledTimes(1);
    expect(state).toHaveBeenCalledTimes(1);
  } finally {
    branch.mockRestore();
    state.mockRestore();
  }
});

test("a folder project shows its own agents and a new chat, but no worktrees or pull requests", async () => {
  const pulls = spyOn(transport, "listPulls").mockResolvedValue();
  const open = spyOn(transport, "openTerminal").mockResolvedValue(4);
  const write = spyOn(transport, "writeTerminal").mockResolvedValue();
  render(<App />);
  act(() => {
    useHive.setState({ connection: { status: "connected", version: "t", distro: null } });
    apply({ type: "projects", projects: [shop, MOCK_FOLDER] });
    const placed = { project: MOCK_FOLDER.id, worktree: MOCK_FOLDER.path, cwd: MOCK_FOLDER.path };
    apply({ type: "agent_detected", channel: 1, id: "s1", ...placed });
    apply({ type: "agent_state", id: "s1", ...agentStatus("working"), subagents: [] });
  });
  const rows = [...tree().querySelectorAll(".tree-row")].map((r) => [
    r.className,
    r.querySelector(".label")?.textContent,
  ]);
  expect(rows.slice(4)).toEqual([
    ["tree-row project group folder", "notes"],
    ["tree-row agent", "Claude"],
  ]);
  // Its own icon: neither a repository's nor a group's.
  const icon = screen.getByRole("button", { name: /^notes/ }).querySelector("svg");
  const repo = screen.getByRole("button", { name: /^shop/ }).querySelector("svg");
  expect(icon?.innerHTML).not.toBe(repo?.innerHTML);
  expect(pulls.mock.calls.map((c) => c[0])).toEqual([shop.id]);
  fireEvent.click(screen.getByRole("button", { name: "New chat in notes" }));
  await waitFor(() => expect(write).toHaveBeenCalledWith(4, "claude\r"));
  expect(open.mock.calls[0]?.[0]).toBe(MOCK_FOLDER.path);
  closeTerminal(4);
  for (const spy of [pulls, open, write]) spy.mockRestore();
});

test("a group shows its own agents, then its projects one level in; collapsed, the most urgent of all", async () => {
  const [group, backend, frontend] = MOCK_GROUP as [Project, Project, Project];
  const pulls = spyOn(transport, "listPulls").mockResolvedValue();
  const open = spyOn(transport, "openTerminal").mockResolvedValue(4);
  const write = spyOn(transport, "writeTerminal").mockResolvedValue();
  render(<App />);
  const env = {
    git_name: null,
    git_email: null,
    gh_account: null,
    claude_account: null,
  };
  const space = { id: "default", name: "Default", projects: [shop.id, group.id], env };
  act(() => {
    useHive.setState({ connection: { status: "connected", version: "t", distro: null } });
    apply({ type: "spaces", spaces: [{ ...space, groups: [group.id] }], current: "default" });
    apply({ type: "projects", projects: [shop, ...MOCK_GROUP, api] });
    const agent = (id: string, project: Project, state: AgentState) => {
      const placed = { project: project.id, worktree: project.path, cwd: project.path };
      apply({ type: "agent_detected", channel: 1, id, ...placed });
      apply({ type: "agent_state", id, ...agentStatus(state), subagents: [] });
    };
    agent("s1", group, "working");
    agent("s2", backend, "waiting_permission");
  });
  // Another space's project is not shown; a group's are, under it, after its own agents.
  const rows = [...tree().querySelectorAll(".tree-row")].map((r) => [
    r.className,
    r.closest("li")?.className ?? "",
    r.querySelector(".label")?.textContent,
  ]);
  expect(rows.slice(4)).toEqual([
    ["tree-row project group", "", "work"],
    ["tree-row agent", "", "Claude"],
    ["tree-row project", "in-group", "backend"],
    ["tree-row worktree", "", "main"],
    ["tree-row agent", "", "Claude"],
    ["tree-row project", "in-group", "frontend"],
    ["tree-row worktree", "", "main"],
  ]);
  // A group has no pull requests of its own.
  const asked = pulls.mock.calls.map((c) => c[0]);
  expect(asked).toEqual([shop.id, backend.id, frontend.id]);
  // Collapsed, it shows the most urgent state inside it, its projects' agents too.
  fireEvent.click(screen.getByRole("button", { name: "Collapse work" }));
  const row = screen.getByRole("button", { name: /^work/ });
  expect(row.querySelector(".state-icon")?.getAttribute("data-state")).toBe("waiting_permission");
  expect(screen.queryByRole("button", { name: "backend" })).toBeNull();
  // Its "+" opens a new chat in its folder.
  fireEvent.click(screen.getByRole("button", { name: "New chat in work" }));
  await waitFor(() => expect(write).toHaveBeenCalledWith(4, "claude\r"));
  expect(open.mock.calls[0]?.[0]).toBe(group.path);
  closeTerminal(4);
  for (const spy of [pulls, open, write]) spy.mockRestore();
});

test("a shared service's terminals show under their worktree, tagged with their opener, to watch", async () => {
  const [first] = MOCK_SHARED_TERMINALS;
  if (!shop || !first) throw new Error("no fixture");
  const main = shop.worktrees[0]?.path as string;
  const watch = spyOn(transport, "watchTerminal").mockResolvedValue(42);
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop] }));
  act(() => apply({ type: "terminals", terminals: [{ ...first, worktree: main }] }));
  const row = within(tree()).getByRole("button", { name: `Terminal ${first.id} alice` });
  expect(row.title).toBe(`Watch terminal ${first.id}, opened by alice, read-only`);
  fireEvent.click(row);
  await waitFor(() => expect(watch).toHaveBeenCalled());
  expect(watch.mock.calls[0]?.slice(0, 2)).toEqual([first.id, first.cwd]);
  watch.mockRestore();
  // Only a worktree's own.
  expect(sharedIn(MOCK_SHARED_TERMINALS.slice(), main)).toEqual([]);
  closeTerminal(42);
});

test("an agent's cell arrives once on each of the service's calls, and only then (33.23)", () => {
  render(<App />);
  const [main, fixLogin] = shop.worktrees;
  const at = (w: typeof main) => ({ project: shop.id, worktree: w.id, cwd: w.path });
  const send = (id: string, ...status: Parameters<typeof agentStatus>) =>
    act(() => apply({ type: "agent_state", id, ...agentStatus(...status), subagents: [] }));
  act(() => {
    apply({ type: "projects", projects: [shop] });
    apply({ type: "agent_detected", channel: 1, id: "s1", ...at(fixLogin) });
    apply({ type: "agent_detected", channel: 2, id: "s2", ...at(fixLogin) });
  });
  const cell = (id: string) =>
    [...tree().querySelectorAll(".tree-row.agent")][id === "s1" ? 0 : 1]?.querySelector(
      ".state-icon",
    ) as HTMLElement;
  // A first state, with no alert, is drawn still.
  send("s1", "working");
  send("s2", "waiting_you");
  expect(cell("s1").dataset.arrive).toBeUndefined();
  expect(cell("s2").dataset.arrive).toBeUndefined();
  // The service's call: the cell is a new one, marked to arrive.
  const before = cell("s1");
  send("s1", "waiting_permission", null, 0, "action");
  expect(cell("s1").dataset.arrive).toBe("true");
  expect(cell("s1")).not.toBe(before);
  // Another agent's call moves nothing here; a later message without an alert keeps the cell.
  const arrived = cell("s1");
  send("s2", "error", null, 0, "action");
  expect(cell("s1")).toBe(arrived);
  expect(cell("s2").dataset.arrive).toBe("true");
  send("s1", "waiting_permission", "Bash");
  expect(cell("s1")).toBe(arrived);
  // From one pending state to another, a new call: it arrives again.
  send("s1", "error", null, 0, "action");
  expect(cell("s1")).not.toBe(arrived);
  expect(cell("s1").dataset.arrive).toBe("true");
  // A change away from the user (answered) and an interrupt carry no alert: at once.
  const last = cell("s1");
  send("s1", "working");
  expect(cell("s1")).toBe(last);
  send("s1", "waiting_you");
  expect(cell("s1")).toBe(last);
  expect(useHive.getState().agentCalls).toEqual({ s1: 3, s2: 2 });
  expect(useHive.getState().callSeq).toBe(3);
  // Collapsed and opened again, the rows mount anew: nothing arrives.
  fireEvent.click(screen.getByRole("button", { name: "Collapse fix-login" }));
  fireEvent.click(screen.getByRole("button", { name: "Expand fix-login" }));
  expect(cell("s1").dataset.arrive).toBeUndefined();
  expect(cell("s2").dataset.arrive).toBeUndefined();
  // An agent that leaves takes its calls with it.
  act(() => apply({ type: "agent_removed", id: "s2", channel: 2 }));
  expect(useHive.getState().agentCalls).toEqual({ s1: 3 });
});

test("a collapsed node's cell arrives only when a call changes what it shows (33.23)", () => {
  render(<App />);
  const [main, fixLogin] = shop.worktrees;
  const at = (w: typeof main) => ({ project: shop.id, worktree: w.id, cwd: w.path });
  const send = (id: string, ...status: Parameters<typeof agentStatus>) =>
    act(() => apply({ type: "agent_state", id, ...agentStatus(...status), subagents: [] }));
  act(() => {
    apply({ type: "projects", projects: [shop] });
    apply({ type: "agent_detected", channel: 1, id: "s1", ...at(fixLogin) });
    apply({ type: "agent_detected", channel: 2, id: "s2", ...at(fixLogin) });
  });
  send("s1", "waiting_permission", null, 0, "action");
  send("s2", "working");
  fireEvent.click(screen.getByRole("button", { name: "Collapse fix-login" }));
  const rollup = () =>
    screen
      .getByRole("button", { name: /^fix-login/ })
      .closest(".tree-row")
      ?.querySelector(".state-icon") as HTMLElement;
  // Collapsing draws it still, though its agent's call was the last.
  expect(rollup().dataset.state).toBe("waiting_permission");
  expect(rollup().dataset.arrive).toBeUndefined();
  // A call behind the one it shows (less urgent) moves nothing.
  const still = rollup();
  send("s2", "waiting_you", null, 0, "finished");
  expect(rollup()).toBe(still);
  expect(rollup().dataset.state).toBe("waiting_permission");
  // The agent it shows is answered: the other one shows now, with no new call, at once.
  send("s1", "working");
  expect(rollup().dataset.state).toBe("waiting_you");
  expect(rollup()).toBe(still);
  expect(rollup().dataset.arrive).toBeUndefined();
  // A call that makes it show another state: it arrives.
  send("s1", "error", null, 0, "action");
  expect(rollup().dataset.state).toBe("error");
  expect(rollup().dataset.arrive).toBe("true");
});

test("a row keeps its new chat button shown while the focus goes to it, and lets it go (34.1)", () => {
  render(<App />);
  act(() => apply({ type: "projects", projects: MOCK_REPOS }));
  const plus = screen.getByRole("button", { name: "New chat in fix-login" });
  const row = plus.closest(".tree-row") as HTMLElement;
  const main = row.querySelector(".row-main") as HTMLElement;
  fireEvent.focusOut(main, { relatedTarget: plus });
  expect(row.hasAttribute("data-plus")).toBe(true);
  fireEvent.focusOut(plus, { relatedTarget: document.body });
  expect(row.hasAttribute("data-plus")).toBe(false);
  // Another row's button is not this row's.
  const other = screen.getAllByRole("button", { name: "New chat in main" })[0];
  fireEvent.focusOut(main, { relatedTarget: other });
  expect(row.hasAttribute("data-plus")).toBe(false);
  fireEvent.focusOut(main, { relatedTarget: null });
  expect(row.hasAttribute("data-plus")).toBe(false);
});

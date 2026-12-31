import { afterEach, beforeAll, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Profiler } from "react";
import { asMac } from "../../test/mac";
import { pluginInfo } from "../../test/plugins";
import { detachAfterAll } from "../../test/transport";
import { App } from "../App";
import type { ChangedFile, CodeSymbol, Project } from "../protocol";
import { apply } from "../reduce";
import { COMMANDS } from "../shortcuts";
import {
  codeKey,
  DEFAULT_SETTINGS,
  initialState,
  NO_SCRIPTS,
  openModal,
  select,
  useHive,
} from "../store";
import { closeTerminal } from "../terminals";
import { transport } from "../transport";
import { agentStatus, MOCK_FOLDER, MOCK_GROUP, MOCK_NOISE, MOCK_REPOS } from "../transport/mock";
import { mockThemes } from "../transport/mockThemes";
import { keepCodeSync } from "../viewer/codeSync";
import { createViewer } from "../viewer/editor";
import { trackView } from "../viewer/lineAuthor";
import {
  FILE_LIMIT,
  fuzzy,
  Palette,
  type PaletteItem,
  paletteCommands,
  rank,
  themeItems,
} from "./Palette";

detachAfterAll();

beforeAll(async () => {
  await transport.connect(apply);
  await new Promise((resolve) => setTimeout(resolve, 0));
});

afterEach(() => {
  for (const tab of useHive.getState().tabs) closeTerminal(tab.id);
  cleanup();
  useHive.setState(initialState, true);
});

const [shop, api] = MOCK_REPOS;
const fixLogin = shop.worktrees[1];

function open() {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop, api] }));
  act(() => openModal("palette"));
  return screen.getByRole("dialog", { name: "Command palette" }) as HTMLDialogElement;
}

const field = () => screen.getByRole("combobox", { name: /Search commands/ });
const type = (value: string) => fireEvent.change(field(), { target: { value } });
const key = (key: string) => fireEvent.keyDown(field(), { key });
/** Each group's name and its rows' labels. */
const groups = () =>
  [...document.querySelectorAll(".palette [role=group]")].map((g) => [
    g.querySelector(".picker-heading")?.textContent,
    [...g.querySelectorAll(".picker-name")].map((n) => n.textContent),
  ]);
const picked = () => document.querySelector('.picker-row[aria-selected="true"] .picker-name');

test("fuzzy matches a subsequence in any case, favouring runs and word starts", () => {
  expect(fuzzy("", "anything")).toBe(0);
  expect(fuzzy("xyz", "settings")).toBeNull();
  expect(fuzzy("OS", "Open settings")).not.toBeNull();
  // Consecutive letters beat scattered ones; a word start beats the middle of a word.
  expect(fuzzy("set", "Open settings") as number).toBeGreaterThan(
    fuzzy("set", "some extra tail") as number,
  );
  expect(fuzzy("s", "a/src") as number).toBeGreaterThan(fuzzy("s", "abs") as number);
  const item = (label: string, detail?: string): PaletteItem => ({ label, detail, run() {} });
  const ranked = rank([item("some extra tail"), item("x"), item("Open", "settings")], "set");
  expect(ranked.map((i) => i.label)).toEqual(["Open", "some extra tail"]);
});

test("Search in files opens the Files view on its contents search, the keyboard in it (39.14)", async () => {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop, api] }));
  const search = () =>
    paletteCommands(useHive.getState()).find((c) => c.label === "Search in files");
  // No place shown: no files to search.
  expect(search()).toBeUndefined();
  act(() => select(fixLogin.id));
  expect(search()?.keys).toBeUndefined();
  act(() => search()?.run());
  const field = screen.getByRole("searchbox", { name: "Find files" }) as HTMLInputElement;
  expect(screen.getByRole("button", { name: "Contents" }).getAttribute("aria-pressed")).toBe(
    "true",
  );
  await waitFor(() => expect(document.activeElement).toBe(field));
  // Run again over another view, or over a search by name: what was typed is selected.
  fireEvent.change(field, { target: { value: "token" } });
  fireEvent.click(screen.getByRole("button", { name: "Names" }));
  act(() => search()?.run());
  expect(screen.getByRole("button", { name: "Contents" }).getAttribute("aria-pressed")).toBe(
    "true",
  );
  await waitFor(() => expect([field.selectionStart, field.selectionEnd]).toEqual([0, 5]));
  expect(useHive.getState().searchAsked).toBe(false);
});

test("lists every command with its keys but itself, then agents and worktrees", () => {
  const dialog = open();
  expect(dialog.open).toBe(true);
  const [commands, places] = groups();
  expect(commands).toEqual([
    "Commands",
    [
      // No Markdown file shown: its toggle (11.2) is not offered.
      // Nor macOS' own commands, off macOS.
      // No tab shown: nothing to pin (29.2); none closed: none to reopen (36.20).
      // No place selected yet, nor files to search (39.14).
      // No agent shown nor in a place: none of the places' (36.16).
      ...COMMANDS.filter(
        (c) =>
          !["palette", "next-unseen-file", "search-files", "pin-tab", "undo-close"].includes(
            c.id,
          ) && c.context === "any",
      )
        .filter((c) => !c.id.includes("-place-"))
        .map((c) => c.label),
      "Remove merged worktrees…",
      "Archived worktrees…",
      "Remove project…",
      // One per view of the rail (25.3), with no shortcut.
      "Show Files",
      "Show Diff",
      "Show Comments",
      "Show Scripts",
      "Show References",
      "Show PRs",
      "Show Actions",
      "Show Sessions",
      // Themes (30.5): no theme of yours shown, nothing to edit.
      "Usage history…",
      "Theme: Select…",
      "Theme: Open folder",
      "Plugins: Check for updates",
    ],
  ]);
  expect(places).toEqual([
    "Agents and worktrees",
    ["main", "fix-login", "feat-checkout", "main", "refactor-auth"],
  ]);
  expect(document.querySelector(".picker-row kbd")?.textContent).toBe("Ctrl+,");
  expect(picked()?.textContent).toBe("Open settings");
  expect(dialog.querySelector("footer")?.textContent).toBe("↑↓navigateEnterrunEscclose");
  cleanup();
  asMac();
  expect(open().querySelector("footer")?.textContent).toBe("↑↓navigate↩runescclose");
});

test("filters as typed, arrows move across groups, Enter runs the row", () => {
  open();
  type("refac");
  expect(groups()).toEqual([["Agents and worktrees", ["refactor-auth"]]]);
  type("settings");
  expect(picked()?.textContent).toBe("Open settings");
  key("ArrowUp");
  expect(picked()?.textContent).toBe("Open settings");
  key("ArrowDown");
  key("ArrowDown");
  key("ArrowDown");
  const rows = document.querySelectorAll(".picker-row").length;
  expect(picked()).toBe(document.querySelectorAll(".picker-row .picker-name")[rows - 1] ?? null);
  key("Tab");
  type("open settings");
  key("Enter");
  expect(useHive.getState().modal).toBe("settings");
});

test("an Enter that ends a composition (a dead key, an IME) runs nothing (17.14)", () => {
  open();
  type("open settings");
  fireEvent.keyDown(field(), { key: "Enter", isComposing: true });
  // WebKit: the Enter after `compositionend`, marked only by keyCode 229.
  fireEvent.keyDown(field(), { key: "Enter", keyCode: 229 });
  expect(useHive.getState().modal).toBe("palette");
  key("Enter");
  expect(useHive.getState().modal).toBe("settings");
});

test("says so when nothing matches; Enter then does nothing", () => {
  open();
  type("zzzqqq");
  expect(screen.getByText("No matches")).toBeDefined();
  key("Enter");
  expect(useHive.getState().modal).toBe("palette");
});

test("the mouse picks and runs a row; a click outside closes", () => {
  const dialog = open();
  // At rest where the list opened, the pointer picks nothing (36.16); it does as it moves.
  const second = dialog.querySelectorAll(".picker-row")[1] as Element;
  fireEvent.mouseEnter(second);
  expect(second.getAttribute("aria-selected")).toBe("false");
  fireEvent.mouseMove(second);
  expect(second.getAttribute("aria-selected")).toBe("true");
  type("remove merged");
  const row = screen.getByRole("option", { name: /Remove merged worktrees…/ });
  fireEvent.click(row);
  expect(useHive.getState()).toMatchObject({ modal: "remove-merged", modalProject: shop.id });
  act(() => openModal("palette"));
  fireEvent.click(screen.getByRole("dialog", { name: "Command palette" }));
  expect(useHive.getState().modal).toBeNull();
  expect(dialog.isConnected).toBe(false);
});

test("a linked worktree is archived from the palette, not the main one nor a review (38.13)", () => {
  spyOn(transport, "planArchive").mockResolvedValue();
  render(<App />);
  const [main, login] = shop.worktrees;
  const review = { ...login, id: "/review", path: "/review", review_of: main.path };
  act(() => apply({ type: "projects", projects: [{ ...shop, worktrees: [main, login, review] }] }));
  const command = (selection: string) => {
    act(() => useHive.setState({ selection }));
    return paletteCommands(useHive.getState()).find((c) => c.label === "Archive worktree…");
  };
  expect([command(main.id), command(review.id)]).toEqual([undefined, undefined]);
  const archive = command(login.id);
  expect(archive?.detail).toBe(login.name);
  act(() => archive?.run());
  expect(useHive.getState().archiving.asked?.path).toBe(login.path);
  mock.restore();
});

test("removing the current project from the palette asks first", () => {
  open();
  type("remove project");
  key("Enter");
  const asked = screen.getByRole("dialog", { name: "Remove project?" });
  expect(asked.textContent).toContain(`Remove ${shop.name} from Hive?`);
});

test("a folder project is removed from the palette as a project, with no worktrees", () => {
  render(<App />);
  act(() => apply({ type: "projects", projects: [MOCK_FOLDER] }));
  act(() => useHive.setState({ selection: MOCK_FOLDER.id }));
  const labels = paletteCommands(useHive.getState()).map((c) => c.label);
  expect(labels).toContain("Remove project…");
  expect(labels).not.toContain("Remove group…");
  expect(labels).not.toContain("Remove merged worktrees…");
  expect(labels).not.toContain("Turn history…");
  // Only the two views a folder has (25.3).
  expect(labels.filter((l) => /^Show \w+$/.test(l))).toEqual(["Show Files", "Show Sessions"]);
});

test("a view's palette command opens the panel on it, with no shortcut (25.3)", async () => {
  render(<App />);
  act(() => useHive.setState({ rightPanel: null, panelView: "files" }));
  const diff = paletteCommands(useHive.getState()).find((c) => c.label === "Show Diff");
  expect(diff?.keys).toBeUndefined();
  act(() => diff?.run());
  expect(useHive.getState().rightPanel).toBe("files");
  expect(useHive.getState().panelView).toBe("changes");
  // And takes the keyboard there (38.15).
  const icon = screen.getByRole("tab", { name: "Diff" });
  await waitFor(() => expect(document.activeElement).toBe(icon));
});

test("a plugin in use lists its commands after the app's, with the chord the user gave (31.2d)", () => {
  const run = spyOn(transport, "runPluginCommand");
  const restart = { id: "restart", label: "Restart container" };
  const plugins = [
    pluginInfo("docker", "Docker", [restart, { id: "logs", label: "Show logs" }]),
    pluginInfo("off", "Off", [restart], { enabled: false }),
  ];
  open();
  act(() => apply({ type: "plugins", plugins }));
  act(() =>
    useHive.setState((s) => ({ settings: { ...s.settings, keymap: { "docker.logs": "F9" } } })),
  );
  type("docker");
  expect(groups()).toEqual([["Commands", ["Docker: Restart container", "Docker: Show logs"]]]);
  const logs = paletteCommands(useHive.getState()).find((c) => c.label === "Docker: Show logs");
  expect(logs?.keys).toBe("F9");
  // A plugin switched off adds none.
  const labels = paletteCommands(useHive.getState()).map((c) => c.label);
  expect(labels.filter((l) => l.endsWith("Restart container"))).toEqual([
    "Docker: Restart container",
  ]);
  // The service runs it (31.2f), with no worktree selected here.
  key("Enter");
  expect(run).toHaveBeenCalledWith("docker", "restart", null, null);
  run.mockRestore();
});

test("the toggle's palette command says it shows or hides the view (26.12)", () => {
  render(<App />);
  const toggle = paletteCommands(useHive.getState()).find(
    (c) => c.label === "Show or hide the side panel's view",
  );
  act(() => toggle?.run());
  expect(useHive.getState().rightPanel).toBeNull();
  expect(screen.getByRole("tablist", { name: "Panel" })).toBeDefined();
  act(() => toggle?.run());
  expect(useHive.getState().rightPanel).toBe("files");
});

test("a group can be removed from the palette, not its projects; their worktrees open it", () => {
  const [group, backend] = MOCK_GROUP as [Project, Project];
  render(<App />);
  act(() => apply({ type: "projects", projects: MOCK_GROUP }));
  const labels = () => paletteCommands(useHive.getState()).map((c) => c.label);
  act(() => useHive.setState({ selection: group.id }));
  expect(labels()).toContain("Remove group…");
  expect(labels()).not.toContain("Remove merged worktrees…");
  act(() => useHive.setState({ selection: backend.id }));
  expect(labels()).toContain("Remove merged worktrees…");
  expect(labels().filter((l) => l.startsWith("Remove ") && !l.includes("merged"))).toEqual([]);
  act(() => useHive.setState({ selection: null, collapsed: { [group.id]: true } }));
  act(() => openModal("palette"));
  type("backend");
  key("Enter");
  expect(useHive.getState().collapsed).toMatchObject({ [group.id]: false, [backend.id]: false });
  expect(useHive.getState().selection).toBe(backend.worktrees[0]?.id);
});

test("Enter on a worktree selects it and expands its project", () => {
  open();
  act(() => useHive.setState({ collapsed: { [shop.id]: true } }));
  type("fix-login");
  key("Enter");
  expect(useHive.getState()).toMatchObject({
    modal: null,
    selection: fixLogin.id,
    collapsed: { [shop.id]: false },
  });
});

test("the selected worktree's run scripts are commands that type them into a new terminal", async () => {
  const terminal = spyOn(transport, "openTerminal").mockResolvedValue(8);
  const write = spyOn(transport, "writeTerminal").mockResolvedValue();
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.projects[shop.id] = {
    scripts: { ...NO_SCRIPTS, run: [{ name: "dev", command: "bun dev" }] },
  };
  act(() => apply({ type: "settings", settings }));
  open();
  expect(screen.queryByRole("option", { name: /^Run dev/ })).toBeNull();
  act(() => useHive.setState({ selection: fixLogin.id }));
  act(() => openModal("palette"));
  type("run dev");
  expect(picked()?.textContent).toBe("Run dev");
  key("Enter");
  expect(terminal.mock.calls[0]?.[0]).toBe(fixLogin.path);
  await waitFor(() => expect(write).toHaveBeenCalledWith(8, "bun dev\r"));
  terminal.mockRestore();
  write.mockRestore();
});

test("the palette asks for the shown worktree's scripts, the repository's too (23.4)", () => {
  const list = spyOn(transport, "listScripts").mockResolvedValue();
  act(() => useHive.setState({ selection: fixLogin.id }));
  open();
  expect(list).toHaveBeenCalledWith(fixLogin.path);
  const scripts = [{ name: "up", command: "task up", source: "taskfile" as const }];
  act(() => apply({ type: "scripts", path: fixLogin.path, scripts, problems: [], port: null }));
  type("run up");
  expect(picked()?.textContent).toBe("Run up");
  list.mockRestore();
});

test("the palette renders only when what it shows changes; a row runs as the store is now (19.17)", async () => {
  const terminal = spyOn(transport, "openTerminal").mockResolvedValue(8);
  const write = spyOn(transport, "writeTerminal").mockResolvedValue();
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.projects[shop.id] = {
    scripts: { ...NO_SCRIPTS, run: [{ name: "dev", command: "bun dev" }] },
  };
  act(() => {
    apply({ type: "projects", projects: [shop, api] });
    apply({ type: "settings", settings });
    useHive.setState({ selection: fixLogin.id });
  });
  let commits = 0;
  render(
    <Profiler id="palette" onRender={() => commits++}>
      <Palette />
    </Profiler>,
  );
  type("run dev");
  commits = 0;
  // A store update the palette does not show: no render.
  act(() => useHive.setState({ splitPercent: 40 }));
  expect(commits).toBe(0);
  // One it shows (the row's worktree, renamed): a render.
  const worktrees = shop.worktrees.map((w) => (w === fixLogin ? { ...w, name: "fix-auth" } : w));
  act(() => apply({ type: "projects", projects: [{ ...shop, worktrees }, api] }));
  expect([commits, document.querySelector(".picker-path")?.textContent]).toEqual([1, "fix-auth"]);
  // The script's command is not shown: still no render, but Enter types the new one.
  const changed = structuredClone(settings);
  changed.projects[shop.id] = {
    scripts: { ...NO_SCRIPTS, run: [{ name: "dev", command: "bun run dev" }] },
  };
  act(() => apply({ type: "settings", settings: changed }));
  expect([commits, picked()?.textContent]).toEqual([1, "Run dev"]);
  key("Enter");
  await waitFor(() => expect(write).toHaveBeenCalledWith(8, "bun run dev\r"));
  terminal.mockRestore();
  write.mockRestore();
});

test("worktrees are the current space's only", () => {
  const env = {
    git_name: null,
    git_email: null,
    gh_account: null,
    claude_account: null,
  };
  open();
  act(() =>
    apply({
      type: "spaces",
      spaces: [
        { id: "default", name: "Default", projects: [shop.id], env },
        { id: "space-1", name: "Work", projects: [api.id], env },
      ],
      current: "space-1",
    }),
  );
  expect(groups()[1]).toEqual(["Agents and worktrees", ["main", "refactor-auth"]]);
});

test("agents show their name, state and worktree; Enter goes to the agent", () => {
  open();
  act(() => {
    useHive.setState({ tabs: [{ id: 7, cwd: fixLogin.path }], collapsed: { [shop.id]: true } });
    apply({
      type: "agent_detected",
      channel: 7,
      id: "s1",
      project: shop.id,
      worktree: fixLogin.id,
      cwd: fixLogin.path,
    });
    apply({
      type: "agent_detected",
      channel: 8,
      id: "s2",
      project: null,
      worktree: null,
      cwd: "/elsewhere",
    });
    apply({ type: "agent_title", channel: 7, id: "s1", title: "Fix the login" });
    apply({ type: "agent_state", id: "s1", ...agentStatus("waiting_you"), subagents: [] });
  });
  const details = [...document.querySelectorAll(".palette [role=group]")][1]?.querySelectorAll(
    ".picker-path",
  );
  expect(details?.[0]?.textContent).toBe("waiting for you · fix-login");
  expect(details?.[1]?.textContent).toBe("/elsewhere");
  type("fix the");
  key("Enter");
  expect(useHive.getState()).toMatchObject({
    modal: null,
    selection: "s1",
    activeTab: 7,
    collapsed: { [shop.id]: false, [`worktree:${fixLogin.id}`]: false },
  });
});

test("the turn history of the shown worktree opens, without a shortcut (37.13)", () => {
  open();
  act(() => useHive.setState({ selection: fixLogin.id }));
  const command = paletteCommands(useHive.getState()).find((c) => c.label === "Turn history…");
  expect([command?.detail, command?.keys]).toEqual([fixLogin.name, undefined]);
  act(() => command?.run());
  const { modal, modalWorktree } = useHive.getState();
  expect([modal, modalWorktree]).toEqual(["turn-history", fixLogin.path]);
});

test("pointing at an element is offered where there is a preview, and opens it (38.14)", () => {
  open();
  act(() => useHive.setState({ selection: fixLogin.id, rightPanel: null }));
  const port = (port: number | null) =>
    act(() => apply({ type: "scripts", path: fixLogin.path, scripts: [], problems: [], port }));
  const label = "Point at an element in the preview";
  const command = () => paletteCommands(useHive.getState()).find((c) => c.label === label);
  port(20_010);
  act(() => apply({ type: "element_picker", ready: true }));
  const offered = command();
  expect([offered?.detail, offered?.keys]).toEqual([fixLogin.name, undefined]);
  // No ports, another machine's, a macOS too old, and no macOS at all.
  port(null);
  expect(command()).toBeUndefined();
  port(20_010);
  act(() => useHive.setState({ host: "gpu-box" }));
  expect(command()).toBeUndefined();
  act(() => useHive.setState({ host: null, elementPicker: false }));
  expect(command()).toBeUndefined();
  act(() => useHive.setState({ elementPicker: null }));
  expect(command()).toBeUndefined();
  act(() => offered?.run());
  const { rightPanel, panelView, pointAsked } = useHive.getState();
  expect([rightPanel, panelView, pointAsked]).toEqual(["files", "scripts", null]);
  expect(screen.getByRole("button", { name: "Point at an element of the page" })).toBeTruthy();
});

test("Paste open comments into agent shows once the shown worktree has some and an agent", () => {
  open();
  const comment = {
    id: 1,
    file: "a.ts",
    from: 1,
    to: 1,
    body: "why?",
    code: ["a"],
    before: [],
    after: [],
    author: "you",
    ms: 0,
    resolved: false,
    outdated: false,
  };
  act(() =>
    useHive.setState({
      selection: fixLogin.id,
      tabs: [{ id: 3, cwd: fixLogin.path }],
      activeTab: 3,
      comments: { [fixLogin.path]: [{ ...comment, resolved: true }] },
    }),
  );
  type("paste open comments");
  expect(screen.queryByRole("option", { name: /^Paste open comments into agent/ })).toBeNull();
  // Open comments, but only a plain terminal: still nothing to send them to.
  act(() => useHive.setState({ comments: { [fixLogin.path]: [comment] } }));
  type("paste open comment");
  expect(screen.queryByRole("option", { name: /^Paste open comments into agent/ })).toBeNull();
  const agent = { id: "a", terminal: 3, project: shop.id, worktree: fixLogin.id, cwd: null };
  act(() => useHive.setState({ agents: { a: agent } }));
  type("paste open comments");
  fireEvent.click(screen.getByRole("option", { name: /^Paste open comments into agent/ }));
  expect(useHive.getState().modal).toBeNull();
});

test("files: the selected worktree's lines holding the text, once typing pauses", async () => {
  const search = spyOn(transport, "searchFiles").mockImplementation(async () => {});
  open();
  act(() => useHive.setState({ selection: fixLogin.id }));
  type("tok");
  type("token");
  expect(screen.getByText("Searching files…")).toBeDefined();
  await waitFor(() => expect(search).toHaveBeenCalledTimes(1));
  expect(search).toHaveBeenCalledWith(fixLogin.path, "token");
  const matches = [
    { path: "src/auth/session.ts", line: 3, text: "  a token  " },
    { path: "docs/notes.md", line: 9, text: "token" },
    ...Array.from({ length: FILE_LIMIT }, (_, i) => ({ path: `f${i}`, line: 1, text: "token" })),
  ];
  act(() => {
    const none = { base: "head", branch: null, base_error: null } as const;
    apply({
      type: "changes",
      path: fixLogin.path,
      ...none,
      files: [],
      added: 0,
      removed: 0,
      error: null,
    });
    apply({
      type: "search_results",
      worktree: fixLogin.path,
      query: "token",
      matches,
      truncated: false,
      error: null,
    });
  });
  const files = groups().find(([name]) => name === "Files")?.[1] as string[];
  expect(files).toHaveLength(FILE_LIMIT);
  expect(files[0]).toBe("src/auth/session.ts:3");
  expect(screen.getByText("a token")).toBeDefined();
  key("Enter");
  expect(useHive.getState()).toMatchObject({
    modal: null,
    openFile: { worktree: fixLogin.path, path: "src/auth/session.ts" },
    // Editable text, as the Files panel opens it.
    editing: true,
    gotoLine: { line: 3 },
  });
  search.mockRestore();
});

test("Who wrote this line? asks about the cursor's line of the editor shown (27.5)", () => {
  const file = { worktree: fixLogin.path, path: "a.ts" };
  const label = "Who wrote this line?";
  const find = () => paletteCommands(useHive.getState()).find((c) => c.label === label);
  useHive.setState({ openFile: file, fileShown: true });
  // No editor of it yet.
  expect(find()).toBeUndefined();
  const viewer = createViewer(document.body, "a.ts");
  viewer.show({ content: "a\nb\n", original: null });
  const untrack = trackView(file, viewer.view);
  viewer.view.dispatch({ selection: { anchor: 2 } });
  // A terminal shown over it: nothing to ask about.
  useHive.setState({ fileShown: false });
  expect(find()).toBeUndefined();
  useHive.setState({ fileShown: true });
  const item = find() as PaletteItem;
  expect(item.detail).toBe("a.ts:2");
  // No shortcut (Q8).
  expect(item.keys).toBeUndefined();
  const sent = spyOn(transport, "whoWrote").mockResolvedValue();
  item.run();
  expect(sent).toHaveBeenCalledWith(fixLogin.path, "a.ts", 2, "worktree", "head");
  sent.mockRestore();
  untrack();
  viewer.destroy();
});

test("each group of the reading order with an unseen file is marked at once (37.14)", () => {
  const marked = spyOn(transport, "markSeen").mockResolvedValue();
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop, api] }));
  act(() => useHive.setState({ selection: fixLogin.id }));
  const labels = () =>
    paletteCommands(useHive.getState()).filter((c) => c.label.startsWith("Mark the group"));
  const next = () =>
    paletteCommands(useHive.getState()).find((c) => c.label === "Next unseen file");
  expect(labels()).toEqual([]);
  expect(next()).toBeUndefined();
  const seen = { ...(MOCK_NOISE[0] as ChangedFile), seen: "seen" as const };
  const listed = { base: "branch", branch: "main", base_error: null, error: null } as const;
  const files = [seen, ...MOCK_NOISE.slice(1)];
  const totals = { added: 0, removed: 0 };
  act(() => apply({ type: "changes", path: fixLogin.path, ...listed, ...totals, files }));
  expect(labels().map((c) => [c.label, c.detail])).toEqual([
    ["Mark the group as seen: Code", "fix-login"],
    ["Mark the group as seen: Tests", "fix-login"],
    ["Mark the group as seen: Docs and settings", "fix-login"],
    ["Mark the group as seen: Generated", "fix-login"],
    ["Mark the group as seen: Renamed only", "fix-login"],
  ]);
  labels()[3]?.run();
  expect(marked.mock.calls).toEqual([[fixLogin.path, "branch", ["src/api/client.ts"], true]]);
  // Seen whole, it is unmarked the same way.
  const lockSeen = files.filter((f) => f.class !== "generated" || f === seen);
  act(() => apply({ type: "changes", path: fixLogin.path, ...listed, ...totals, files: lockSeen }));
  expect(labels()[3]?.label).toBe("Mark the group as not seen: Generated");
  labels()[3]?.run();
  expect(marked).toHaveBeenLastCalledWith(fixLogin.path, "branch", [seen.path], false);
  // No default keys; Settings → Keyboard binds some.
  expect(next()?.keys).toBeUndefined();
  act(() => next()?.run());
  expect(useHive.getState().openFile?.path).toBe("src/checkout/CheckoutSummary.tsx");
  // By path there are no groups.
  act(() => useHive.setState({ fileOrder: "path" }));
  expect(labels()).toEqual([]);
  expect(next()).toBeDefined();
  marked.mockRestore();
});

test("Mark all as seen marks the shown worktree's changed files while one is unseen (27.1)", () => {
  const marked = spyOn(transport, "markSeen").mockResolvedValue();
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop, api] }));
  act(() => useHive.setState({ selection: fixLogin.id }));
  const command = () =>
    paletteCommands(useHive.getState()).find((c) => c.label === "Mark all as seen");
  const file = (path: string, seen?: "seen" | "changed") => ({
    path,
    status: "modified" as const,
    old_path: null,
    added: 1,
    removed: 0,
    staged: null,
    ...(seen ? { seen } : {}),
  });
  const listed = (files: ReturnType<typeof file>[]) =>
    act(() =>
      apply({
        type: "changes",
        path: fixLogin.path,
        base: "branch",
        branch: "main",
        base_error: null,
        files,
        added: files.length,
        removed: 0,
        error: null,
      }),
    );
  listed([]);
  expect(command()).toBeUndefined();
  listed([file("a", "seen"), file("b", "changed"), file("c")]);
  expect(command()?.detail).toBe(fixLogin.name);
  act(() => command()?.run());
  expect(marked).toHaveBeenCalledWith(fixLogin.path, "branch", ["a", "b", "c"], true);
  // Every file seen: nothing to mark.
  listed([file("a", "seen")]);
  expect(command()).toBeUndefined();
  marked.mockRestore();
});

test("a Viewer of a joined Hive marks all as seen too: their own marks (29.17)", () => {
  render(<App />);
  const you = { name: "bob", display: "Bob", role: "viewer" } as const;
  act(() =>
    useHive.setState({
      host: "alice@gpu",
      links: { "alice@gpu": { state: "connected", since: 0, owner: "alice", you } },
    }),
  );
  act(() => apply({ type: "projects", projects: [shop, api], host: "alice@gpu" }));
  act(() => useHive.setState({ selection: fixLogin.id }));
  const files = [
    {
      path: "a",
      status: "modified" as const,
      old_path: null,
      added: 1,
      removed: 0,
      staged: null,
    },
  ];
  act(() =>
    apply({
      type: "changes",
      path: fixLogin.path,
      base: "head",
      branch: "main",
      base_error: null,
      files,
      added: 1,
      removed: 0,
      error: null,
      host: "alice@gpu",
    }),
  );
  const labels = paletteCommands(useHive.getState()).map((c) => c.label);
  expect(labels).toContain("Mark all as seen");
  // What a Viewer may not do stays out.
  expect(labels).not.toContain("Remove project…");
});

test("Theme: Select… previews each theme the arrows reach; Esc puts the one before back", async () => {
  open();
  act(() => apply(mockThemes().themes()));
  act(() => apply(mockThemes().theme(DEFAULT_SETTINGS.appearance)));
  type("Theme: Select");
  key("Enter");
  const dialog = screen.getByRole("dialog", { name: "Select a theme" }) as HTMLDialogElement;
  expect(groups()).toEqual([
    [
      "Themes",
      ["System", "One Dark", "One Light", "Hive Dark", "Hive Light", "Broken", "Dusk", "Dawn"],
    ],
  ]);
  // A plugin's theme says whose it is (31.2c).
  const dawn = themeItems(useHive.getState()).find((t) => t.label === "Dawn");
  expect(dawn?.detail).toBe("Dusk Pack (dusk-pack), light");
  const themes = () => screen.getByRole("combobox", { name: "Search themes" });
  const arrow = (key: string) => fireEvent.keyDown(themes(), { key });
  const theme = () => useHive.getState().settings.appearance.theme;
  arrow("ArrowDown");
  await waitFor(() => expect(theme()).toBe("one-dark"));
  arrow("ArrowDown");
  await waitFor(() => expect(theme()).toBe("one-light"));
  arrow("ArrowUp");
  await waitFor(() => expect(theme()).toBe("one-dark"));
  arrow("ArrowDown");
  await waitFor(() => expect(theme()).toBe("one-light"));
  // The mouse only moves the highlight.
  fireEvent.mouseMove(screen.getByRole("option", { name: /^Dusk/ }));
  expect(theme()).toBe("one-light");
  // Back to a new install's Hive Dark (33.20).
  act(() => dialog.close());
  await waitFor(() => expect(theme()).toBe("hive-dark"));
  expect(useHive.getState().modal).toBeNull();
  // Enter keeps the theme reached; typing filters the list.
  act(() => openModal("themes"));
  fireEvent.change(themes(), { target: { value: "dusk" } });
  // Dusk Pack's Dawn too, by its plugin's name.
  expect(groups()).toEqual([["Themes", ["Dusk", "Dawn"]]]);
  fireEvent.keyDown(themes(), { key: "Enter" });
  await waitFor(() => expect(theme()).toBe("dusk"));
  expect(useHive.getState().modal).toBeNull();
  // Closed without a preview, nothing is saved again.
  const set = spyOn(transport, "setSettings");
  act(() => openModal("themes"));
  act(() => (screen.getByRole("dialog", { name: "Select a theme" }) as HTMLDialogElement).close());
  expect(set).not.toHaveBeenCalled();
  set.mockRestore();
  // Replaced by another dialog mid-preview (the app menu's Settings…): the one before is back.
  act(() => openModal("themes"));
  fireEvent.keyDown(themes(), { key: "ArrowDown" });
  await waitFor(() => expect(theme()).toBe("one-dark"));
  fireEvent.keyDown(themes(), { key: "ArrowDown" });
  await waitFor(() => expect(theme()).toBe("one-light"));
  act(() => openModal("settings"));
  await waitFor(() => expect(theme()).toBe("dusk"));
  expect(screen.queryByRole("dialog", { name: "Select a theme" })).toBeNull();
  act(() => openModal(null));
  await transport.setSettings(DEFAULT_SETTINGS);
});

test("Theme: Edit current opens the theme shown when it is yours; Open folder the folder", () => {
  open();
  act(() => apply(mockThemes().themes()));
  act(() => apply(mockThemes().theme({ ...DEFAULT_SETTINGS.appearance, theme: "dusk" })));
  const openTheme = spyOn(transport, "openTheme");
  const folder = spyOn(transport, "openThemesFolder");
  const labels = () => paletteCommands(useHive.getState()).map((c) => c.label);
  type("Theme: Edit");
  key("Enter");
  expect(openTheme).toHaveBeenCalledWith("dusk");
  act(() => openModal("palette"));
  type("Theme: Open folder");
  key("Enter");
  expect(folder).toHaveBeenCalledTimes(1);
  // A plugin's theme has no file of yours to edit (31.2c).
  act(() => apply(mockThemes().theme({ ...DEFAULT_SETTINGS.appearance, theme: "dusk-pack.dawn" })));
  expect(labels()).not.toContain("Theme: Edit current");
  // Neither in a remote space: themes are this Mac's.
  act(() => useHive.setState({ host: "gpu-box" }));
  expect(labels().filter((l) => l.startsWith("Theme:"))).toEqual(["Theme: Select…"]);
  openTheme.mockRestore();
  folder.mockRestore();
});

test("Plugins: Check for updates asks the service and shows Settings → Plugins (31.2i)", () => {
  const check = spyOn(transport, "checkPluginUpdates").mockResolvedValue();
  render(<App />);
  act(() => openModal("palette"));
  type("Plugins: Check for updates");
  key("Enter");
  expect(check).toHaveBeenCalledTimes(1);
  expect(useHive.getState().modal).toBe("settings");
  expect(useHive.getState().plugins.waiting).toBe("updates");
  check.mockRestore();
  // Not in a remote space: plugins are this Mac's.
  act(() => useHive.setState({ host: "gpu-box" }));
  const labels = paletteCommands(useHive.getState()).map((c) => c.label);
  expect(labels).not.toContain("Plugins: Check for updates");
});

test("Install language support: the languages Hive has a server for, asked as the palette opens (38.21d)", () => {
  const list = spyOn(transport, "listCodeLanguages").mockResolvedValue();
  const install = spyOn(transport, "installServer").mockResolvedValue();
  const labels = () =>
    paletteCommands(useHive.getState())
      .map((c) => c.label)
      .filter((l) => l.startsWith("Install"));
  open();
  expect(list).toHaveBeenCalledTimes(1);
  expect(labels()).toEqual([]);
  const rust = { plugin: "rust", name: "Rust", size: 14_628_291 };
  act(() => apply({ type: "code_languages", available: [rust], projects: [] }));
  type("install language");
  expect(picked()?.textContent).toBe("Install language support: Rust");
  expect(screen.getByRole("dialog").textContent).toContain("14.6 MB");
  key("Enter");
  expect(install.mock.calls).toEqual([["rust"]]);
  // On its way: not offered a second time. Nor in a remote space, whose host installs nothing.
  act(() => useHive.setState({ installing: ["rust"] }));
  expect(labels()).toEqual([]);
  act(() => useHive.setState({ installing: [], host: "gpu-box" }));
  expect(labels()).toEqual([]);
  cleanup();
  open();
  expect(list).toHaveBeenCalledTimes(1);
  list.mockRestore();
  install.mockRestore();
});

/** The editor has `a.ts` of fix-login open: its sync records the outlines asked (30.4c). */
function editorFile() {
  const file = { worktree: fixLogin.path, path: "src/a.ts" };
  const asked: number[] = [];
  const cancelled: number[] = [];
  const sync = {
    edit() {},
    reopen() {},
    close() {},
    seq: () => 0,
    settled: () => 0,
    outline: (id: number) => {
      asked.push(id);
      return () => void cancelled.push(id);
    },
  };
  const forget = keepCodeSync(codeKey(file.worktree, file.path), sync);
  useHive.setState({ openFile: file, fileShown: true });
  return { file, asked, cancelled, forget };
}

/** The line the palette says instead of rows. */
const paletteNote = () => document.querySelector(".palette [role=status]")?.textContent;

const symbol = (name: string, depth: number, at: number) =>
  ({ name, kind: depth ? "method" : "class", at, depth }) as const;

test("@ in Theme: Select… asks for no symbols: it filters the themes", () => {
  const { asked, forget } = editorFile();
  render(<App />);
  act(() => apply(mockThemes().themes()));
  act(() => openModal("themes"));
  fireEvent.change(screen.getByRole("combobox", { name: "Search themes" }), {
    target: { value: "@" },
  });
  expect(asked).toEqual([]);
  expect(screen.queryByText("Asking the language server…")).toBeNull();
  forget();
});

test("@ lists the open file's symbols, indented, filtered as typed; Enter goes to its line (30.4c)", () => {
  const { file, asked, forget } = editorFile();
  open();
  type("@");
  expect(asked).toHaveLength(1);
  expect(paletteNote()).toBe("Asking the language server…");
  // Typing on asks nothing more; an answer to another ask is never shown.
  type("@ ");
  expect(asked).toHaveLength(1);
  const id = asked[0] as number;
  const items = [symbol("Cart", 0, 20), symbol("add", 1, 50), symbol("total", 1, 90)];
  act(() => apply({ type: "symbols", id: id - 1, items, truncated: false, error: null }));
  expect(paletteNote()).toBe("Asking the language server…");
  act(() => apply({ type: "symbols", id, items, truncated: false, error: null }));
  expect(paletteNote()).toBeUndefined();
  expect(groups()).toEqual([["Symbols in a.ts", ["Cart", "add", "total"]]]);
  const names = [...document.querySelectorAll<HTMLElement>(".picker-name")];
  expect(names.map((n) => n.style.paddingInlineStart)).toEqual(["", "1em", "1em"]);
  expect(screen.getAllByText("method")).toHaveLength(2);
  // Filtered in document order, not by score ("add" matches best), so each indent holds; by
  // name, not by kind.
  type("@a");
  expect(groups()).toEqual([["Symbols in a.ts", ["Cart", "add", "total"]]]);
  type("@method");
  expect(screen.getByText("No matches")).toBeDefined();
  type("@ tot");
  expect(groups()).toEqual([["Symbols in a.ts", ["total"]]]);
  type("@ nothing");
  expect(screen.getByText("No matches")).toBeDefined();
  type("@tot");
  key("Enter");
  expect(useHive.getState()).toMatchObject({
    modal: null,
    openFile: file,
    editing: true,
    gotoLine: { ...file, at: 90 },
  });
  forget();
});

test("an outline not answered is cancelled once @ is typed anew or the palette closes", () => {
  const { asked, cancelled, forget } = editorFile();
  open();
  type("@");
  // Asked anew before its answer: the first is cancelled.
  type("");
  type("@");
  expect(asked).toHaveLength(2);
  expect(cancelled).toEqual([asked[0]]);
  // Answered, then closed: nothing more to cancel.
  const id = asked[1] as number;
  act(() => apply({ type: "symbols", id, items: [], truncated: false, error: null }));
  key("Escape");
  act(() => openModal(null));
  expect(cancelled).toEqual([asked[0]]);
  // Closed before its answer: cancelled.
  act(() => openModal("palette"));
  type("@");
  act(() => openModal(null));
  expect(cancelled).toEqual([asked[0], asked[2]]);
  forget();
});

test("a late outline answer never replaces a newer one (30.4c)", () => {
  const answer = (id: number, name: string) =>
    apply({ type: "symbols", id, items: [symbol(name, 0, 0)], truncated: false, error: null });
  act(() => answer(5, "newer"));
  act(() => answer(4, "late"));
  expect(useHive.getState().symbols?.items[0]?.name).toBe("newer");
  act(() => answer(6, "newest"));
  expect(useHive.getState().symbols?.id).toBe(6);
});

test("@ says why there are no symbols: no file in the editor, no server, none, too many", () => {
  open();
  type("@");
  const said = () => paletteNote();
  expect(said()).toBe("Open a file in the editor to list its symbols");
  type("");
  const { asked, forget } = editorFile();
  // Left open behind a terminal: not the file shown.
  act(() => useHive.setState({ fileShown: false }));
  type("@");
  expect(said()).toBe("Open a file in the editor to list its symbols");
  expect(asked).toEqual([]);
  act(() => useHive.setState({ fileShown: true }));
  const answer = (truncated: boolean, error: string | null, items: CodeSymbol[] = []) => {
    type("");
    type("@");
    const id = asked.at(-1) as number;
    act(() => apply({ type: "symbols", id, items, truncated, error }));
  };
  answer(false, "No language server for this file");
  expect(said()).toBe("No language server for this file");
  answer(false, null);
  expect(said()).toBe("No symbols in this file");
  expect(screen.queryByText("No matches")).toBeNull();
  answer(true, null, [symbol("Cart", 0, 20)]);
  expect(said()).toBe("Only the first 5,000 symbols are listed");
  expect(groups()).toEqual([["Symbols in a.ts", ["Cart"]]]);
  forget();
});

test("Usage history… opens the owner's usage; a teammate is not offered it (37.10)", () => {
  open();
  type("Usage history");
  key("Enter");
  expect(useHive.getState().modal).toBe("usage");
  act(() => {
    openModal("palette");
    apply({ type: "host_link", host: "h", owner: "alice", state: "connected" });
    useHive.setState({ host: "h" });
  });
  expect(groups()[0]?.[1]).not.toContain("Usage history…");
});

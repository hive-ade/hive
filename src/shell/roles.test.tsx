import { afterEach, expect, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { App } from "../App";
import type { ShareRole } from "../protocol";
import { apply } from "../reduce";
import { COMMANDS, commandHolds } from "../shortcuts";
import { initialState, openFileMenu, openSessionMenu, select, useHive } from "../store";
import { MOCK_REPOS, MOCK_SESSIONS } from "../transport/mock";
import { paletteCommands } from "./Palette";

// 29.13c: on a joined Hive the app hides what the user's role may not do (spike §3's role
// table); the service refuses it all the same (`not_allowed`, `store.test.ts`).

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const HOST = "alice@gpu";
const [shop] = MOCK_REPOS;
const login = shop.worktrees[1];

/** The App on alice's Hive, joined as `role` (null: the user's own Hive), its `shop` shown. */
function showAs(role: ShareRole | null) {
  const you = role ? { you: { name: "bob", display: "Bob", role } } : {};
  const owner = role ? { owner: "alice" } : {};
  useHive.setState({
    host: HOST,
    links: { [HOST]: { state: "connected", since: 0, ...owner, ...you } },
  });
  render(<App />);
  const env = { git_name: null, git_email: null, gh_account: null, claude_account: null };
  const space = { id: "default", name: "Default", projects: [shop.id], env };
  act(() => {
    apply({ type: "spaces", spaces: [space], current: "default", host: HOST });
    apply({ type: "projects", projects: [shop], host: HOST });
  });
}

const tree = () => within(screen.getByRole("navigation", { name: "Projects" }));
const row = (name: string) =>
  tree()
    .getAllByRole("button", { name: new RegExp(`^${name}`) })
    .find((b) => b.classList.contains("row-main")) as HTMLElement;
const items = () => screen.queryAllByRole("menuitem").map((i) => i.textContent);
const rightClick = (name: string) => fireEvent.contextMenu(row(name), { clientX: 4, clientY: 6 });
const project = () => tree().queryByTitle(/Add project/);
const chats = () => tree().queryAllByRole("button", { name: /^New chat in/ });

test("a Viewer is offered nothing that changes alice's Hive", () => {
  showAs("viewer");
  expect(project()).toBeNull();
  expect(chats()).toHaveLength(0);
  rightClick("fix-login");
  expect(items()).toEqual(["Copy path"]);
  fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
  // A project's menu would hold nothing: it does not open.
  rightClick("shop");
  expect(screen.queryByRole("menu", { name: "Project" })).toBeNull();
  // Neither a command that opens a terminal or a worktree, nor one that adds a project.
  const s = useHive.getState();
  const held = (id: string) => commandHolds(COMMANDS.find((c) => c.id === id) as never, s);
  expect(["new-terminal", "split-terminal", "new-worktree", "add-project"].map(held)).toEqual([
    false,
    false,
    false,
    false,
  ]);
  expect(held("palette")).toBe(true);
  const labels = paletteCommands(s).map((c) => c.label);
  expect(labels.some((l) => /^(Remove|Run:)/.test(l))).toBe(false);
});

test("a Collaborator changes worktrees and opens chats, but pushes and removes nothing", () => {
  showAs("collaborator");
  expect(project()).toBeNull();
  expect(chats().length).toBeGreaterThan(0);
  rightClick("fix-login");
  expect(items()).toEqual([
    "New terminal here",
    "Copy path",
    "Review in a new worktree…",
    "Rename…",
    "Delete…",
  ]);
  fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
  rightClick("shop");
  expect(items()).toEqual(["New worktree… Ctrl+Shift+N", "Remove merged worktrees…"]);
  const s = useHive.getState();
  const held = (id: string) => commandHolds(COMMANDS.find((c) => c.id === id) as never, s);
  expect(["new-terminal", "new-worktree", "add-project"].map(held)).toEqual([true, true, false]);
  const labels = paletteCommands(s).map((c) => c.label);
  expect(labels).toContain("Remove merged worktrees…");
  expect(labels).not.toContain("Remove project…");
});

test("a teammate edits no space, a Viewer opens no tab, touches no file, resumes no session", () => {
  showAs("viewer");
  const space = screen.getByRole("combobox", { name: "Space" });
  fireEvent.click(space);
  expect(screen.queryByRole("option", { name: "New space…" })).toBeNull();
  expect(screen.queryByRole("option", { name: "Edit space…" })).toBeNull();
  fireEvent.click(space);
  act(() => select(login.id));
  expect(screen.queryByRole("button", { name: "New terminal or file" })).toBeNull();
  expect(screen.queryByRole("button", { name: "New terminal" })).toBeNull();
  act(() => openFileMenu({ worktree: login.path, folder: "", path: "a.ts", x: 1, y: 1 }));
  expect(screen.queryByRole("menu")).toBeNull();
  const [session] = MOCK_SESSIONS;
  act(() => {
    apply({ type: "sessions", sessions: [session], error: null, truncated: false, host: HOST });
    openSessionMenu({ session: session.id, x: 1, y: 1 });
  });
  expect(items()).not.toContain("Resume in Worktree");
  expect(items()).not.toContain("Continue in New Session");
  expect(items()).not.toContain("Delete");
  expect(items()).toContain("Copy Session ID");
});

test("a Collaborator resumes a session but deletes none", () => {
  showAs("collaborator");
  const [session] = MOCK_SESSIONS;
  act(() => {
    apply({ type: "sessions", sessions: [session], error: null, truncated: false, host: HOST });
    openSessionMenu({ session: session.id, x: 1, y: 1 });
  });
  expect(items()).toContain("Resume in Worktree");
  expect(items()).not.toContain("Delete");
});

test("the user's own remote host offers everything, as before", () => {
  showAs(null);
  expect(project()).not.toBeNull();
  rightClick("fix-login");
  expect(items()).toContain("Push…");
  fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
  rightClick("shop");
  expect(items()).toContain("Remove project…");
});

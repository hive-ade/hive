import { afterEach, beforeAll, expect, spyOn, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  render,
  renderHook,
  screen,
  within,
} from "@testing-library/react";
import { App } from "../App";
import type { ShareRole } from "../protocol";
import { apply } from "../reduce";
import { COMMANDS, commandHolds } from "../shortcuts";
import {
  initialState,
  openFileMenu,
  openModal,
  openSessionMenu,
  select,
  setPanelView,
  setRightPanel,
  useHive,
} from "../store";
import { transport } from "../transport";
import { MOCK_REPOS, MOCK_SESSIONS } from "../transport/mock";
import { paletteCommands } from "./Palette";
import { useGhAccounts } from "./SpaceDialog";

// 29.13c: on a joined Hive the app hides what the user's role may not do (spike §3's role
// table); the service refuses it all the same (`not_allowed`, `store.test.ts`).

beforeAll(() => {
  // happy-dom has no layout: give the files tree its size so the virtualizer shows rows.
  for (const [key, size] of [
    ["clientHeight", 400],
    ["clientWidth", 380],
  ] as const) {
    const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, key)?.get;
    Object.defineProperty(HTMLElement.prototype, key, {
      configurable: true,
      get(this: HTMLElement) {
        return this.classList.contains("files-tree") ? size : original?.call(this);
      },
    });
  }
});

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
/** The palette's commands for a Viewer of alice's Hive, with nothing selected. */
const VIEWER_PALETTE = [
  "Open settings",
  "Keyboard shortcuts",
  "Show or hide the side panel's view",
  "Paste the selected lines' reference into the agent",
  "Comment on the selected lines",
  "Go to the next pending agent",
  "Go back to where you were before visiting agents",
  "Switch to an agent visited lately",
  "Close the tab",
  "Show the next tab",
  "Show the previous tab",
  ...[1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => `Show tab ${n}`),
  "Make the terminal font bigger",
  "Make the terminal font smaller",
  "Terminal font at the settings' size",
  ...["Files", "Diff", "Comments", "Scripts", "References", "PRs", "Actions", "Sessions"].map(
    (v) => `Show ${v}`,
  ),
  // This Mac's theme, never a file of alice's host (30.5).
  "Theme: Select…",
];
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
  // The palette's own commands: what only shows, and the app's.
  expect(paletteCommands(s).map((c) => c.label)).toEqual(VIEWER_PALETTE);
});

test("a Collaborator changes worktrees and opens chats, but pushes and removes nothing", () => {
  showAs("collaborator");
  expect(project()).toBeNull();
  // One for each of shop's worktrees.
  expect(chats().map((b) => b.getAttribute("aria-label"))).toEqual([
    "New chat in main",
    "New chat in fix-login",
    "New chat in feat-checkout",
  ]);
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
  expect(labels).not.toContain("Archived worktrees…");
  // Nothing is measured on the owner's disk, nor said to be (38.13).
  const measure = spyOn(transport, "measureWorktrees").mockResolvedValue();
  act(() => openModal("remove-merged", shop.id));
  expect(measure).not.toHaveBeenCalled();
  const dialog = screen.getByRole("dialog", { name: "Remove merged worktrees" });
  expect(dialog.textContent).not.toMatch(/measuring|week/);
  measure.mockRestore();
});

test("a teammate edits no space, a Viewer opens no tab, touches no file, resumes no session", () => {
  showAs("viewer");
  const space = screen.getByRole("combobox", { name: "Space" });
  fireEvent.mouseDown(space);
  expect(screen.getByRole("option", { name: "New space…" })).toBeTruthy();
  expect(screen.queryByRole("option", { name: "Edit space…" })).toBeNull();
  fireEvent.keyDown(space, { key: "Escape" });
  act(() => select(login.id));
  expect(screen.queryByRole("button", { name: "New terminal or file" })).toBeNull();
  expect(screen.queryByRole("button", { name: "New terminal" })).toBeNull();
  expect(screen.queryByRole("button", { name: "New chat" })).toBeNull();
  act(() => openFileMenu({ worktree: login.path, folder: "", path: "a.ts", x: 1, y: 1 }));
  expect(screen.queryByRole("menu")).toBeNull();
  const [session] = MOCK_SESSIONS;
  act(() => {
    apply({ type: "sessions", sessions: [session], error: null, truncated: false, host: HOST });
    openSessionMenu({ session: session.id, x: 1, y: 1 });
  });
  expect(items()).not.toContain("Resume in worktree");
  expect(items()).not.toContain("Continue in new session");
  expect(items()).not.toContain("Delete…");
  expect(items()).toContain("Copy session ID");
});

test("a Collaborator neither resumes nor deletes a session: the owner's alone (32.8q)", () => {
  showAs("collaborator");
  const [session] = MOCK_SESSIONS;
  act(() => {
    apply({ type: "sessions", sessions: [session], error: null, truncated: false, host: HOST });
    openSessionMenu({ session: session.id, x: 1, y: 1 });
  });
  // `resume_session` opens its terminal as an account the service picks: the owner's request.
  expect(items()).not.toContain("Resume in worktree");
  expect(items()).not.toContain("Continue in new session");
  expect(items()).not.toContain("Delete…");
  expect(items()).toContain("Copy session ID");
});

test("a new space made while alice's Hive shows goes to the user's own: this Mac shows", () => {
  showAs("viewer");
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "Space" }));
  fireEvent.click(screen.getByRole("option", { name: "New space…" }));
  expect([useHive.getState().host, useHive.getState().modal]).toEqual([null, "new-space"]);
});

test("a Viewer's Delete key in the Files tree asks nothing; a Collaborator's asks", () => {
  const press = (role: ShareRole) => {
    showAs(role);
    act(() => {
      select(login.id);
      setPanelView("files");
      setRightPanel("files");
      const files = { path: login.path, files: ["a.ts"], ignored: [], truncated: false };
      apply({ type: "files", ...files, host: HOST });
    });
    const files = screen.getByRole("tree", { name: "Files" });
    fireEvent.click(within(files).getByRole("treeitem", { name: /a\.ts/ }));
    fireEvent.keyDown(files, { key: "Delete" });
    const modal = useHive.getState().modal;
    cleanup();
    useHive.setState(initialState, true);
    return modal;
  };
  expect(press("viewer")).toBeNull();
  expect(press("collaborator")).toBe("confirm");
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

test("a joined Hive is never asked for its gh accounts: they are its owner's (spike §3)", () => {
  const asked = spyOn(transport, "listGhAccounts").mockResolvedValue();
  const ask = (role: ShareRole | null) => {
    asked.mockClear();
    const you = role ? { you: { name: "bob", display: "Bob", role } } : {};
    const owner = role ? { owner: "alice" } : {};
    useHive.setState({
      host: HOST,
      links: { [HOST]: { state: "connected", since: 0, ...owner, ...you } },
    });
    renderHook(() => useGhAccounts()).unmount();
    return asked.mock.calls.length;
  };
  expect(ask("collaborator")).toBe(0);
  expect(ask("viewer")).toBe(0);
  expect(ask(null)).toBe(1);
  asked.mockRestore();
});

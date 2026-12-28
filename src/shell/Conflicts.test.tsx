import { afterEach, expect, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { App } from "../App";
import type { ConflictWith, NotCompared, Unchecked, WorktreeConflicts } from "../protocol";
import { apply } from "../reduce";
import { initialState, select, useHive } from "../store";
import { MOCK_CONFLICTS, MOCK_REPOS } from "../transport/mock";
import { CONFLICT_ROWS, conflictText, uncheckedText } from "./Conflicts";
import { paletteCommands } from "./Palette";

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const [shop, api] = MOCK_REPOS;
const [main, login, checkout] = shop.worktrees;

const other = (name: string, files: string[], more?: number): ConflictWith => ({
  worktree: null,
  name,
  files,
  more,
});
const not = (why: NotCompared, others: number): Unchecked => ({ why, others });
const tell = (worktrees: WorktreeConflicts[], project = shop.id) =>
  act(() => apply({ type: "conflicts", project, worktrees }));

/** The app with shop and what the mock says of it; the mark of `fix-login`. */
function show() {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop, api] }));
  tell(MOCK_CONFLICTS.worktrees);
  return screen.getByRole("button", { name: /^Conflicts with main/ });
}
const marks = () => screen.queryAllByRole("button", { name: /^Conflicts with/ });
const dialog = () => screen.getByRole("dialog", { name: "Conflicts of fix-login" });
const rows = () =>
  within(dialog())
    .queryAllByRole("option")
    .map((r) => r.textContent);
const note = () => within(dialog()).queryByRole("status")?.textContent;

test("the mark says what a worktree conflicts with, and how much was not compared", () => {
  const text = (w: ConflictWith[], unchecked?: Unchecked[]) =>
    conflictText({ path: "/r/w", with: w, unchecked });
  expect(text([other("fix-login", ["a", "b"])])).toBe("Conflicts with fix-login: 2 files");
  const four = ["main", "one", "two", "three"].map((name) => other(name, ["a"]));
  expect(text(four.slice(0, 3))).toBe("Conflicts with main: 1 file, one: 1 file, two: 1 file");
  expect(text(four)).toBe("Conflicts with main: 1 file, one: 1 file, two: 1 file, 1 more");
  // More than the service names, one git names no file of, and a name that would hide itself.
  expect(text([other("one", ["a"], 7), other("two\u202e\n", [])], [not("size", 1)])).toBe(
    "Conflicts with one: 8 files, two. Not compared with 1 other worktree: the changes are too large",
  );
  // One found before the last change of a side is said to be.
  expect(text([{ ...other("one", ["a"]), old: true }])).toBe(
    "Conflicts with one: 1 file (before the last change)",
  );
  const why = (...unchecked: Unchecked[]) => uncheckedText({ path: "/r/w", with: [], unchecked });
  expect([uncheckedText(undefined), uncheckedText({ path: "/r/w", with: [] }), why()]).toEqual([
    "",
    "",
    "",
  ]);
  expect(why(not("git", 2))).toBe("Not compared with 2 other worktrees: git is older than 2.38");
  expect(why(not("many", 1), not("history", 3), not("failed", 1), not("waiting", 1))).toBe(
    "Not compared with 1 other worktree: too many files, commits or worktrees; 3 more: their histories cross; 1 more: git failed or took too long; 1 more: still to be compared",
  );
});

test("files both changed that are too large to compare are told apart from conflicts", () => {
  const large = [other("one", ["big.lock"]), other("two", ["x", "y"])];
  const said = "Changed by both, too large to compare, with one: 1 file, two: 2 files";
  const found = { path: login.path, with: [], large, unchecked: [not("waiting", 1)] };
  expect(uncheckedText(found)).toBe(
    `${said}. Not compared with 1 other worktree: still to be compared`,
  );
  expect(uncheckedText({ path: login.path, with: [], large: [] })).toBe("");
  fireEvent.click(show());
  const headings = () =>
    [...dialog().querySelectorAll(".picker-heading")].map((h) => h.textContent);
  expect(headings()[2]).toBe("Changed by both, too large to compare, with feat-checkout: 1 file");
  expect(rows()[3]).toBe("package-lock.json");
  // None of them is a sure conflict: no mark, and the list says that none was found.
  tell([found]);
  expect(marks()).toEqual([]);
  const row = screen.getByText("fix-login").closest(".worktree") as HTMLElement;
  expect(row.title).toBe(`${login.path}\n${uncheckedText(found)}`);
  expect(rows()).toEqual(["big.lock", "x", "y"]);
  expect(note()).toBe(
    "No conflicts found. Not compared with 1 other worktree: still to be compared",
  );
  const field = within(dialog()).getByRole("combobox", { name: "Filter files" });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(useHive.getState().openFile).toEqual({ worktree: login.path, path: "big.lock" });
});

test("Enter on a file the worktree does not have shows the worktree, and its hint says so", () => {
  fireEvent.click(show());
  const with_ = [
    { ...other("main", ["d/new.txt", "old"]), absent: ["d/new.txt"] },
    other("two", []),
  ];
  tell([{ path: login.path, with: with_ }]);
  expect(rows()).toEqual(["new.txtnot in this worktree · d", "old", "A renamed folder"]);
  const hint = () => dialog().querySelectorAll(".picker-hints span")[1]?.textContent;
  const field = within(dialog()).getByRole("combobox", { name: "Filter files" });
  expect(hint()).toMatch(/show the worktree$/);
  fireEvent.keyDown(field, { key: "ArrowDown" });
  expect(hint()).toMatch(/open the file$/);
  fireEvent.keyDown(field, { key: "ArrowDown" });
  expect(hint()).toMatch(/show the worktree$/);
  fireEvent.keyDown(field, { key: "ArrowUp" });
  fireEvent.keyDown(field, { key: "ArrowUp" });
  fireEvent.keyDown(field, { key: "Enter" });
  const s = useHive.getState();
  expect([s.selection, s.openFile]).toEqual([login.id, null]);
});

test("a worktree that would conflict has a mark, which goes with the conflict or the service", () => {
  const mark = show();
  expect(mark.title).toBe(
    "Conflicts with main: 1 file (before the last change), feat-checkout: 2 files. Changed by both, too large to compare, with feat-checkout: 1 file",
  );
  expect(marks()).toHaveLength(2);
  // Another project's list leaves this one's.
  tell([{ path: api.worktrees[0]?.path as string, with: [other("x", ["a"])] }], api.id);
  expect(marks()).toHaveLength(3);
  // One not compared with some is not marked: it is not known to conflict. Its row says why.
  const row = screen.getByText("fix-login").closest(".worktree") as HTMLElement;
  expect(row.title).toBe(
    `${login.path}\nChanged by both, too large to compare, with feat-checkout: 1 file`,
  );
  tell([{ path: login.path, with: [], unchecked: [not("git", 2)] }]);
  expect(marks().map((m) => m.title)).toEqual(["Conflicts with x: 1 file"]);
  expect(row.title).toBe(
    `${login.path}\nNot compared with 2 other worktrees: git is older than 2.38`,
  );
  expect(Object.keys(useHive.getState().conflicts)).toHaveLength(2);
  tell([]);
  expect(Object.keys(useHive.getState().conflicts)).toEqual([api.worktrees[0]?.path as string]);
  // A new service tells them again.
  act(() => apply({ type: "welcome", version: "1", distro: null, warning: null }));
  expect(marks()).toEqual([]);
  tell(MOCK_CONFLICTS.worktrees);
  expect(marks()).toHaveLength(2);
  act(() => apply({ type: "disconnected", reason: "gone", bundled: false }));
  expect(useHive.getState().conflicts).toEqual({});
});

test("the mark opens the list by worktree; a file opens in the worktree", () => {
  fireEvent.click(show());
  const headings = [...dialog().querySelectorAll(".picker-heading")].map((h) => h.textContent);
  expect(headings).toEqual([
    "With main: 1 file (before the last change)",
    "With feat-checkout: 2 files",
    "Changed by both, too large to compare, with feat-checkout: 1 file",
  ]);
  expect(rows()).toEqual([
    "constants.tssrc/auth",
    "constants.tssrc/auth",
    "session.tssrc/auth",
    "package-lock.json",
  ]);
  expect(note()).toBeUndefined();
  const field = within(dialog()).getByRole("combobox", { name: "Filter files" });
  // The filter takes a worktree's name too.
  fireEvent.change(field, { target: { value: "CHECKOUT" } });
  expect(rows()).toEqual(["constants.tssrc/auth", "session.tssrc/auth", "package-lock.json"]);
  fireEvent.keyDown(field, { key: "ArrowDown" });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(screen.queryByRole("dialog", { name: "Conflicts of fix-login" })).toBeNull();
  const s = useHive.getState();
  expect([s.selection, s.openFile]).toEqual([
    login.id,
    { worktree: login.path, path: "src/auth/session.ts" },
  ]);
});

test("the list follows the service, and says what it does not show", () => {
  fireEvent.click(show());
  const field = within(dialog()).getByRole("combobox", { name: "Filter files" });
  fireEvent.change(field, { target: { value: "nothing" } });
  expect([rows(), note()]).toEqual([[], "No matching files"]);
  expect(dialog().querySelectorAll(".picker-heading")).toHaveLength(0);
  // Nothing to open.
  fireEvent.keyDown(field, { key: "Enter" });
  expect(dialog()).toBeDefined();
  fireEvent.change(field, { target: { value: "" } });
  // The last row stays picked when the list gets shorter.
  fireEvent.keyDown(field, { key: "ArrowDown" });
  fireEvent.keyDown(field, { key: "ArrowDown" });
  tell([{ path: login.path, with: [other("main", ["a\u202eb"])], unchecked: [not("failed", 2)] }]);
  expect(rows()).toEqual(["ab"]);
  expect(within(dialog()).getByRole("option", { selected: true }).textContent).toBe("ab");
  expect(within(dialog()).getByText("ab").title).toBe("ab");
  expect(note()).toBe("Not compared with 2 other worktrees: git failed or took too long");
  const many = Array.from({ length: CONFLICT_ROWS + 1 }, (_, i) => `f${i}`);
  tell([{ path: login.path, with: [other("main", many)] }]);
  expect(rows()).toHaveLength(CONFLICT_ROWS);
  expect(note()).toBe(`Only the first ${CONFLICT_ROWS} files are listed`);
  // Resolved while it is open.
  tell([]);
  expect([rows(), note()]).toEqual([[], "No conflicts found"]);
  // Its worktree gone: named by its folder.
  act(() => apply({ type: "projects", projects: [{ ...shop, worktrees: [main] }] }));
  expect(dialog()).toBeDefined();
});

test("a conflict with no file to list is reached by the arrows, and shows the worktree", () => {
  fireEvent.click(show());
  tell([{ path: login.path, with: [other("main", ["a"]), other("two", []), other("six", [], 3)] }]);
  expect(rows()).toEqual(["a", "A renamed folder", "Files not listed"]);
  expect(within(dialog()).getByRole("group", { name: "With two" })).toBeDefined();
  expect(within(dialog()).getByRole("group", { name: "With six: 3 files" })).toBeDefined();
  const field = within(dialog()).getByRole("combobox", { name: "Filter files" });
  fireEvent.change(field, { target: { value: "tw" } });
  expect(rows()).toEqual(["A renamed folder"]);
  fireEvent.change(field, { target: { value: "" } });
  fireEvent.keyDown(field, { key: "ArrowDown" });
  const picked = within(dialog()).getByRole("option", { selected: true });
  expect(picked.textContent).toBe("A renamed folder");
  expect(field.getAttribute("aria-activedescendant")).toBe(picked.id);
  fireEvent.keyDown(field, { key: "Enter" });
  expect(screen.queryByRole("dialog", { name: "Conflicts of fix-login" })).toBeNull();
  const s = useHive.getState();
  expect([s.selection, s.openFile]).toEqual([login.id, null]);
});

test("the palette shows the conflicts of the worktree shown, only when there is a word of them", () => {
  show();
  const found = () => paletteCommands(useHive.getState()).find((c) => c.label === "Show conflicts");
  act(() => select(main.id));
  expect(found()).toBeUndefined();
  act(() => select(checkout.id));
  expect(found()?.detail).toBe("feat-checkout");
  act(() => found()?.run());
  const list = screen.getByRole("dialog", { name: "Conflicts of feat-checkout" });
  expect(within(list).getByRole("status").textContent).toBe(
    "Not compared with 1 other worktree: the changes are too large",
  );
  fireEvent(list, new Event("close"));
  expect(screen.queryByRole("dialog", { name: "Conflicts of feat-checkout" })).toBeNull();
});

import { afterEach, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { initialState, type ReferencesShown, useHive } from "../store";
import { transport } from "../transport";
import { ReferencesView, referencesTitle } from "./ReferencesView";

beforeEach(() => useHive.setState(initialState, true));
afterEach(() => {
  cleanup();
  mock.restore();
  useHive.setState(initialState, true);
});

const shown = (more: Partial<ReferencesShown> = {}): ReferencesShown => ({
  worktree: "/w",
  symbol: "show",
  kind: "references",
  files: [
    {
      path: "src/a.ts",
      matches: [
        { line: 0, character: 4, length: 4, text: "let show = 1;" },
        { line: 9, character: 0, length: 4, text: "show()" },
      ],
    },
    { path: "b.ts", matches: [{ line: 2, character: 0, length: 0, text: "" }] },
  ],
  truncated: false,
  error: null,
  ...more,
});

test("the title says whose references and how they were found", () => {
  expect(referencesTitle({ kind: "references", symbol: "x" })).toBe("References to “x”");
  expect(referencesTitle({ kind: "text", symbol: "x" })).toBe("Text matches for “x”");
  expect(referencesTitle({ kind: "definitions", symbol: "x" })).toBe("Definitions of “x”");
});

test("before any, it says how to ask; another worktree's are not shown", () => {
  render(<ReferencesView worktree="/w" />);
  expect(screen.getByText(/^Find all references \(.+\): on a name in the editor\.$/)).toBeDefined();
  act(() => useHive.setState({ references: shown({ worktree: "/other" }) }));
  expect(screen.queryByRole("status")).toBeNull();
});

test("the files with their counts, each line marked and opening its file there", () => {
  spyOn(transport, "openFile").mockImplementation(async () => {});
  useHive.setState({ references: shown() });
  render(<ReferencesView worktree="/w" />);
  expect(screen.getByRole("status").textContent).toBe("References to “show”3 in 2 files");
  const list = screen.getByRole("list", { name: "References to “show”" });
  const files = [...list.querySelectorAll(".result-file")].map((f) => f.textContent);
  expect(files).toEqual(["a.tssrc2", "b.ts1"]);
  expect([...list.querySelectorAll("mark")].map((m) => m.textContent)).toEqual(["show", "show"]);
  const line = screen.getByTitle("src/a.ts:10");
  expect(line.textContent).toBe("10show()");
  fireEvent.click(line);
  const s = useHive.getState();
  expect([s.openFile, s.editing, s.gotoLine?.line]).toEqual([
    { worktree: "/w", path: "src/a.ts" },
    true,
    10,
  ]);
});

test("matches at one place of different lengths are rows of their own", () => {
  const twice = [
    { line: 3, character: 1, length: 2, text: "abc" },
    { line: 3, character: 1, length: 3, text: "abc" },
  ];
  useHive.setState({ references: shown({ files: [{ path: "a.ts", matches: twice }] }) });
  const errors = spyOn(console, "error");
  render(<ReferencesView worktree="/w" />);
  expect(screen.getAllByTitle("a.ts:4")).toHaveLength(2);
  expect([...document.querySelectorAll("mark")].map((m) => m.textContent)).toEqual(["bc"]);
  expect(errors).not.toHaveBeenCalled();
});

test("a definition outside the worktree opens read-only", () => {
  spyOn(transport, "openFile").mockImplementation(async () => {});
  const lib = "/usr/lib/lib.d.ts";
  const files = [
    { path: lib, external: true, matches: [{ line: 4, character: 1, length: 0, text: "" }] },
  ];
  useHive.setState({ references: shown({ kind: "definitions", files }) });
  render(<ReferencesView worktree="/w" />);
  expect(screen.getByRole("status").textContent).toBe("Definitions of “show”1 in 1 file");
  fireEvent.click(screen.getByRole("button", { name: "5" }));
  const s = useHive.getState();
  expect([s.openFile?.path, s.editing]).toEqual([lib, false]);
});

test("searching, none found, too many, or why none could be looked for", () => {
  useHive.setState({ references: shown({ files: null }) });
  render(<ReferencesView worktree="/w" />);
  expect(screen.getByText("Searching…")).toBeDefined();
  act(() => useHive.setState({ references: shown({ kind: "text", files: [] }) }));
  expect(screen.getByText("None found.")).toBeDefined();
  expect(screen.getByRole("status").textContent).toBe("Text matches for “show”0 in 0 files");
  act(() => useHive.setState({ references: shown({ truncated: true }) }));
  expect(screen.getByText("Too many: only the first 3 show.")).toBeDefined();
  const error = "search for 1 to 256 bytes on one line";
  act(() => useHive.setState({ references: shown({ files: [], error }) }));
  expect(screen.getByText(error)).toBeDefined();
  expect(screen.queryByText("None found.")).toBeNull();
  // No "0 in 0 files" over an error: nothing was looked for.
  expect(screen.getByRole("status").textContent).toBe("References to “show”");
});

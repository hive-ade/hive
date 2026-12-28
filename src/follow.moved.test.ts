import { afterEach, beforeEach, expect, mock, test } from "bun:test";
import { followMoved } from "./follow";
import type { DiffBase, FileText, MovedText } from "./protocol";
import { apply } from "./reduce";
import {
  addTab,
  initialState,
  keepFile,
  setDiffBase,
  setEditing,
  setOpenFile,
  showHost,
  useHive,
} from "./store";
import { fileKey } from "./tabs";
import type { Transport } from "./transport";

// 37.16: when the lines that moved in a diff are asked for.

const file = (path: string, version: string, more: Partial<FileText> = {}) =>
  apply({
    type: "file",
    worktree: "/w",
    path,
    content: version,
    base: "o",
    version,
    base_version: "o",
    binary: false,
    too_large: false,
    error: null,
    ...more,
  });
const changes = (...paths: string[]) =>
  apply({
    type: "changes",
    path: "/w",
    base: "head",
    branch: null,
    base_error: null,
    added: 0,
    removed: 0,
    error: null,
    files: paths.map((path) => ({
      path,
      status: "modified",
      old_path: null,
      added: 1,
      removed: 1,
      staged: null,
    })),
  });
const answer = (path: string, more: Partial<MovedText> = {}) =>
  apply({
    type: "moved",
    worktree: "/w",
    path,
    base: "head",
    version: null,
    base_version: null,
    blocks: [],
    too_large: 0,
    error: null,
    ...more,
  });
const welcome = () => apply({ type: "welcome", version: "1", distro: null });

let getMoved = mock(async (_worktree: string, _path: string, _base: DiffBase) => {});
let stop = () => {};
/** The asks since the last call, as `<path> <base>`. */
let told = 0;
const asked = () => {
  const calls = getMoved.mock.calls.slice(told);
  told = getMoved.mock.calls.length;
  return calls.map(([, path, base]) => `${path} ${JSON.stringify(base)}`);
};

beforeEach(() => {
  useHive.setState(initialState, true);
  getMoved = mock(async (_worktree: string, _path: string, _base: DiffBase) => {});
  told = 0;
  stop = followMoved({ getMoved } as unknown as Transport);
});
afterEach(() => stop());

test("what moved is asked once the diff's texts are there, and again when they may have changed", () => {
  setOpenFile({ worktree: "/w", path: "a.ts" });
  changes("a.ts");
  file("a.ts", "1");
  expect(asked()).toEqual([]); // Not connected yet.
  welcome();
  expect(asked()).toEqual(['a.ts "head"']);
  expect(getMoved.mock.calls[0]?.[0]).toBe("/w");
  answer("a.ts");
  expect(asked()).toEqual([]);
  // Another text, then the base's, then only another file's (the list came again).
  file("a.ts", "2");
  expect(asked()).toEqual(['a.ts "head"']);
  answer("a.ts");
  file("a.ts", "2", { base: "p", base_version: "p" });
  expect(asked()).toEqual(['a.ts "head"']);
  answer("a.ts");
  changes("a.ts");
  expect(asked()).toEqual(['a.ts "head"']);
  answer("a.ts");
  setDiffBase("/w", "branch");
  expect(asked()).toEqual(['a.ts "branch"']);
  answer("a.ts");
  // Being edited it is no diff; back as one, it is asked anew.
  setEditing(true);
  expect(asked()).toEqual([]);
  setEditing(false);
  expect(asked()).toEqual(['a.ts "branch"']);
  stop();
  answer("a.ts");
  file("a.ts", "3");
  expect(asked()).toEqual([]);
});

test("one is asked at a time: what changed meanwhile is asked once, after the answer", () => {
  welcome();
  setOpenFile({ worktree: "/w", path: "a.ts" });
  changes("a.ts");
  file("a.ts", "1");
  expect(asked()).toEqual(['a.ts "head"']);
  for (let i = 2; i < 9; i++) {
    changes("a.ts");
    file("a.ts", `${i}`);
  }
  expect(asked()).toEqual([]);
  answer("a.ts");
  expect(asked()).toEqual(['a.ts "head"']);
  answer("a.ts");
  expect(asked()).toEqual([]);
  // A new connection has none on its way.
  file("a.ts", "9");
  expect(asked()).toEqual(['a.ts "head"']);
  apply({ type: "disconnected", reason: "gone", bundled: false });
  expect(asked()).toEqual([]);
  welcome();
  expect(asked()).toEqual(['a.ts "head"']);
  // Nor has another host.
  showHost("gpu");
  showHost(null);
  expect(asked()).toEqual([]);
});

test("a pair's other file is asked for too, after the open one (25.1)", () => {
  welcome();
  addTab(1, "/w");
  const [left, right] = ["a.ts", "b.ts"].map((path) => ({ worktree: "/w", path }));
  if (!left || !right) throw new Error("no files");
  setOpenFile(left);
  keepFile(left);
  setOpenFile(right);
  keepFile(right);
  const split = { left: fileKey(left), right: fileKey(right), size: 0.5 };
  useHive.setState({ splits: [split] as never });
  changes("a.ts", "b.ts");
  file("b.ts", "1");
  file("a.ts", "1");
  expect(asked()).toEqual(['b.ts "head"']);
  answer("b.ts");
  expect(asked()).toEqual(['a.ts "head"']);
  answer("a.ts");
  expect(asked()).toEqual([]);
  expect(Object.keys(useHive.getState().moved).sort()).toEqual([fileKey(left), fileKey(right)]);
  // A new list asks for both again, one after the other.
  changes("a.ts", "b.ts");
  expect(asked()).toEqual(['b.ts "head"']);
  answer("b.ts");
  expect(asked()).toEqual(['a.ts "head"']);
});

import { afterEach, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ChangedFile, FileText, MovedBlock, MovedText } from "../protocol";
import { apply } from "../reduce";
import {
  initialState,
  keepFile,
  select,
  setEdit,
  setEditing,
  setOpenFile,
  setRendered,
  setSinceSeen,
  useHive,
} from "../store";
import { transport } from "../transport";
import { MOCK_REPOS } from "../transport/mock";
import { toText } from "../viewer/buffer";
import * as moved from "../viewer/moved";
import { goToMoved } from "./RightPanel";
import { TerminalArea } from "./TerminalArea";

// 37.16: a moved block's label in the diff, and its other end.

const [shop, api] = MOCK_REPOS;
const checkout = shop.worktrees[2];
const at = checkout.path;
const s = () => useHive.getState();

const change = (path: string, more: Partial<ChangedFile> = {}): ChangedFile => ({
  path,
  status: "modified",
  old_path: null,
  added: 7,
  removed: 3,
  staged: null,
  ...more,
});
const list = (...files: ChangedFile[]) =>
  act(() =>
    apply({
      type: "changes",
      path: at,
      base: "head",
      branch: null,
      base_error: null,
      files,
      added: 0,
      removed: 0,
      error: null,
    }),
  );
const file = (path: string, more: Partial<FileText> = {}) =>
  act(() =>
    apply({
      type: "file",
      worktree: at,
      path,
      content: "one\n",
      base: "zero\none\n",
      version: "v",
      base_version: "o",
      binary: false,
      too_large: false,
      error: null,
      ...more,
    }),
  );
const block = (more: Partial<MovedBlock> = {}): MovedBlock => ({
  side: "base",
  line: 1,
  lines: 1,
  other: { path: "src/deep/b.md", line: 4 },
  changed: false,
  ...more,
});
const answer = (more: Partial<MovedText> = {}) =>
  act(() =>
    apply({
      type: "moved",
      worktree: at,
      path: "a.md",
      version: "v",
      base_version: "o",
      blocks: [block()],
      error: null,
      ...more,
    }),
  );
const drawn = () => act(() => new Promise((done) => setTimeout(done, 50)));
const labels = () =>
  [...document.querySelectorAll(".cm-movedLink")].map((b) => b.getAttribute("aria-label"));

beforeEach(() => {
  spyOn(transport, "listChanges").mockImplementation(async () => {});
  spyOn(transport, "listComments").mockImplementation(async () => {});
  apply({ type: "projects", projects: [shop, api] });
  select(checkout.id);
  render(<TerminalArea />);
  act(() => setOpenFile({ worktree: at, path: "a.md" }));
  act(() => keepFile({ worktree: at, path: "a.md" }));
  list(change("a.md"), change("src/deep/b.md"));
  file("a.md");
});
afterEach(() => {
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

test("the label comes with the answer, goes with its text, and opens the other end's diff", async () => {
  await drawn();
  expect(labels()).toEqual([]);
  answer();
  await drawn();
  expect(labels()).toEqual(["Moved to src/deep/b.md:4 · 1 line"]);
  // Another version on disk: the answer is about the text of before.
  file("a.md", { version: "w", content: "one\ntwo\n" });
  await drawn();
  expect(labels()).toEqual([]);
  answer({ version: "w" });
  await drawn();
  // The reader's own choice of a folder folded gives way to where the lines went.
  act(() => useHive.setState({ collapsed: { [`changes:${at}//code/src`]: true } }));
  fireEvent.click(document.querySelector(".cm-movedLink") as Element);
  expect(s().openFile).toEqual({ worktree: at, path: "src/deep/b.md" });
  expect(s().editing).toBe(false);
  expect(s().movedRow).toEqual({ worktree: at, path: "src/deep/b.md", diff: true });
  expect(s().collapsed).toMatchObject({
    [`changes:${at}//code/src`]: false,
    [`changes:${at}//code/src/deep`]: false,
    [`group:${at}/code`]: false,
  });
  // Shown once its text is there, on the side the lines are on.
  const reveal = spyOn(moved, "revealMoved").mockImplementation(() => {});
  expect(s().gotoLine).toMatchObject({ line: 4, moved: "worktree" });
  file("src/deep/b.md");
  expect(reveal.mock.calls.map(([, line, side]) => [line, side])).toEqual([[4, "worktree"]]);
  expect(s().gotoLine).toBeNull();
});

test("the end a block left is shown in the whole diff, as text", () => {
  const reveal = spyOn(moved, "revealMoved").mockImplementation(() => {});
  const from = block({ side: "worktree", other: { path: "a.md", line: 2 } });
  act(() => {
    setSinceSeen(true);
    setRendered(true);
  });
  act(() => goToMoved(at, from));
  // "Since I saw it" compares with another text: its answer is not waited in, the base's is.
  const tab = s().openFiles.find((f) => f.path === "a.md");
  expect(tab).toMatchObject({ sinceSeen: false, rendered: false });
  expect(reveal.mock.calls.map(([, line, side]) => [line, side])).toEqual([[2, "base"]]);
});

test("a line of the base waits for the base's text", () => {
  const reveal = spyOn(moved, "revealMoved").mockImplementation(() => {});
  act(() => setSinceSeen(true));
  file("a.md", { base: "seen\n", base_version: "s", since_seen: true });
  act(() => goToMoved(at, block({ side: "worktree", other: { path: "a.md", line: 2 } })));
  expect(reveal).not.toHaveBeenCalled();
  expect(s().gotoLine).toMatchObject({ line: 2, moved: "base" });
  file("a.md");
  expect(reveal).toHaveBeenCalledTimes(1);
  // One of the worktree's side is in either.
  act(() => setSinceSeen(true));
  file("a.md", { base: "seen\n", base_version: "s", since_seen: true });
  act(() => goToMoved(at, block({ other: { path: "a.md", line: 1 } })));
  expect(reveal.mock.calls.at(-1)?.slice(1)).toEqual([1, "worktree"]);
  expect(s().openFiles.find((f) => f.path === "a.md")?.sinceSeen).toBe(true);
});

test("a file with unsaved edits stays as it is: it has no line of the base", () => {
  act(() => setEditing(true));
  const { edit } = s();
  if (!edit) throw new Error("no buffer");
  act(() => setEdit({ ...edit, doc: toText("mine") }));
  act(() => goToMoved(at, block({ side: "worktree", other: { path: "a.md", line: 2 } })));
  expect(s().editing).toBe(true);
  expect(s().gotoLine).toBeNull();
});

test("the row of a file the list does not show is not looked for later", () => {
  // Hidden by "Unseen only"; or no longer among the changes.
  list(change("a.md"), change("src/deep/b.md", { seen: "seen" }));
  act(() => useHive.setState({ unseenOnly: true }));
  act(() => goToMoved(at, block()));
  expect(s().movedRow).toBeNull();
  expect(s().openFile?.path).toBe("src/deep/b.md");
  act(() => goToMoved(at, block({ other: { path: "gone.md", line: 1 } })));
  expect(s().movedRow).toBeNull();
  act(() => useHive.setState({ unseenOnly: false, fileOrder: "path" }));
  act(() => goToMoved(at, block()));
  expect(s().movedRow).not.toBeNull();
  expect(s().collapsed).toMatchObject({ [`changes:${at}/src/deep`]: false });
});

test("a diff whose moved lines were not looked for says why, once, over it", () => {
  const said = () => screen.queryByText(/^Moved lines are not marked/)?.textContent;
  expect(said()).toBeUndefined();
  answer({ version: null, base_version: null, blocks: [], error: "more than 200 changed files" });
  expect(said()).toBe("Moved lines are not marked: more than 200 changed files.");
  expect(document.querySelector(".cm-content")).not.toBeNull();
  answer();
  expect(said()).toBeUndefined();
});

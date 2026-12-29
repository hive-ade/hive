import { afterEach, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { followOpenFile } from "../follow";
import type { ChangedFile, FileText } from "../protocol";
import { apply } from "../reduce";
import {
  initialState,
  keepFile,
  select,
  setDiffBase,
  setEditing,
  setOpenFile,
  setRendered,
  sinceSeenShown,
  useHive,
} from "../store";
import { transport } from "../transport";
import { MOCK_REPOS } from "../transport/mock";
import { type EditBuffer, startEdit } from "../viewer/buffer";
import { paletteCommands } from "./Palette";
import { shownVersion } from "./RightPanel";
import { TerminalArea } from "./TerminalArea";

// 37.12: a file's diff since it was marked seen.

const [shop, api] = MOCK_REPOS;
const checkout = shop.worktrees[2];
const at = checkout.path;
const s = () => useHive.getState();

const changed: ChangedFile = {
  path: "src/a.md",
  status: "modified",
  old_path: null,
  added: 7,
  removed: 3,
  staged: null,
  seen: "changed",
  since_seen: true,
};
const list = (files: ChangedFile[], error: string | null = null, not_marked?: string) =>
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
      error,
      ...(not_marked && { not_marked }),
    }),
  );
const answer = (more: Partial<FileText> = {}) =>
  act(() =>
    apply({
      type: "file",
      worktree: at,
      path: "src/a.md",
      content: "one\ntwo\n",
      base: "zero\n",
      version: "v",
      binary: false,
      too_large: false,
      error: null,
      ...more,
    }),
  );
const button = () => screen.queryByRole("button", { name: "Since I saw it" });
const pressed = () => button()?.getAttribute("aria-pressed");
const said = () => document.querySelector(".file-said")?.textContent;
const COMPARED = "Compared with the file as it was when you marked it as seen.";
const GONE =
  "The file as you saw it is no longer kept: this is the whole diff. Mark it as seen to start again.";
const bar = () => document.querySelector(".file-view-bar")?.textContent;

beforeEach(() => {
  spyOn(transport, "listChanges").mockImplementation(async () => {});
  spyOn(transport, "listComments").mockImplementation(async () => {});
  apply({ type: "projects", projects: [shop, api] });
  select(checkout.id);
  render(<TerminalArea />);
  act(() => setOpenFile({ worktree: at, path: "src/a.md" }));
  list([changed]);
  answer();
});
afterEach(() => {
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

test("a file changed since it was seen shows only that, says so, and goes back", () => {
  expect(pressed()).toBe("false");
  expect(button()?.title).toBe("Show only what changed since you marked this file as seen");
  const region = screen.getByRole("status");
  expect(bar()).toContain("+7−3");
  expect(said()).toBe("");
  fireEvent.click(button() as HTMLElement);
  expect(pressed()).toBe("true");
  expect(button()?.title).toBe("Show the whole diff again");
  // The base's counts are not this diff's; nothing is said of it before it is there.
  expect(bar()).not.toContain("+7");
  expect(said()).toBe("");
  answer({ base: "one\n", since_seen: true });
  expect(said()).toBe(COMPARED);
  // The region was there before its text, for a screen reader to hear it.
  expect(document.querySelector(".file-said")).toBe(region);
  fireEvent.click(button() as HTMLElement);
  expect(pressed()).toBe("false");
  expect(said()).toBe("");
  expect(bar()).toContain("+7−3");
});

test("a text that goes while it shows says the whole diff does, until it is left", () => {
  const asked = spyOn(transport, "openFile").mockImplementation(async () => {});
  apply({ type: "welcome", version: "1", distro: null });
  const stop = followOpenFile(transport);
  try {
    fireEvent.click(button() as HTMLElement);
    expect(asked.mock.calls.at(-1)).toEqual([at, "src/a.md", "head", true]);
    answer({ base: "one\n", since_seen: true });
    expect(said()).toBe(COMPARED);
    // The next list offers it no more: asked for all the same, and answered with the base.
    const { since_seen: _, ...gone } = changed;
    asked.mockClear();
    list([gone]);
    expect(asked.mock.calls.at(-1)).toEqual([at, "src/a.md", "head", true]);
    answer({ since_seen: false });
    expect(said()).toBe(GONE);
    expect(pressed()).toBe("true");
    // It is the whole diff: its counts are back.
    expect(bar()).toContain("+7−3");
    // Left, it is offered no more, and the focus stays in the file.
    fireEvent.click(button() as HTMLElement);
    expect(asked.mock.calls.at(-1)).toEqual([at, "src/a.md", "branch"]);
    expect(button()).toBeNull();
    expect(said()).toBe("");
    const view = document.querySelector(".file-view");
    expect(view?.contains(document.activeElement)).toBe(true);
  } finally {
    stop();
  }
});

test("an answer to what is no longer asked is not shown", () => {
  const base = () => s().file?.base;
  fireEvent.click(button() as HTMLElement);
  // The one asked before the click.
  answer({ base: "late\n" });
  expect(base()).toBe("zero\n");
  answer({ base: "one\n", since_seen: true });
  expect(base()).toBe("one\n");
  fireEvent.click(button() as HTMLElement);
  answer({ base: "late\n", since_seen: true });
  answer({ base: "late\n", since_seen: false });
  expect(base()).toBe("one\n");
  answer();
  expect(base()).toBe("zero\n");
});

test("the header marks the file as it was shown, and says when it changed since", () => {
  const marked = spyOn(transport, "markSeen").mockImplementation(async () => {});
  const seen = () => screen.getByRole("checkbox", { name: "Seen" });
  fireEvent.click(seen());
  expect(marked.mock.calls).toEqual([[at, "head", ["src/a.md"], true, "v"]]);
  // Refused: the box stays off, with why.
  list([changed], null, "src/a.md");
  const why = "This file changed after it was shown, so it was not marked as seen.";
  expect(said()).toStartWith(why);
  // The next lists leave it, other files' and one git could not make too.
  list([{ ...changed, added: 8 }]);
  list([], "git failed");
  expect(s().openFiles[0]?.notMarked).toBe(true);
  list([changed]);
  expect(said()).toStartWith(why);
  answer({ version: "v2" });
  fireEvent.click(seen());
  expect(marked.mock.calls.at(-1)).toEqual([at, "head", ["src/a.md"], true, "v2"]);
  const kept = { ...changed, seen: "seen", since_seen: undefined } as const;
  list([kept]);
  expect(said()).toBe("");
  // Unmarked, whatever is shown.
  fireEvent.click(seen());
  expect(marked.mock.calls.at(-1)).toEqual([at, "head", ["src/a.md"], false]);
  // Another file's is not this one's; gone from the list, nothing to say.
  list([changed], null, "src/b.md");
  expect(said()).toBe("");
  list([changed], null, "src/a.md");
  list([]);
  list([changed]);
  expect(said()).toBe("");
});

test("the version shown is the buffer's, else the text's; none when nothing is shown", () => {
  const text = s().file as FileText;
  expect(shownVersion(text, null)).toBe("v");
  const edit = startEdit(text) as EditBuffer;
  expect(shownVersion({ ...text, version: "v2" }, edit)).toBe("v");
  expect(shownVersion(text, { ...edit, version: null })).toBe("");
  // Kept over a text on disk not looked at: the one shown before it.
  expect(shownVersion(text, { ...edit, version: "v2", shown: "v" })).toBe("v");
  expect(shownVersion(text, { ...edit, version: "v2", shown: null })).toBe("");
  // Deleted: shown as gone.
  expect(shownVersion({ ...text, content: null, version: null }, null)).toBe("");
  expect(shownVersion(null, null)).toBeUndefined();
  const large = { ...text, content: null, base: null, too_large: true };
  expect(shownVersion({ ...large, version: null }, null)).toBeUndefined();
  expect(shownVersion(large, null)).toBe("v");
  expect(shownVersion({ ...text, version: null, error: "no" }, null)).toBeUndefined();
});

test("it ends when the file is marked seen again, is no longer offered, or the base is picked", () => {
  const since = () => sinceSeenShown(s());
  fireEvent.click(button() as HTMLElement);
  // Another worktree's list, or one git could not make, ends nothing.
  act(() =>
    apply({
      type: "changes",
      path: shop.path,
      base: "head",
      branch: null,
      base_error: null,
      files: [],
      added: 0,
      removed: 0,
      error: null,
    }),
  );
  list([], "git failed");
  expect(since()).toBe(true);
  list([changed]);
  expect(pressed()).toBe("true");
  list([{ ...changed, seen: "seen", since_seen: undefined }]);
  expect(button()).toBeNull();
  // Changed once more: the whole diff, and the offer.
  list([changed]);
  expect(pressed()).toBe("false");
  fireEvent.click(button() as HTMLElement);
  act(() => setDiffBase(shop.path, "head"));
  expect(pressed()).toBe("true");
  act(() => setDiffBase(at, "branch"));
  expect(pressed()).toBe("false");
});

test("the choice is each file's own", () => {
  act(() => keepFile({ worktree: at, path: "src/a.md" }));
  fireEvent.click(button() as HTMLElement);
  const other = { ...changed, path: "src/b.md" };
  list([changed, other]);
  act(() => setOpenFile({ worktree: at, path: "src/b.md" }));
  expect(pressed()).toBe("false");
  act(() => setOpenFile({ worktree: at, path: "src/a.md" }));
  expect(pressed()).toBe("true");
});

test("it is offered only on a diff there is", () => {
  const { since_seen: _, ...never } = changed;
  list([never]);
  expect(button()).toBeNull();
  list([changed]);
  answer({ content: null, base: null, binary: true });
  expect(button()).toBeNull();
  const media = { token: "t", version: "1", url: "hive-file:x" };
  answer({ media: { ...media, mime: "image/png" } });
  expect(button()).toBeNull();
  answer({ media: { ...media, mime: "text/html; charset=utf-8" } });
  expect(button()).not.toBeNull();
  // An SVG shows its diff (38.22), but only its image when it has no text.
  const svg = { path: "src/a.svg", media: { ...media, mime: "image/svg+xml" } };
  act(() => setOpenFile({ worktree: at, path: svg.path }));
  list([{ ...changed, path: svg.path }]);
  answer(svg);
  expect(button()).not.toBeNull();
  answer({ ...svg, content: null, too_large: true });
  expect(button()).toBeNull();
  act(() => setOpenFile({ worktree: at, path: changed.path }));
  list([changed]);
  answer();
  act(() => setRendered(true));
  expect(button()).toBeNull();
  act(() => setRendered(false));
  fireEvent.click(button() as HTMLElement);
  act(() => setEditing(true));
  expect(button()).toBeNull();
  expect(sinceSeenShown(s())).toBe(false);
});

test("the palette turns it on and off for the open file, with no key", () => {
  const command = () => paletteCommands(s()).find((c) => c.label.startsWith("Since I saw it"));
  expect(command()).toMatchObject({
    label: "Since I saw it: show only what changed",
    detail: "src/a.md",
  });
  expect(command()?.keys).toBeUndefined();
  act(() => command()?.run());
  expect(pressed()).toBe("true");
  expect(command()?.label).toBe("Since I saw it: show the whole diff");
  act(() => command()?.run());
  expect(pressed()).toBe("false");
  act(() => useHive.setState({ fileShown: false }));
  expect(command()).toBeUndefined();
});

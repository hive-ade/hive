import { afterEach, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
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
import { paletteCommands } from "./Palette";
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
const list = (files: ChangedFile[], error: string | null = null) =>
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
  expect(bar()).toContain("+7−3");
  expect(screen.queryByRole("status")).toBeNull();
  fireEvent.click(button() as HTMLElement);
  expect(pressed()).toBe("true");
  expect(button()?.title).toBe("Show the whole diff again");
  // The base's counts are not this diff's; nothing is said of it before it is there.
  expect(bar()).not.toContain("+7");
  expect(screen.queryByRole("status")).toBeNull();
  answer({ base: "one\n", since_seen: true });
  expect(screen.getByRole("status").textContent).toBe(
    "Compared with the file as it was when you marked it as seen.",
  );
  fireEvent.click(button() as HTMLElement);
  expect(pressed()).toBe("false");
  expect(screen.queryByRole("status")).toBeNull();
  expect(bar()).toContain("+7−3");
});

test("a text no longer kept says the whole diff shows", () => {
  fireEvent.click(button() as HTMLElement);
  answer({ since_seen: false });
  expect(screen.getByRole("status").textContent).toStartWith(
    "The file as you saw it is no longer kept: this is the whole diff.",
  );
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

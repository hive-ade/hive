import { beforeEach, expect, test } from "bun:test";
import { movedError, movedIn, movedShown } from "./moved";
import type { FileText, MovedText, ServiceMessage } from "./protocol";
import { apply } from "./reduce";
import { type HiveState, initialState, setOpenFile, setRendered, useHive } from "./store";
import { fileKey } from "./tabs";

beforeEach(() => useHive.setState(initialState, true));

const file = { worktree: "/w", path: "a.md" };
const text: FileText = {
  ...file,
  content: "b\n",
  base: "a\n",
  version: "v",
  base_version: "o",
  binary: false,
  too_large: false,
  error: null,
};
const answer: MovedText = {
  ...file,
  version: "v",
  base_version: "o",
  blocks: [{ side: "base", line: 1, lines: 3, other: { path: "b.ts", line: 1 }, changed: false }],
  error: null,
};
const s = () => useHive.getState();
const told = (more: Partial<MovedText> = {}) => apply({ type: "moved", ...answer, ...more });
const listed = (path: string) =>
  apply({
    type: "changes",
    path: "/w",
    base: "head",
    branch: null,
    base_error: null,
    added: 0,
    removed: 0,
    files: [{ path, status: "modified", old_path: null, added: 1, removed: 1, staged: null }],
    error: null,
  } satisfies ServiceMessage);

test("an answer is about the very text shown, on both its sides", () => {
  setOpenFile(file);
  expect(movedIn(s(), text)).toBeNull();
  told();
  expect(movedIn(s(), text)).toEqual(answer);
  expect(movedIn(s(), { ...text, version: "w" })).toBeNull();
  // "Since I saw it" compares with another text (37.12).
  expect(movedIn(s(), { ...text, base_version: "seen" })).toBeNull();
  expect(movedIn(s(), { ...text, path: "b.md" })).toBeNull();
  // A new file has no base: the service says null, `file` says nothing.
  const { base_version: _, ...added } = { ...text, base: null };
  expect(movedIn(s(), added)).toBeNull();
  told({ base_version: null });
  expect(movedIn(s(), added)?.blocks).toEqual(answer.blocks);
});

test("answers are kept for the files shown only, an equal one as it was", () => {
  told();
  expect(s().moved).toEqual({});
  setOpenFile(file);
  told();
  const { moved } = s();
  told();
  // Told anew, so the next one can be asked; the marks are not drawn again.
  expect(s().moved).not.toBe(moved);
  expect(s().moved[fileKey(file)]).toBe(moved[fileKey(file)] as MovedText);
  told({ blocks: [] });
  expect(s().moved[fileKey(file)]?.blocks).toEqual([]);
  // Left for another file: the next answer drops it.
  const next = { worktree: "/w", path: "b.md" };
  setOpenFile(next);
  told(next);
  expect(Object.keys(s().moved)).toEqual([fileKey(next)]);
});

test("why nothing was looked for is told for its file", () => {
  setOpenFile(file);
  expect(movedError(s(), file)).toBeNull();
  told();
  expect(movedError(s(), file)).toBeNull();
  told({ version: null, base_version: null, blocks: [], error: "more than 200 changed files" });
  expect(movedError(s(), file)).toBe("more than 200 changed files");
  expect(movedError(s(), { ...file, path: "b.md" })).toBeNull();
});

test("only a diff that shows, of a change, on a Hive of the user's own, can have moved lines", () => {
  expect(movedShown(s())).toBeNull();
  setOpenFile(file);
  expect(movedShown(s())).toBeNull();
  apply({ type: "file", ...text });
  // No change among the worktree's, or not listed yet.
  expect(movedShown(s())).toBeNull();
  listed("other.md");
  expect(movedShown(s())).toBeNull();
  listed("a.md");
  expect(movedShown(s())).toEqual(text);
  const not = (more: Partial<HiveState>) => movedShown({ ...s(), ...more });
  expect(not({ editing: true })).toBeNull();
  for (const more of [
    { since_seen: true },
    { error: "gone" },
    { binary: true },
    { too_large: true },
    { path: "b.md" },
  ]) {
    expect(not({ file: { ...text, ...more } })).toBeNull();
  }
  // The text seen is gone: the diff is the base's again.
  expect(not({ file: { ...text, since_seen: false } })).not.toBeNull();
  const link = { state: "connected", owner: "alice", shared: true };
  const you = { name: "dev", display: "Dev", role: "collaborator" };
  const links = { gpu: { ...link, you } } as unknown as HiveState["links"];
  expect(not({ host: "gpu", links })).toBeNull();
  setRendered(true);
  expect(movedShown(s())).toBeNull();
  // A table file shows as its table, not as a diff.
  const table = { worktree: "/w", path: "a.csv" };
  setOpenFile(table);
  apply({ type: "file", ...text, ...table });
  listed("a.csv");
  expect(movedShown(s())).toBeNull();
});

import { beforeEach, expect, test } from "bun:test";
import { movedIn, movedNote, movedSaid, movedShown } from "./moved";
import type { FileText, MovedText, ServiceMessage } from "./protocol";
import { apply } from "./reduce";
import {
  type HiveState,
  initialState,
  setDiffBase,
  setOpenFile,
  setRendered,
  setSinceSeen,
  useHive,
} from "./store";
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
  base: "head",
  version: "v",
  base_version: "o",
  blocks: [{ side: "base", line: 1, lines: 3, other: { path: "b.ts", line: 1 }, changed: false }],
  too_large: 0,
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

test("an answer for another base than the one picked is not shown, nor why it has none", () => {
  setOpenFile(file);
  apply({ type: "file", ...text });
  listed("a.md");
  told();
  setDiffBase("/w", { commit: { id: "c1" } });
  expect(movedIn(s(), text)).toBeNull();
  told({ base: { commit: { id: "c2" } } });
  expect(movedIn(s(), text)).toBeNull();
  told({ base: { commit: { id: "c1" } } });
  expect(movedIn(s(), text)?.blocks).toEqual(answer.blocks);
  told({ error: "git failed" });
  expect(movedNote({ ...s(), file: text })).toBeNull();
  told({ base: { commit: { id: "c1" } }, error: "git failed" });
  expect(movedNote({ ...s(), file: text })).toBe("Moved lines are not marked: git failed.");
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

/** The open file shown as its diff, a change of its worktree. */
function shown() {
  setOpenFile(file);
  apply({ type: "file", ...text });
  listed("a.md");
}

test("a diff says why nothing was looked for, or what was too large to look in", () => {
  expect(movedNote(s())).toBeNull();
  shown();
  expect(movedNote(s())).toBeNull();
  told();
  expect(movedNote(s())).toBeNull();
  told({ too_large: 1 });
  expect(movedNote(s())).toBe("1 changed file over 1 MiB was not compared for moved lines.");
  told({ too_large: 12 });
  expect(movedNote(s())).toBe("12 changed files over 1 MiB were not compared for moved lines.");
  // Of another text; and why there is no answer, whatever the text.
  told({ too_large: 1, version: "w" });
  expect(movedNote(s())).toBeNull();
  told({ version: null, base_version: null, blocks: [], error: "more than 200 changed files" });
  expect(movedNote(s())).toBe("Moved lines are not marked: more than 200 changed files.");
  // Only on the diff that marks them.
  expect(movedNote({ ...s(), editing: true })).toBeNull();
});

test("going to a block's other end tells what it did to that file, until another opens", () => {
  shown();
  const go = (what: "whole" | "edits") => useHive.setState({ movedSaid: { ...file, what } });
  expect(movedSaid(s())).toBeNull();
  go("whole");
  expect(movedSaid(s())).toBe("The whole diff is shown again, for the moved lines.");
  expect(movedSaid({ ...s(), editing: true })).toBeNull();
  expect(movedSaid({ ...s(), openFile: { ...file, path: "b.md" } })).toBeNull();
  expect(movedSaid({ ...s(), openFile: null })).toBeNull();
  setSinceSeen(true);
  expect(s().movedSaid).toBeNull();
  go("edits");
  expect(movedSaid(s())).toBeNull();
  expect(movedSaid({ ...s(), editing: true })).toBe(
    "The moved lines are not shown: this file has unsaved edits.",
  );
  setOpenFile(file);
  expect(s().movedSaid).toBeNull();
  go("whole");
  setOpenFile(null);
  expect(s().movedSaid).toBeNull();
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

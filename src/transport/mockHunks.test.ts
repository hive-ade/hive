import { expect, test } from "bun:test";
import type { FileHunks, HunkAction } from "../hunks";
import type { ChangedFile, FileText, ServiceMessage } from "../protocol";
import { createMockHunks, MOCK_MOVED } from "./mockHunks";

/** A fake worktree `/w` with `a.ts`: its texts in `HEAD` and on disk. */
function setup(base: string | null, content: string | null, staged: ChangedFile["staged"] = "no") {
  const disk = { base, content };
  const sent: ServiceMessage[] = [];
  const files: Record<string, ChangedFile[]> = {
    "/w": [
      { path: "a.ts", status: "modified", old_path: null, added: 1, removed: 1, staged },
      { path: "b.ts", status: "modified", old_path: null, added: 1, removed: 1, staged: "no" },
    ],
  };
  const changed: string[] = [];
  const read = (worktree: string, path: string) =>
    ({ worktree, path, ...disk, version: disk.content }) as FileText;
  const busy = { why: null as string | null };
  const mock = createMockHunks(
    (m) => sent.push(m),
    read,
    files,
    (worktree) => changed.push(worktree),
    {
      why: () => busy.why,
      write: (_, __, text) => {
        disk.content = text;
      },
    },
  );
  const last = () => sent.at(-1) as FileHunks & { type: string };
  const shown = () =>
    last().hunks.map(
      (h) => `${h.line} +${h.added} -${h.removed}${h.staged ? " s" : ""}${h.whole ? " w" : ""}`,
    );
  const act = async (action: HunkAction, id: number) => {
    const { version, index } = last();
    await mock.applyHunk("/w", "a.ts", { action, id, version, index });
  };
  const listed = async () => {
    await mock.listHunks("/w", "a.ts");
    return shown();
  };
  return {
    mock,
    disk,
    busy,
    last,
    shown,
    act,
    listed,
    changed,
    state: () => files["/w"]?.[0]?.staged,
  };
}

test("each change is staged and unstaged alone, at its line on disk", async () => {
  const w = setup("1\n2\n3\n4\n", "0\n1\n2\n3\nfour\n5\n");
  expect(await w.listed()).toEqual(["1 +1 -0", "5 +2 -1"]);
  expect(w.last()).toMatchObject({ worktree: "/w", path: "a.ts", note: null, failed: null });
  await w.act("stage", 1);
  // One line lower than in the index, whose text has no new first line.
  expect(w.shown()).toEqual(["1 +1 -0", "5 +2 -1 s"]);
  expect([w.state(), w.changed]).toEqual(["partly", ["/w"]]);
  await w.act("stage", 0);
  expect([w.shown(), w.state()]).toEqual([["1 +1 -0 s", "5 +2 -1 s"], "yes"]);
  await w.act("unstage", 1);
  await w.act("unstage", 0);
  expect([w.shown(), w.state()]).toEqual([["1 +1 -0", "5 +2 -1"], "no"]);
});

test("what moved is refused, and a file staged whole is staged by change no more", async () => {
  const w = setup("1\n", "one\n");
  await w.listed();
  await w.act("unstage", 0);
  expect(w.last().failed).toBe(MOCK_MOVED);
  await w.act("stage", 7);
  expect(w.last().failed).toBe(MOCK_MOVED);
  const { version, index } = w.last();
  w.disk.content = "uno\n";
  await w.mock.applyHunk("/w", "a.ts", { action: "stage", id: 0, version, index });
  expect([w.last().failed, w.changed]).toEqual([MOCK_MOVED, []]);
  await w.act("stage", 0);
  expect(w.last()).toMatchObject({ failed: null, hunks: [{ staged: true }] });
  // Changed again since: one change staged and another not, on one line.
  w.disk.content = "dos\n";
  expect(await w.listed()).toEqual(["1 +1 -1 s", "1 +1 -1"]);
  w.mock.forget("/w", ["a.ts"]);
  expect(await w.listed()).toEqual(["1 +1 -1 s"]);
});

test("a new and a deleted file are one change; a file staged whole has its changes staged", async () => {
  const added = setup(null, "1\n2");
  expect(await added.listed()).toEqual(["1 +2 -0 w"]);
  await added.act("stage", 0);
  expect([added.shown(), added.state()]).toEqual([["1 +2 -0 s w"], "yes"]);
  const gone = setup("1\n", null, "yes");
  expect(await gone.listed()).toEqual(["1 +0 -1 s w"]);
  await gone.act("unstage", 0);
  expect([gone.shown(), gone.state()]).toEqual([["1 +0 -1 w"], "no"]);
  expect(await setup("1\n", "one\n", "yes").listed()).toEqual(["1 +1 -1 s"]);
});

test("a worktree without changes answers too", async () => {
  const w = setup("1\n", "1\n");
  await w.mock.listHunks("/other", "a.ts");
  expect(w.shown()).toEqual([]);
});

test("a change is discarded, and put back unless the file changed since", async () => {
  const w = setup("1\n2\n3\n", "one\n2\n");
  await w.listed();
  w.busy.why = "An agent works";
  await w.act("discard", 0);
  expect([w.last().failed, w.last().save]).toEqual(["An agent works", null]);
  w.busy.why = null;
  await w.act("discard", 0);
  expect([w.disk.content, w.shown(), w.last().failed]).toEqual(["1\n2\n", ["3 +0 -1"], null]);
  const { save } = w.last();
  await w.act("discard", 0);
  expect(w.disk.content).toBe("1\n2\n3\n");
  const second = w.last().save as number;
  expect(w.mock.undo("/w", 1)).toBe(false);
  expect(w.mock.undo("/w", save as number)).toBe(true);
  expect(w.last()).toMatchObject({ type: "restored", save: null, files: 0, undone: true });
  for (const id of [second, save as number]) expect(w.mock.undo("/w", id)).toBe(true);
  expect(w.last()).toMatchObject({ type: "restored", path: "/w", files: 1, error: null });
  expect([w.disk.content, w.changed.length]).toEqual(["one\n2\n", 4]);
  // A new file is not a change in one.
  const added = setup(null, "1\n");
  await added.listed();
  await added.act("discard", 0);
  expect([added.last().failed, added.disk.content]).toEqual([MOCK_MOVED, "1\n"]);
});

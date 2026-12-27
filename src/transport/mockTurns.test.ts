import { expect, test } from "bun:test";
import type { ChangedFile, FileStatus, ServiceMessage } from "../protocol";
import { MOCK_HISTORY, MOCK_KEPT, mockTurns } from "./mockTurns";

const FROM = { turn: { session: "mock-turn-1", n: 3 } };
const file = (path: string, status: FileStatus): ChangedFile =>
  ({ path, status, added: 1, removed: 0 }) as ChangedFile;

function service() {
  const sent: ServiceMessage[] = [];
  const resent: string[] = [];
  const changed: Record<string, ChangedFile[]> = {
    "/w": [file("a", "modified"), file("b", "untracked"), file("c", "deleted")],
  };
  const state = { why: null as string | null };
  const turns = mockTurns(
    (m) => void sent.push(m),
    changed,
    (path) => (changed[path] ?? []).filter((f) => f.path !== "a"),
    (path) => void resent.push(path),
    () => state.why,
  );
  const last = () => sent.splice(0).at(-1);
  const plan = async (from: Parameters<typeof turns.planRestore>[1], of: string | null = null) => {
    await turns.planRestore("/w", from, of);
    const m = last();
    if (m?.type !== "restore_plan") throw new Error("no plan");
    return m;
  };
  return { ...turns, changed, resent, state, last, plan };
}

test("a restore changes what its plan listed, and its undo brings that back", async () => {
  const { restore, undoRestore, listTurns, changed, resent, last, plan } = service();
  await listTurns("/w");
  expect(last()).toEqual({
    type: "turns",
    path: "/w",
    turns: MOCK_HISTORY,
    saves: [],
    error: null,
  });
  const whole = await plan(FROM);
  expect(whole.files).toEqual([
    { path: "b", change: "delete" },
    { path: "c", change: "bring_back" },
  ]);
  expect([whole.kept, whole.error]).toEqual([MOCK_KEPT, null]);
  const one = await plan(FROM, "b");
  expect([one.files, one.kept]).toEqual([[{ path: "b", change: "delete" }], []]);
  // The plan of the whole is not the one file's.
  await restore("/w", FROM, "b", whole.token);
  expect(last()).toMatchObject({ save: null, error: expect.stringContaining("changed since") });
  await restore("/w", FROM, "b", one.token);
  const done = last();
  if (done?.type !== "restored" || done.save === null) throw new Error("not restored");
  expect([done.files, done.undone, done.error]).toEqual([1, false, null]);
  expect(changed["/w"]?.map((f) => f.path)).toEqual(["a", "c"]);
  await undoRestore("/w", done.save);
  expect(last()).toMatchObject({ files: 1, undone: true, error: null });
  expect(changed["/w"]?.map((f) => f.path)).toEqual(["a", "b", "c"]);
  expect(resent).toEqual(["/w", "/w"]);
  await listTurns("/w");
  expect(last()).toMatchObject({
    saves: [{ undo: true, files: { paths: ["b"], total: 1 } }, { undo: false }],
  });
  // What a restore replaced is itself a place to restore from.
  await restore("/w", FROM, "b", (await plan(FROM, "b")).token);
  const again = last();
  if (again?.type !== "restored" || again.save === null) throw new Error("not restored");
  const back = await plan({ save: { id: again.save } });
  expect([back.files, back.kept]).toEqual([[{ path: "b", change: "delete" }], []]);
  await restore("/w", { save: { id: again.save } }, null, back.token);
  expect(changed["/w"]?.map((f) => f.path)).toEqual(["a", "b", "c"]);
});

test("nothing is restored while refused, nor from what is no longer kept", async () => {
  const { restore, undoRestore, state, last, plan } = service();
  await undoRestore("/w", 1);
  expect(last()).toMatchObject({
    save: null,
    undone: true,
    error: expect.stringContaining("kept"),
  });
  expect((await plan({ save: { id: 1 } })).files).toEqual([]);
  state.why = "An agent works";
  expect(await plan(FROM)).toMatchObject({ files: [], kept: [], token: "", error: state.why });
  await restore("/w", FROM, null, "");
  expect(last()).toMatchObject({ save: null, undone: false, error: state.why });
  await undoRestore("/w", 1);
  expect(last()).toMatchObject({ save: null, undone: true, error: state.why });
  // A worktree with no list of changes yet.
  state.why = null;
  const none = service();
  await none.planRestore("/x", FROM, null);
  expect(none.last()).toMatchObject({ files: [] });
});

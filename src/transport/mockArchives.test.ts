import { expect, test } from "bun:test";
import type { ArchiveRisk, ServiceMessage, Worktree } from "../protocol";
import { MOCK_NOT_KEPT, mockArchives } from "./mockArchives";

const SHOP = "/home/user/projects/shop";
const wt = (name: string, over: Partial<Worktree> = {}): Worktree => ({
  id: `${SHOP}/${name}`,
  path: `${SHOP}/${name}`,
  name,
  branch: `worktree-${name}`,
  main: false,
  claude: true,
  status: null,
  ...over,
});

function service() {
  const sent: ServiceMessage[] = [];
  const status = {
    changes: 3,
    added: 0,
    removed: 0,
    ahead: 1,
    behind: 0,
    merged: false,
    last_commit_ms: 0,
  };
  let worktrees = [
    wt("main", { main: true }),
    wt("w", { status }),
    wt("merged", { status: { ...status, merged: true } }),
    wt("busy", { status }),
  ];
  const session = { id: "s-1", title: "Fix it" };
  const archives = mockArchives((m) => void sent.push(m), {
    refused: (path) => (path.endsWith("/main") ? "it is the main one" : null),
    inUse: (path) => (path.endsWith("/busy") ? "in use by fish (1)" : null),
    worktree: (path) => worktrees.find((w) => w.path === path),
    project: (id) => (id === SHOP ? { worktrees } : undefined),
    owner: () => SHOP,
    session: (path) => (path.endsWith("/w") ? session : undefined),
    remove: (path) => {
      worktrees = worktrees.filter((w) => w.path !== path);
    },
    add: (_, made) => {
      worktrees = [...worktrees, made];
    },
  });
  const last = <T extends ServiceMessage["type"]>(type: T) => {
    const found = sent
      .splice(0)
      .filter((m) => m.type === type)
      .at(-1);
    if (!found) throw new Error(`no ${type}`);
    return found as Extract<ServiceMessage, { type: T }>;
  };
  /** What was sent since the last look, taken. */
  const taken = () => sent.splice(0);
  const plan = async (name: string) => {
    await archives.planArchive(`${SHOP}/${name}`);
    return last("archive_plan");
  };
  const archive = async (name: string, accepted: ArchiveRisk[] = []) => {
    await archives.archiveWorktree(`${SHOP}/${name}`, (await plan(name)).token, accepted);
  };
  const back = async (id: number) => {
    await archives.planArchiveRestore(id);
    return last("archive_restore_plan");
  };
  return { ...archives, last, taken, plan, archive, back, add: (w: Worktree) => worktrees.push(w) };
}

test("a worktree is archived as its plan says, and comes back as it was", async () => {
  const s = service();
  const plan = await s.plan("w");
  expect(plan).toMatchObject({ changed: 3, branch: "worktree-w", session: "Fix it", error: null });
  expect(plan.not_kept).toEqual(MOCK_NOT_KEPT);
  await s.archiveWorktree(`${SHOP}/w`, "another", []);
  const refused = s.last("archive_worktree_failed");
  expect(refused.message).toContain("changed since the list was made");
  expect(refused.risk).toBeNull();
  await s.archive("w");
  const [first] = s.last("archives").archives;
  expect(first).toMatchObject({ name: "w", project: SHOP, session: "Fix it", restored_ms: null });
  const back = await s.back(first?.id as number);
  expect(back).toMatchObject({ path: `${SHOP}/w`, branch: "worktree-w", resume: "s-1", notes: [] });
  await s.restoreArchive(back.id, back.path, "another");
  expect(s.last("archive_failed").message).toContain("look again");
  await s.restoreArchive(back.id, back.path, back.branch);
  expect(s.last("archives").archives[0]?.restored_ms).toBeGreaterThan(0);
  // Again: its folder and its branch are taken now.
  const again = await s.back(back.id);
  expect(again).toMatchObject({
    path: `${SHOP}/w-restored`,
    branch: "worktree-w-restored",
    resume: null,
  });
  expect(again.notes).toHaveLength(2);
  await s.deleteArchive(back.id);
  expect(s.last("archives").archives.map((a) => a.id)).not.toContain(back.id);
  expect((await s.back(back.id)).error).toBe("This archive is no longer there");
  await s.restoreArchive(back.id, back.path, back.branch);
  expect(s.last("archive_failed").message).toBe("This archive is no longer there");
});

test("the main worktree is refused, one in use unless accepted; one with nothing to say is bare", async () => {
  const s = service();
  const refused = await s.plan("main");
  expect(refused).toMatchObject({ error: "it is the main one", changed: 0, branch: null });
  expect(refused.not_kept).toEqual([]);
  await s.archive("busy");
  expect(s.last("archive_worktree_failed")).toMatchObject({
    message: "in use by fish (1)",
    risk: "running",
  });
  await s.archive("busy", ["running"]);
  expect(s.last("archives").archives[0]).toMatchObject({ name: "busy", session: null });
  s.add(wt("bare", { branch: null }));
  expect(await s.plan("bare")).toMatchObject({ changed: 0, branch: null, session: null });
  await s.archive("bare");
  const [bare] = s.last("archives").archives;
  expect(bare).toMatchObject({ changed: 0, branch: null });
  expect((await s.back(bare?.id as number)).notes[0]).toStartWith("It was on no branch");
});

test("one from the start is of a project no longer followed", async () => {
  const s = service();
  await s.listArchives();
  const [, gone] = s.last("archives").archives;
  const back = await s.back(gone?.id as number);
  expect(back.error).toBe("/home/user/projects/gone is not a followed project");
});

test("each linked worktree is measured; one not merged with nothing in it is idle", async () => {
  const s = service();
  await s.measureWorktrees(SHOP);
  const uses = s.taken().flatMap((m) => (m.type === "worktree_use" ? [m] : []));
  expect(uses.map((u) => [u.path.slice(SHOP.length + 1), u.idle, u.partial])).toEqual([
    ["w", true, false],
    ["merged", false, true],
    ["busy", false, false],
  ]);
  await s.measureWorktrees("/none");
  expect(s.taken()).toEqual([]);
  await s.stopMeasuring();
});

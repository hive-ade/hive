import { afterEach, expect, test } from "bun:test";
import { notice, noticeKind } from "../test/notice";
import type { Archive, ArchivePlan, ArchiveRestorePlan } from "./protocol";
import { apply } from "./reduce";
import { type Archiving, initialState, useHive } from "./store";
import { MOCK_REPOS } from "./transport/mock";

afterEach(() => useHive.setState(initialState, true));

const [shop] = MOCK_REPOS;
const [main, login] = shop.worktrees;
const W = login.path;
const archiving = () => useHive.getState().archiving;
const set = (part: Partial<Archiving>) =>
  useHive.setState((s) => ({ archiving: { ...s.archiving, ...part } }));

const PLAN: ArchivePlan = {
  path: W,
  changed: 2,
  branch: "b",
  session: null,
  not_kept: [],
  more: 0,
  notes: [],
  token: "t",
  error: null,
};
const BACK: ArchiveRestorePlan = {
  id: 7,
  path: W,
  branch: "b",
  resume: null,
  notes: [],
  error: null,
};
const asked = { path: W, name: "fix-login", plan: null, busy: false, refused: null, risks: [] };
const back = { id: 7, name: "fix-login", plan: null, busy: false, refused: null };

test("a plan is of the dialog that asked, until it is agreed to", () => {
  apply({ type: "archive_plan", ...PLAN });
  apply({ type: "archive_restore_plan", ...BACK });
  expect([archiving().asked, archiving().back]).toEqual([null, null]);
  set({ asked, back });
  apply({ type: "archive_plan", ...PLAN, path: "/other" });
  apply({ type: "archive_restore_plan", ...BACK, id: 8 });
  expect([archiving().asked?.plan, archiving().back?.plan]).toEqual([null, null]);
  apply({ type: "archive_plan", ...PLAN });
  apply({ type: "archive_restore_plan", ...BACK });
  expect([archiving().asked?.plan, archiving().back?.plan]).toEqual([PLAN, BACK]);
  set({ asked: { ...asked, plan: PLAN, busy: true }, back: { ...back, plan: BACK, busy: true } });
  apply({ type: "archive_plan", ...PLAN, token: "late" });
  apply({ type: "archive_restore_plan", ...BACK, path: "/late" });
  expect([archiving().asked?.plan, archiving().back?.plan]).toEqual([PLAN, BACK]);
});

test("an archived worktree closes its dialog and says where it is; another removal says nothing", () => {
  apply({ type: "projects", projects: [shop] });
  const project = { ...shop, worktrees: [main] };
  set({ asked: { ...asked, plan: PLAN } });
  useHive.setState({ modal: "archive-worktree", modalWorktree: W });
  // Removed by something else while the dialog asks: there is nothing left to archive.
  apply({ type: "worktree_removed", project, path: W });
  expect([useHive.getState().modal, useHive.getState().notices]).toEqual([null, []]);
  set({ asked: { ...asked, plan: PLAN, busy: true } });
  useHive.setState({ modal: "archive-worktree", modalWorktree: W });
  apply({ type: "worktree_removed", project, path: W });
  expect([notice(), noticeKind()]).toEqual([
    "Archived fix-login. “Archived worktrees…” in the project's menu brings it back.",
    "info",
  ]);
  // One sentence: a detail must end the text, or the toast cuts it (38.15).
  expect(useHive.getState().notices.at(-1)?.detail).toBeUndefined();
  expect([useHive.getState().modal, archiving().asked]).toEqual([null, null]);
});

test("a refusal says why and asks for the plan again", () => {
  set({ asked: { ...asked, plan: PLAN } });
  const risk = "running";
  apply({ type: "archive_worktree_failed", path: W, message: "an earlier one's", risk });
  expect(archiving().asked).toEqual({ ...asked, plan: PLAN });
  set({ asked: { ...asked, plan: PLAN, busy: true } });
  apply({ type: "archive_worktree_failed", path: "/other", message: "another's", risk });
  apply({ type: "remove_worktree_failed", path: W, message: "a removal's" });
  expect(archiving().asked?.busy).toBe(true);
  apply({ type: "archive_worktree_failed", path: W, message: "in use by fish (1)", risk });
  expect(archiving().asked).toEqual({ ...asked, refused: "in use by fish (1)", risks: [risk] });
});

test("a restore's failure goes to its dialog, a delete's to the list", () => {
  apply({ type: "archive_failed", id: 7, message: "gone" });
  expect(archiving().failure).toBe("gone");
  set({ failure: null, back: { ...back, plan: BACK } });
  apply({ type: "archive_failed", id: 7, message: "still a delete's" });
  expect([archiving().failure, archiving().back?.refused]).toEqual(["still a delete's", null]);
  set({ failure: null, back: { ...back, plan: BACK, busy: true } });
  apply({ type: "archive_failed", id: 7, message: "taken" });
  expect([archiving().failure, archiving().back]).toEqual([null, { ...back, refused: "taken" }]);
});

test("the list and each measured worktree are kept as they come", () => {
  const archive = { id: 7, name: "w" } as Archive;
  apply({ type: "archives", archives: [archive], error: "e" });
  expect(archiving().list).toEqual({ archives: [archive], error: "e" });
  const use = { bytes: 9, partial: false, last_use_ms: 1, idle: true };
  apply({ type: "worktree_use", path: "/a", ...use });
  apply({ type: "worktree_use", path: "/b", ...use, idle: false });
  expect(Object.values(archiving().uses).map((u) => [u.path, u.idle])).toEqual([
    ["/a", true],
    ["/b", false],
  ]);
});

test("what a lost connection never answers can be asked for again", () => {
  const welcome = { type: "welcome", version: "0.1.0", distro: null } as const;
  set({ asked: { ...asked, plan: PLAN }, back: { ...back, plan: BACK } });
  const before = archiving();
  apply(welcome);
  expect(archiving()).toEqual(before);
  set({ asked: { ...asked, plan: PLAN, busy: true } });
  apply(welcome);
  expect(archiving().asked).toMatchObject({ plan: null, busy: false });
  expect(archiving().asked?.refused).toContain("if it was archived");
  expect(archiving().back).toEqual({ ...back, plan: BACK });
  set({ back: { ...back, plan: BACK, busy: true } });
  apply(welcome);
  expect(archiving().back).toMatchObject({ plan: null, busy: false });
  expect(archiving().back?.refused).toContain("if it came back");
});

import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { notice, noticeKind } from "../test/notice";
import {
  archiveFacts,
  askBack,
  askDelete,
  cameBack,
  confirmArchive,
  confirmBack,
  diskText,
  filesText,
  openArchive,
  openArchives,
} from "./archives";
import type { Archive, ArchiveRisk } from "./protocol";
import { apply } from "./reduce";
import { initialState, useHive } from "./store";
import * as terminals from "./terminals";
import { transport } from "./transport";
import { MOCK_REPOS } from "./transport/mock";

afterEach(() => {
  mock.restore();
  useHive.setState(initialState, true);
});

const DAY = 86_400_000;
const noticeDetail = () => useHive.getState().notices.at(-1)?.detail;
const [shop] = MOCK_REPOS;
const login = shop.worktrees[1];
const s = () => useHive.getState();
const ARCHIVE: Archive = {
  id: 7,
  project: shop.id,
  path: login.path,
  name: "fix-login",
  branch: "worktree-fix-login",
  session: null,
  changed: 1,
  archived_ms: Date.now() - 3 * DAY,
  restored_ms: null,
  bytes: 5 * 1024 * 1024,
};
const PLAN = { changed: 0, branch: null, session: null, not_kept: [], more: 0, notes: [] };

test("an archive goes on only as its plan says; past what it was refused for only when told so", async () => {
  const sent = spyOn(transport, "archiveWorktree").mockResolvedValue();
  confirmArchive();
  apply({ type: "projects", projects: [shop] });
  openArchive(login.path);
  expect([s().modal, s().modalWorktree, s().archiving.asked?.name]).toEqual([
    "archive-worktree",
    login.path,
    "fix-login",
  ]);
  const plan = (error: string | null) =>
    apply({ type: "archive_plan", path: login.path, ...PLAN, token: "t", error });
  confirmArchive();
  plan("locked");
  confirmArchive();
  expect(sent).not.toHaveBeenCalled();
  plan(null);
  confirmArchive();
  confirmArchive();
  expect(sent.mock.calls).toEqual([[login.path, "t", []]]);
  const refuse = (message: string, risk: ArchiveRisk | null) => {
    apply({ type: "archive_worktree_failed", path: login.path, message, risk });
    plan(null);
    confirmArchive();
  };
  // Nothing the user may go past: asked again as it is.
  refuse("What is not kept changed", null);
  refuse("in use", "running");
  // The script's failure is another thing to agree to; said again, it is one still.
  refuse("the archive script failed", "script");
  refuse("the archive script failed again", "script");
  refuse("a merge is in progress", null);
  expect(sent.mock.calls.map(([, , accepted]) => accepted)).toEqual([
    [],
    [],
    ["running"],
    ["running", "script"],
    ["running", "script"],
    ["running", "script"],
  ]);
  // Not sent at all: it can be tried again.
  apply({ type: "archive_worktree_failed", path: login.path, message: "in use", risk: null });
  plan(null);
  sent.mockRejectedValue("no service");
  confirmArchive();
  await Promise.resolve();
  await Promise.resolve();
  expect(s().archiving.asked).toMatchObject({ busy: false, refused: "no service" });
  // One no longer listed is named by its path.
  openArchive("/gone");
  expect(s().archiving.asked?.name).toBe("/gone");
});

test("a restore goes on only as its plan says", async () => {
  const sent = spyOn(transport, "restoreArchive").mockResolvedValue();
  confirmBack();
  askBack(ARCHIVE);
  expect(s().modal).toBe("restore-archive");
  const plan = (error: string | null) =>
    apply({
      type: "archive_restore_plan",
      id: 7,
      path: "/w",
      branch: "b",
      resume: null,
      notes: [],
      error,
    });
  confirmBack();
  plan("gone");
  confirmBack();
  expect(sent).not.toHaveBeenCalled();
  plan(null);
  confirmBack();
  confirmBack();
  expect(sent.mock.calls).toEqual([[7, "/w", "b"]]);
  apply({ type: "archive_failed", id: 7, message: "changed" });
  plan(null);
  sent.mockRejectedValue("no service");
  confirmBack();
  await Promise.resolve();
  await Promise.resolve();
  expect(s().archiving.back).toMatchObject({ busy: false, refused: "no service" });
});

test("a restored worktree is shown and its session typed, never sent (D36.2)", async () => {
  const resumed = spyOn(terminals, "resumeTerminal").mockResolvedValue(1);
  apply({ type: "projects", projects: [shop] });
  askBack(ARCHIVE);
  const plan = { id: 7, path: login.path, branch: null, notes: [], error: null };
  cameBack({ ...plan, resume: null }, "fix-login", []);
  expect([s().modal, s().archiving.back, s().selection]).toEqual([null, null, login.path]);
  expect([notice(), noticeKind()]).toEqual(["Restored fix-login", "info"]);
  expect(resumed).not.toHaveBeenCalled();
  cameBack({ ...plan, resume: "s-1" }, "fix-login", ["copied .env", "and more"]);
  expect(noticeDetail()).toBe("copied .env\nand more");
  expect(resumed.mock.calls).toEqual([[{ id: "s-1", fork: false, typed: true, cwd: login.path }]]);
  const refused = spyOn(terminals, "resumeRefused");
  for (const [is, why] of [
    [true, "it is gone"],
    [false, "Error: it is gone"],
  ] as const) {
    refused.mockReturnValue(is);
    resumed.mockRejectedValue(new Error("it is gone"));
    cameBack({ ...plan, resume: "s-1" }, "fix-login", []);
    await Promise.resolve();
    await Promise.resolve();
    expect([notice(), noticeDetail()]).toEqual([
      `Cannot resume the session in ${login.path}: ${why}`,
      why,
    ]);
  }
});

test("a delete asks first and goes back to the list", () => {
  const sent = spyOn(transport, "deleteArchive").mockResolvedValue();
  apply({ type: "archive_failed", id: 7, message: "old" });
  openArchives();
  expect([s().modal, s().archiving.failure]).toEqual(["archives", null]);
  askDelete(ARCHIVE);
  expect([s().modal, s().question?.back]).toEqual(["confirm", "archives"]);
  expect(s().question?.text).toBe(
    "The archive of fix-login with its 1 file not committed is deleted for good, and so are its commits that no branch has.",
  );
  s().question?.run();
  expect(sent.mock.calls).toEqual([[7]]);
  askDelete({ ...ARCHIVE, changed: 0 });
  expect(s().question?.text).toStartWith("The archive of fix-login is deleted for good");
});

test("what a row says of an archive, and of a measured worktree", () => {
  expect(archiveFacts(ARCHIVE, "shop")).toBe(
    "shop · worktree-fix-login · archived 3d ago · 1 file not committed · 5 MB",
  );
  const back = { ...ARCHIVE, branch: null, changed: 0, restored_ms: Date.now() - DAY, bytes: 10 };
  expect(archiveFacts(back, "shop")).toBe(
    "shop · no branch · archived 3d ago · restored 1d ago · <1 MB",
  );
  expect(filesText(2)).toBe("2 files");
  const use = { path: "/w", bytes: 5 * 1024 * 1024, last_use_ms: Date.now() - DAY, idle: false };
  expect(diskText({ ...use, partial: false })).toBe("5 MB · used 1d ago");
  expect(diskText({ ...use, partial: true })).toBe("at least 5 MB · used 1d ago");
});

import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { App } from "../App";
import { askBack, openArchive, openArchives } from "../archives";
import type { Archive, ArchivePlan, ArchiveRestorePlan } from "../protocol";
import { apply } from "../reduce";
import { initialState, useHive } from "../store";
import * as terminals from "../terminals";
import { transport } from "../transport";
import { MOCK_REPOS } from "../transport/mock";
import { ArchiveDialog, RestoreArchiveDialog } from "./ArchiveDialogs";

afterEach(() => {
  cleanup();
  mock.restore();
  useHive.setState(initialState, true);
});

const [shop] = MOCK_REPOS;
const login = shop.worktrees[1];
const W = login.path;
const s = () => useHive.getState();
const dialog = () => screen.getByRole("dialog");
const text = () => dialog().textContent ?? "";
const button = (name: string | RegExp) =>
  within(dialog()).getByRole("button", { name }) as HTMLButtonElement;
const alerts = () =>
  within(dialog())
    .queryAllByRole("alert")
    .map((a) => a.textContent);
const said = () => within(dialog()).getByRole("status").textContent;

function show(open: () => void) {
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop] }));
  act(open);
}
const planned = (over: Partial<ArchivePlan> = {}) =>
  act(() =>
    apply({
      type: "archive_plan",
      path: W,
      changed: 0,
      branch: "b",
      session: null,
      not_kept: [],
      more: 0,
      notes: [],
      token: "t",
      error: null,
      ...over,
    }),
  );

test("all that is not kept is named before a worktree is archived", () => {
  const plan = spyOn(transport, "planArchive").mockResolvedValue();
  const sent = spyOn(transport, "archiveWorktree").mockResolvedValue();
  show(() => openArchive(W));
  expect(plan.mock.calls).toEqual([[W]]);
  expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("Archive worktree");
  expect(dialog().querySelector(".dialog-subject")?.textContent).toBe("fix-login");
  expect([said(), button(/^Archive/).disabled]).toEqual(["Looking at what it has…", true]);
  // It removes a folder: it opens on Cancel.
  expect(document.activeElement?.textContent).toBe("Cancel");
  planned({
    changed: 2,
    session: "Fix it",
    not_kept: [
      { path: "target/", why: "git ignores it" },
      { path: "lib/sub", why: "a repository of its own" },
    ],
    more: 12,
    notes: ["Its sparse checkout is not kept"],
  });
  expect(said()).toBe("Kept: 2 files not committed, the branch b, and the session “Fix it”.");
  expect(text()).toContain("Files git ignores are not kept. These are lost:");
  const lost = within(screen.getByRole("region", { name: "Not kept" }));
  expect(lost.getAllByRole("listitem").map((i) => i.textContent)).toEqual([
    "target/git ignores it",
    "lib/suba repository of its own",
    "and 12 more",
  ]);
  expect(text()).toContain("Its sparse checkout is not kept");
  fireEvent.click(button(/^Archive/));
  expect(sent.mock.calls).toEqual([[W, "t", []]]);
  expect([button(/^Archiving…/).disabled, button("Cancel").disabled]).toEqual([true, true]);
});

test("a refused archive says why, looks again and offers to go on anyway", () => {
  const plan = spyOn(transport, "planArchive").mockResolvedValue();
  const sent = spyOn(transport, "archiveWorktree").mockResolvedValue();
  show(() => openArchive(W));
  planned({ branch: null });
  expect(said()).toBe("Kept: no changes, the commit it is on.");
  expect(text()).toContain("Files git ignores are not kept: it has none now.");
  expect(screen.queryByRole("region", { name: "Not kept" })).toBeNull();
  fireEvent.click(button(/^Archive/));
  const refuse = (message: string, risk: "running" | null) =>
    act(() => apply({ type: "archive_worktree_failed", path: W, message, risk }));
  refuse("What is not kept changed", null);
  planned();
  // Nothing to go past: only asked again.
  expect(screen.queryByRole("button", { name: "Archive anyway" })).toBeNull();
  fireEvent.click(button(/^Archive/));
  refuse("in use by fish (1)", "running");
  expect(alerts()).toEqual(["in use by fish (1)"]);
  expect(plan).toHaveBeenCalledTimes(3);
  expect(document.activeElement?.textContent).toBe("Cancel");
  planned();
  fireEvent.click(button("Archive anyway"));
  expect(sent.mock.calls[2]).toEqual([W, "t", ["running"]]);
  refuse("A merge is in progress", null);
  // The new plan is refused for the same: it is said once.
  planned({ error: "A merge is in progress" });
  expect(alerts()).toEqual(["A merge is in progress"]);
  expect([said(), button("Archive anyway").disabled]).toEqual(["", true]);
  fireEvent.click(button("Cancel"));
  expect(s().modal).toBeNull();
});

test("a dialog with nothing asked shows nothing", () => {
  render(<ArchiveDialog />);
  render(<RestoreArchiveDialog />);
  expect(screen.queryByRole("dialog")).toBeNull();
});

const ARCHIVE: Archive = {
  id: 7,
  project: shop.id,
  path: W,
  name: "fix-login",
  branch: "worktree-fix-login",
  session: "Fix it",
  changed: 0,
  archived_ms: Date.now(),
  restored_ms: null,
  bytes: 3 * 1024 * 1024,
};

test("the archives are listed with their size, to restore or delete", () => {
  const list = spyOn(transport, "listArchives").mockResolvedValue();
  spyOn(transport, "planArchiveRestore").mockResolvedValue();
  const deleted = spyOn(transport, "deleteArchive").mockResolvedValue();
  show(openArchives);
  expect(list).toHaveBeenCalledTimes(1);
  expect(said()).toBe("Loading…");
  act(() => apply({ type: "archives", archives: [], error: null }));
  expect(text()).toContain("No archived worktrees. “Archive…” in a worktree's menu saves it here");
  const other = { ...ARCHIVE, id: 6, project: "/x/gone", name: "spike", session: null };
  act(() => apply({ type: "archives", archives: [ARCHIVE, other], error: "/a/5: broken" }));
  expect(alerts()).toEqual(["Some cannot be read:\n/a/5: broken"]);
  const rows = within(dialog())
    .getAllByRole("listitem")
    .map((r) => r.querySelector(".archive-main")?.textContent);
  expect(rows).toEqual([
    "fix-loginshop · worktree-fix-login · archived now · 3 MBFix it",
    "spikegone · worktree-fix-login · archived now · 3 MB",
  ]);
  expect(text()).toContain("2 archived · 6 MB on disk");
  // Deleting asks first, and goes back to the list either way.
  fireEvent.click(button("Delete the archive of spike…"));
  fireEvent.click(button("Cancel"));
  expect([s().modal, deleted.mock.calls.length]).toEqual(["archives", 0]);
  fireEvent.click(button("Delete the archive of spike…"));
  fireEvent.click(button("Delete"));
  expect([s().modal, deleted.mock.calls]).toEqual(["archives", [[6]]]);
  act(() => apply({ type: "archive_failed", id: 6, message: "no room" }));
  expect(alerts()).toContain("no room");
  fireEvent.click(button("Restore fix-login…"));
  expect(s().modal).toBe("restore-archive");
  fireEvent.click(button("Cancel"));
  expect(s().modal).toBe("archives");
});

const back = (over: Partial<ArchiveRestorePlan> = {}) =>
  act(() =>
    apply({
      type: "archive_restore_plan",
      id: 7,
      path: W,
      branch: "b",
      resume: null,
      notes: [],
      error: null,
      ...over,
    }),
  );

test("a restore says where and on what it comes back, then shows it with its session typed", () => {
  const plan = spyOn(transport, "planArchiveRestore").mockResolvedValue();
  const sent = spyOn(transport, "restoreArchive").mockResolvedValue();
  const resumed = spyOn(terminals, "resumeTerminal").mockResolvedValue(1);
  show(() => askBack(ARCHIVE));
  expect([said(), button("Restore").disabled]).toEqual(["Looking at how it comes back…", true]);
  back({ error: "Its project is gone" });
  expect([alerts(), said(), button("Restore").disabled]).toEqual([
    ["Its project is gone"],
    "",
    true,
  ]);
  back({ branch: null, notes: ["It was on no branch"] });
  expect(text()).toContain("It was on no branch");
  expect(text()).not.toContain("claude --resume");
  expect(dialog().querySelector(".fact")?.textContent).toBe(`folder ${W}branch none`);
  fireEvent.click(button("Restore"));
  expect(sent.mock.calls).toEqual([[7, W, null]]);
  expect(button("Restoring…").disabled).toBe(true);
  act(() => apply({ type: "archive_failed", id: 7, message: "look again" }));
  expect(alerts()).toEqual(["look again"]);
  expect(plan).toHaveBeenCalledTimes(2);
  back({ resume: "s-1" });
  expect(text()).toContain("A terminal opens there with claude --resume typed: press Enter");
  fireEvent.click(button("Restore"));
  // Another worktree's creation is not its own.
  act(() => apply({ type: "worktree_created", project: shop, path: "/other", notes: [] }));
  expect(s().modal).toBe("restore-archive");
  act(() => apply({ type: "worktree_created", project: shop, path: W, notes: [] }));
  expect([s().modal, s().selection]).toEqual([null, W]);
  expect(resumed.mock.calls.map(([ask]) => ask)).toEqual([
    { id: "s-1", fork: false, typed: true, cwd: W },
  ]);
});

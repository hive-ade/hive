import type { Archive, ServiceMessage, Worktree } from "../protocol";
import type { Transport } from "./index";

// The fake service's archived worktrees (38.13), as `hive::archive` keeps them, and what the others
// take on disk (`hive::disk_use`).

const DAY = 86_400_000;
const MB = 1024 * 1024;
const SHOP = "/home/user/projects/shop";

/** What an archive of the mock holds besides what is listed. */
type Kept = { archive: Archive; worktree: Worktree; resume: string | null };

/** The archives there from the start: one of `shop`, and one of a project no longer in Hive. */
const seeds = (now: number): Kept[] =>
  [
    { project: SHOP, name: "old-banner", branch: "worktree-old-banner", days: 3, bytes: 48 * MB },
    { project: "/home/user/projects/gone", name: "spike", branch: null, days: 40, bytes: 9000 },
  ].map(({ project, name, branch, days, bytes }) => {
    const path = `${project}/.claude/worktrees/${name}`;
    const archived_ms = now - days * DAY;
    const archive = {
      id: archived_ms,
      project,
      path,
      name,
      branch,
      session: branch && "Try the banner in two colors",
      changed: branch ? 4 : 0,
      archived_ms,
      restored_ms: null,
      bytes,
    };
    const status = {
      changes: archive.changed,
      added: 12,
      removed: 3,
      ahead: 1,
      behind: 0,
      merged: false,
      last_commit_ms: archived_ms,
    };
    const worktree = { id: path, name, path, branch, main: false, claude: true, status };
    return { archive, worktree, resume: null };
  });

/** What git ignores in every fake worktree. */
export const MOCK_NOT_KEPT = [
  { path: "node_modules/", why: "git ignores it" },
  { path: ".env.local", why: "git ignores it" },
];

/** What the archives ask of the rest of the fake service. */
type Host = {
  /** Why the worktree is none to archive, or null. */
  refused: (path: string) => string | null;
  /** Why it is in use, or null. */
  inUse: (path: string) => string | null;
  worktree: (path: string) => Worktree | undefined;
  project: (id: string) => { worktrees: Worktree[] } | undefined;
  owner: (path: string) => string;
  /** Its last session. */
  session: (path: string) => { id: string; title: string | null } | undefined;
  remove: (path: string) => void;
  add: (project: string, worktree: Worktree) => void;
};

export function mockArchives(later: (message: ServiceMessage) => void, host: Host) {
  let kept = seeds(Date.now());
  const list = () => later({ type: "archives", archives: kept.map((k) => k.archive), error: null });
  const token = (path: string) => `${path}:${MOCK_NOT_KEPT.length}`;
  const failed = (id: number, message: string) => later({ type: "archive_failed", id, message });

  /** How the archive `id` comes back now, as `archive::back`. */
  function planned(id: number) {
    const found = kept.find((k) => k.archive.id === id);
    if (!found) return { error: "This archive is no longer there" };
    const { archive, worktree, resume } = found;
    const project = host.project(archive.project);
    if (!project) return { error: `${archive.project} is not a followed project` };
    const notes: string[] = [];
    const beside = (name: string, taken: (name: string) => boolean) => {
      const names = ["", "-restored", ...[2, 3, 4, 5].map((n) => `-restored-${n}`)];
      return name + names.find((end) => !taken(name + end));
    };
    const { worktrees } = project;
    const path = beside(archive.path, (at) => worktrees.some((w) => w.path === at));
    if (path !== archive.path) {
      notes.push(
        `${archive.path} is taken: it comes back in ${path}, and what is there is not touched.`,
      );
    }
    const holder = worktrees.find((w) => w.branch === archive.branch);
    const branch =
      archive.branch && beside(archive.branch, (on) => worktrees.some((w) => w.branch === on));
    if (!branch) notes.push("It was on no branch: it comes back at 1a2b3c4.");
    else if (holder) {
      notes.push(
        `${archive.branch} is checked out in ${holder.path}: it comes back on the new branch ${branch}, at 1a2b3c4, and ${archive.branch} is not touched.`,
      );
    }
    const goesOn = path === archive.path ? resume : null;
    return { error: null, worktree, project: archive.project, path, branch, notes, goesOn };
  }

  return {
    async planArchive(path) {
      const error = host.refused(path);
      const w = host.worktree(path);
      later({
        type: "archive_plan",
        path,
        changed: error ? 0 : (w?.status?.changes ?? 0),
        branch: (!error && w?.branch) || null,
        session: (!error && host.session(path)?.title) || null,
        not_kept: error ? [] : MOCK_NOT_KEPT,
        more: 0,
        notes: [],
        token: error ? "" : token(path),
        error,
      });
    },
    async archiveWorktree(path, asked, accepted) {
      const busy = accepted.includes("running") ? null : host.inUse(path);
      const changed = "What is not kept changed since the list was made: look at the new one";
      const refused = host.refused(path) ?? busy ?? (asked === token(path) ? null : changed);
      if (refused) {
        const risk = refused === busy ? "running" : null;
        later({ type: "archive_worktree_failed", path, message: refused, risk });
        return list();
      }
      const worktree = host.worktree(path) as Worktree;
      const last = host.session(path);
      const archived_ms = Date.now();
      const archive = {
        id: Math.max(archived_ms, ...kept.map((k) => k.archive.id + 1)),
        project: host.owner(path),
        path,
        name: worktree.name,
        branch: worktree.branch,
        session: last?.title ?? null,
        changed: worktree.status?.changes ?? 0,
        archived_ms,
        restored_ms: null,
        bytes: 3 * MB,
      };
      kept = [{ archive, worktree, resume: last?.id ?? null }, ...kept];
      host.remove(path);
      list();
    },
    async listArchives() {
      list();
    },
    async planArchiveRestore(id) {
      const plan = planned(id);
      if (plan.error !== null) {
        const none = { path: "", branch: null, resume: null, notes: [] };
        return later({ type: "archive_restore_plan", id, ...none, error: plan.error });
      }
      const { path, branch, notes, goesOn: resume } = plan;
      later({ type: "archive_restore_plan", id, path, branch, resume, notes, error: null });
    },
    async restoreArchive(id, path, branch) {
      const plan = planned(id);
      if (plan.error !== null) return failed(id, plan.error);
      if (plan.path !== path || plan.branch !== branch) {
        return failed(id, "What it would come back as changed: look again");
      }
      const name = path.slice(path.lastIndexOf("/") + 1);
      host.add(plan.project, { ...plan.worktree, id: path, path, name, branch });
      kept = kept.map((k) =>
        k.archive.id === id ? { ...k, archive: { ...k.archive, restored_ms: Date.now() } } : k,
      );
      list();
    },
    async deleteArchive(id) {
      kept = kept.filter((k) => k.archive.id !== id);
      list();
    },
    // One not merged is idle, unless something runs in it.
    async measureWorktrees(id) {
      const linked = host.project(id)?.worktrees.filter((w) => !w.main) ?? [];
      linked.forEach((w, i) => {
        const idle = !w.status?.merged && !host.inUse(w.path);
        later({
          type: "worktree_use",
          path: w.path,
          bytes: (i + 1) * 640 * MB,
          partial: i === 1,
          last_use_ms: Date.now() - (idle ? 12 * DAY : DAY),
          idle,
        });
      });
    },
    async stopMeasuring() {},
  } satisfies Pick<
    Transport,
    | "planArchive"
    | "archiveWorktree"
    | "listArchives"
    | "planArchiveRestore"
    | "restoreArchive"
    | "deleteArchive"
    | "measureWorktrees"
    | "stopMeasuring"
  >;
}

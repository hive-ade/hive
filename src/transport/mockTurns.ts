import type {
  ChangedFile,
  PastTurn,
  RestoreChange,
  RestoreFrom,
  SavedFiles,
  ServiceMessage,
} from "../protocol";
import type { Transport } from "./index";

// The fake service's turn history and restores (37.13), as `hive::snapshot` and its `restore`.

const HOUR = 3_600_000;
const files = (...paths: string[]) => ({ paths, total: paths.length });

/** The turns every fake worktree keeps, the latest first; the first two are `MOCK_TURNS`'. */
export const MOCK_HISTORY: PastTurn[] = [
  {
    session: "mock-turn-1",
    n: 3,
    title: "fix login redirect",
    prompt: "Keep the original URL when the login redirects",
    started_ms: 1_700_000_300_000,
    late: false,
    files: files("src/auth/redirect.ts"),
  },
  {
    session: "mock-turn-2",
    n: 1,
    title: "write the tests",
    prompt: null,
    started_ms: 1_700_000_100_000,
    late: true,
    files: files(),
  },
  {
    session: "mock-turn-1",
    n: 2,
    title: "fix login redirect",
    prompt: `Rename the session store and update every place that imports it, ${"then run every test again, ".repeat(6)}and tell me what failed`,
    started_ms: 1_700_000_000_000 - 20 * HOUR,
    late: false,
    files: { paths: ["src/auth/session.ts", "src/auth/store.ts"], total: 14 },
  },
  {
    session: "mock-ended",
    n: 1,
    title: "mock-end",
    prompt: "Look at the flaky test",
    started_ms: 1_700_000_000_000 - 30 * HOUR,
    late: false,
    files: null,
  },
];

/** Files a fake restore leaves as they are, each with its reason, when it is of the worktree. */
export const MOCK_KEPT = [
  {
    path: "assets/hero.psd",
    why: "it is larger than 100 MiB",
  },
  {
    path: "scripts/setup.bat",
    why: "Hive did not keep its exact bytes (git converts it or does not look at it, or it changed as the turn started)",
  },
];

const CHANGE: Record<ChangedFile["status"], RestoreChange> = {
  modified: "write",
  renamed: "write",
  added: "delete",
  untracked: "delete",
  deleted: "bring_back",
};

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/**
 * The fake worktrees' restores: `changed` holds each one's changed files, of which `since` lists
 * those a restore puts back; `resend` sends the changes again, and `why` says why a worktree takes
 * no restore now (null when it does).
 */
export function mockTurns(
  later: (message: ServiceMessage) => void,
  changed: Record<string, ChangedFile[]>,
  since: (path: string) => ChangedFile[],
  resend: (path: string) => void,
  why: (path: string) => string | null,
) {
  /** By worktree, what each restore replaced: the changes then, the latest first. */
  const saves = new Map<string, { save: SavedFiles; before: ChangedFile[] }[]>();
  let lastSave = 1_700_000_400_000;
  const kept = (path: string) => saves.get(path) ?? [];

  /** What the restore `from` gives the worktree: its changed files after it, and those it is of. */
  function planned(path: string, from: RestoreFrom, file: string | null) {
    const now = changed[path] ?? [];
    let goes: ChangedFile[];
    let after: ChangedFile[];
    if ("save" in from) {
      const { before } = kept(path).find((k) => k.save.id === from.save.id) ?? { before: now };
      goes = before.filter((f) => !now.some((n) => n.path === f.path));
      after = before;
    } else {
      goes = since(path);
      after = now;
    }
    goes = goes.filter((f) => file === null || f.path === file);
    if (!("save" in from)) after = now.filter((f) => !goes.includes(f));
    return { goes, after };
  }

  /** Changes the worktree's files to `after`, what they were being kept. */
  function apply(path: string, goes: ChangedFile[], after: ChangedFile[], undone: boolean) {
    lastSave += 60_000;
    const save = {
      id: lastSave,
      made_ms: lastSave,
      undo: undone,
      files: files(...goes.map((f) => f.path)),
    };
    saves.set(path, [{ save, before: changed[path] ?? [] }, ...kept(path)]);
    changed[path] = after;
    later({ type: "restored", path, files: goes.length, save: save.id, undone, error: null });
    resend(path);
  }

  const failed = (path: string, undone: boolean, error: string) =>
    later({ type: "restored", path, files: 0, save: null, undone, error });
  const token = (path: string, goes: ChangedFile[]) =>
    `${path}:${JSON.stringify(goes.map((f) => [f.path, f.added, f.removed]))}`;

  return {
    async listTurns(path) {
      const listed = { turns: MOCK_HISTORY, saves: kept(path).map((k) => k.save), error: null };
      later({ type: "turns", path, ...listed });
    },
    async planRestore(path, from, file) {
      const error = why(path);
      const { goes } = planned(path, from, file);
      later({
        type: "restore_plan",
        path,
        from,
        file,
        files: error ? [] : goes.map((f) => ({ path: f.path, change: CHANGE[f.status] })),
        kept: error || file !== null || "save" in from ? [] : MOCK_KEPT,
        token: error ? "" : token(path, goes),
        error,
      });
    },
    async restore(path, from, file, asked) {
      const refused = why(path);
      if (refused) return failed(path, false, refused);
      const { goes, after } = planned(path, from, file);
      if (!same(asked, token(path, goes))) {
        const error = "The worktree changed since the list was made: look at the new one";
        return failed(path, false, error);
      }
      apply(path, goes, after, false);
    },
    async undoRestore(path, id) {
      const refused = why(path);
      if (refused) return failed(path, true, refused);
      const undone = kept(path).find((k) => k.save.id === id);
      if (!undone) return failed(path, true, "What this restore replaced is no longer kept");
      const now = changed[path] ?? [];
      const goes = undone.before.filter((f) => !now.some((n) => n.path === f.path));
      apply(path, goes, undone.before, true);
    },
  } satisfies Pick<Transport, "listTurns" | "planRestore" | "restore" | "undoRestore">;
}

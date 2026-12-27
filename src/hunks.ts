import { offered } from "./restore";
import {
  baseKey,
  type HiveState,
  mayOwn,
  renderedShown,
  sinceSeenOf,
  tableShown,
  useHive,
} from "./store";
import { fileKey } from "./tabs";
import { transport } from "./transport";
import { isFor } from "./viewer/buffer";
import { isPage } from "./viewer/MediaView";

// Staging a file change by change from its diff (37.15): the service finds the hunks and changes
// the index; here they are kept, drawn (`viewer/hunkBar.ts`) and asked for.

/** What an `apply_hunk` does with a hunk. */
export type HunkAction = "stage" | "unstage" | "discard";
/**
 * Mirrors the protocol's `Hunk`: a change between the index and the disk or, `staged`, between
 * `HEAD` and the index. `line` (1-based) is where it starts on disk; `whole`: a new or deleted
 * file.
 */
export type Hunk = {
  id: number;
  line: number;
  added: number;
  removed: number;
  staged: boolean;
  whole: boolean;
};
/**
 * The `file_hunks` message: a file's hunks, made from its `version` on disk and an `index` (both
 * opaque). `note`: why there are none, or what they leave out; `failed`: why the last
 * `apply_hunk` did nothing; `save`: a discard was done, and what puts the file back.
 */
export type FileHunks = {
  worktree: string;
  path: string;
  version: string | null;
  index: string;
  hunks: Hunk[];
  note: string | null;
  failed: string | null;
  save: number | null;
};
/** What `apply_hunk` asks: the hunk, and what the `file_hunks` that told it was made from. */
export type HunkAsk = Pick<FileHunks, "version" | "index"> &
  Pick<Hunk, "id"> & { action: HunkAction };
/** A file's hunks as the store keeps them, `busy` while an `apply_hunk` is not answered. */
export type KeptHunks = FileHunks & { busy: boolean };

/**
 * Why the diff that shows has no hunks to act on, or null when it may have some: `none`, there is
 * nothing to stage in it (no diff, all of it committed, not the user's own Hive); `base`, it is
 * not compared with `HEAD`; `since`, it is "Since I saw it".
 */
export function hunksOff(s: HiveState): "none" | "base" | "since" | null {
  const { openFile, file } = s;
  if (!openFile || !file || !isFor(file, openFile) || !mayOwn(s)) return "none";
  if (s.editing || renderedShown(s) || tableShown(s)) return "none";
  if (file.error || file.binary || file.too_large) return "none";
  if (file.media && !isPage(file.media)) return "none";
  const changes = s.changes[openFile.worktree];
  if (!changes?.files.find((f) => f.path === openFile.path)?.staged) return "none";
  if (baseKey(changes.base) !== "head") return "base";
  // The text says what it is compared with; one whose seen text is gone is the whole diff.
  return (file.since_seen ?? sinceSeenOf(s, openFile)) ? "since" : null;
}

/** The open file's hunks as the service last told them, while its diff can have some. */
export function shownHunks(s: HiveState): KeptHunks | null {
  if (hunksOff(s) !== null || !s.openFile) return null;
  return s.hunks[fileKey(s.openFile)] ?? null;
}

/** `shownHunks` when they are of the text that shows: none while either is the newer one. */
export function drawnHunks(s: HiveState): KeptHunks | null {
  const kept = shownHunks(s);
  return kept && kept.version === s.file?.version ? kept : null;
}

/** A file's hunks as told: kept while the file is open, and the Undo of a discard offered. */
export function hunksTold(
  s: HiveState,
  { host, ...m }: FileHunks & { host?: string },
): Partial<HiveState> {
  const key = fileKey(m);
  const was = s.hunks[key];
  // Read again as it was, an answer does not take back why the last action did nothing.
  const same = was && !was.busy && was.version === m.version && was.index === m.index;
  const failed = m.failed ?? (same ? was.failed : null);
  const open = new Set(s.openFiles.map(fileKey));
  const all = { ...s.hunks, [key]: { ...m, failed, busy: false } };
  const hunks = Object.fromEntries(Object.entries(all).filter(([k]) => open.has(k)));
  if (m.save === null) return { hunks };
  const offer = { path: m.worktree, save: m.save, files: 1, error: null, discarded: m.path };
  return { hunks, undoRestore: offered(s, { ...offer, host: host ?? null }) };
}

/** Asks the service for `action` with `hunk` of `of`, as it was told; one at a time. */
export function applyHunk(of: KeptHunks, hunk: Hunk, action: HunkAction): void {
  const { worktree, path, version, index } = of;
  const key = fileKey(of);
  const { hunks, undoRestore } = useHive.getState();
  if (hunks[key]?.busy) return;
  // The answer of the Undo that runs is for the one offered now.
  if (action === "discard" && undoRestore?.undoing) return;
  const set = (busy: boolean) =>
    useHive.setState((s) => {
      const kept = s.hunks[key];
      return kept ? { hunks: { ...s.hunks, [key]: { ...kept, busy, failed: null } } } : s;
    });
  set(true);
  transport
    .applyHunk(worktree, path, { action, id: hunk.id, version, index })
    .catch(() => set(false));
}

const lines = (n: number) => (n === 1 ? "1 line" : `${n} lines`);

/** What `hunk` is, for its buttons' names: "the change at line 3 (2 lines added, 1 removed)". */
function hunkName({ whole, line, added, removed }: Hunk): string {
  const what = whole ? "the whole file" : `the change at line ${line}`;
  const counts = [added && `${lines(added)} added`, removed && `${removed} removed`];
  const said = counts.filter(Boolean).join(", ");
  return said ? `${what} (${said})` : what;
}

/** One place of a diff with buttons: the hunks that start at `line` on disk. */
export type HunkBar = { line: number; key: string; name: string; buttons: HunkButton[] };
export type HunkButton = { label: string; name: string; busy: boolean; run: () => void };

const LABELS: Record<HunkAction, string> = {
  stage: "Stage",
  unstage: "Unstage",
  discard: "Discard",
};

/** What can be done with `hunk`: a new or a deleted file is not discarded as a change of one. */
const actionsOf = ({ staged, whole }: Hunk): HunkAction[] =>
  staged ? ["unstage"] : whole ? ["stage"] : ["stage", "discard"];

/** What the diff draws for the hunks `of`: a bar for each line one starts at. */
export function hunkBars(of: KeptHunks): HunkBar[] {
  const bars = new Map<number, HunkBar>();
  for (const hunk of of.hunks) {
    const bar = bars.get(hunk.line) ?? { line: hunk.line, key: "", name: "", buttons: [] };
    bars.set(hunk.line, bar);
    bar.name = hunk.whole ? "The whole file" : `Change at line ${hunk.line}`;
    for (const action of actionsOf(hunk)) {
      const label = LABELS[action];
      const name = `${label} ${hunkName(hunk)}`;
      bar.buttons.push({ label, name, busy: of.busy, run: () => applyHunk(of, hunk, action) });
    }
    // What its buttons ask for: another key, another bar.
    const names = bar.buttons.map((b) => b.name);
    bar.key = JSON.stringify([of.version, of.index, of.busy, names]);
  }
  return [...bars.values()];
}

/**
 * The hunk the palette's command is about, among those `staged` or not: the one the cursor's
 * `line` is in, else the next one down, else the last.
 */
function hunkAt(hunks: Hunk[], line: number, staged: boolean): Hunk | undefined {
  const all = hunks.filter((h) => h.staged === staged);
  return all.find((h) => line < h.line + Math.max(h.added, 1)) ?? all.at(-1);
}

/** The palette's commands: what can be done with the change at the cursor's `line`. */
export function hunkCommands(
  of: KeptHunks | null,
  line: number,
): Pick<HunkButton, "run" | "label">[] {
  if (!of || of.busy) return [];
  return [false, true].flatMap((staged) => {
    const hunk = hunkAt(of.hunks, line, staged);
    if (!hunk) return [];
    return actionsOf(hunk).map((action) => ({
      label: `${LABELS[action]} ${hunkName(hunk)}`,
      run: () => applyHunk(of, hunk, action),
    }));
  });
}

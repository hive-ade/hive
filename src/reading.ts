import type { ChangedFile, Changes, FileClass, SeenBy } from "./protocol";

// The Diff's reading order (37.14): the changed files in groups by the class the service gave
// each (`hive::class`), those with nothing to read last, folded and left out of "k of N seen".
// Here is only how they show (#37).

/** How the Diff lists the files: in groups, or by path as before 37.14. */
export type FileOrder = "reading" | "path";

/** A group of the reading order; `noise`: nothing to read, folded until opened. */
export type ReadingGroup = { id: FileClass; label: string; noise: boolean };

/** The groups, in the order they are read. */
export const READING_GROUPS: readonly ReadingGroup[] = [
  { id: "code", label: "Code", noise: false },
  { id: "tests", label: "Tests", noise: false },
  { id: "docs", label: "Docs and settings", noise: false },
  { id: "generated", label: "Generated", noise: true },
  { id: "renamed", label: "Renamed only", noise: true },
];

/** The files of `files` in each group that has some, in reading order. */
export function grouped<T extends Pick<ChangedFile, "class">>(
  files: T[],
): (ReadingGroup & { files: T[] })[] {
  return READING_GROUPS.map((group) => ({
    ...group,
    files: files.filter((f) => (f.class ?? "code") === group.id),
  })).filter((group) => group.files.length > 0);
}

const isNoise = (file: Pick<ChangedFile, "class">) =>
  READING_GROUPS.some((group) => group.noise && group.id === file.class);

/** The files "k of N seen" counts in `order`: by path, every one. */
export const toRead = (files: ChangedFile[], order: FileOrder) =>
  order === "path" ? files : files.filter((f) => !isNoise(f));

/** Whether a file of `changes` that counts in `order` is not seen yet. */
export const leftToRead = (changes: Changes, order: FileOrder) =>
  changes.files.some((f) => f.seen !== "seen" && (order === "path" || !isNoise(f)));

/** The other people's counts of the files that count in `order`, those with at least one. */
export const seenByIn = (seenBy: SeenBy[], order: FileOrder): SeenBy[] =>
  order === "path"
    ? seenBy
    : seenBy
        .map((s) => ({ name: s.name, count: s.count - (s.noise ?? 0) }))
        .filter((s) => s.count > 0);

/** The key of a group in `collapsed` (`byDefault` in `store.ts` knows which start folded). */
export const groupKey = (worktree: string, id: FileClass) => `group:${worktree}/${id}`;

/**
 * What the keys of a tree's folders start with, before `/<path>`: the Files tree, the Diff by path,
 * or one group of it (its `//` is in no path).
 */
export const treeKey = (worktree: string, tree: "files" | "changes", group?: FileClass) =>
  `${tree}:${worktree}${group ? `//${group}` : ""}`;

/** Whether the group `key` is folded until opened. */
export const startsFolded = (key: string) =>
  key.startsWith("group:") && READING_GROUPS.some((g) => g.noise && key.endsWith(`/${g.id}`));

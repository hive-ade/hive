import type { FileHunks, Hunk, HunkAsk } from "../hunks";
import type { ChangedFile, FileText, ServiceMessage } from "../protocol";
import { lineDiff } from "../viewer/gutterMarkers";

/** Why the fake service does nothing with a hunk it did not just tell, as `hive::hunks`' words. */
export const MOCK_MOVED =
  "The file or the index changed since this was shown. Look at the change again, then choose.";

type Span = { at: [number, number]; to: [number, number]; text: string };

/** The changes from `from` to `to`: their characters on each side, and the new text. */
const spans = (from: string, to: string): Span[] =>
  lineDiff(from, to).map((c) => ({
    at: [c.fromA, c.toA],
    to: [c.fromB, c.toB],
    text: to.slice(c.fromB, c.toB),
  }));

const lines = (text: string) => text.split("\n").length - (text.endsWith("\n") || !text ? 1 : 0);

/**
 * Staging by hunk in the mock transport (37.15): the text each file has in the fake index, kept
 * once one of its hunks was staged (else what the list says of the file: all of it staged, or
 * none), with the service's answers. `read` is a file as it is on disk and in `HEAD`, `changed`
 * sends a worktree's changes again; `disk` writes a file, and says why a worktree's takes no
 * discard now (null when they do).
 */
export function createMockHunks(
  later: (message: ServiceMessage) => void,
  read: (worktree: string, path: string) => FileText,
  files: Record<string, ChangedFile[]>,
  changed: (worktree: string) => void,
  disk: {
    why: (worktree: string) => string | null;
    write: (worktree: string, path: string, text: string) => void;
  },
) {
  /** By its save, a discard: the file's text before it and after it. */
  const saves = new Map<number, { worktree: string; path: string; texts: [string, string] }>();
  let lastSave = 1_800_000_000_000;
  const index = new Map<string, string | null>();
  const keyOf = (worktree: string, path: string) => `${worktree}\n${path}`;
  const fileOf = (worktree: string, path: string) => files[worktree]?.find((f) => f.path === path);

  const staged = (worktree: string, path: string): string | null => {
    const kept = index.get(keyOf(worktree, path));
    if (kept !== undefined) return kept;
    const { content, base } = read(worktree, path);
    return fileOf(worktree, path)?.staged === "yes" ? content : base;
  };

  /**
   * The hunks, each with the index's text once it is staged or unstaged, and the disk's once it is
   * discarded.
   */
  const hunksOf = (worktree: string, path: string) => {
    const { content, base } = read(worktree, path);
    const now = staged(worktree, path);
    const found: { hunk: Omit<Hunk, "id">; after: string | null; without?: string }[] = [];
    const unstaged = now === null || content === null ? [] : spans(now, content);
    /** The lines the disk has before the index's character `at` that the index has not. */
    const shift = (at: number) =>
      unstaged
        .filter((span) => span.at[1] <= at)
        .reduce((n, { at: [a, b], text }) => n + lines(text) - lines((now ?? "").slice(a, b)), 0);
    const add = (from: string | null, to: string | null, isStaged: boolean) => {
      if (from === to) return;
      if (from === null || to === null) {
        const counts = { added: lines(to ?? ""), removed: lines(from ?? "") };
        const hunk = { line: 1, ...counts, staged: isStaged, whole: true, coarse: false };
        found.push({ hunk, after: isStaged ? from : to });
        return;
      }
      for (const span of spans(from, to)) {
        const was = from.slice(...span.at);
        // The index is `to` of what is staged and `from` of what is not.
        const [start, end] = isStaged ? span.to : span.at;
        const text = now as string;
        const after = text.slice(0, start) + (isStaged ? was : span.text) + text.slice(end);
        const at = span.to[0];
        const line = lines(to.slice(0, at)) + 1 + (isStaged ? shift(at) : 0);
        const counts = { added: lines(span.text), removed: lines(was) };
        const without = to.slice(0, at) + was + to.slice(span.to[1]);
        const hunk = { line, ...counts, staged: isStaged, whole: false, coarse: false };
        found.push({ hunk, after, without });
      }
    };
    add(base, now, true);
    add(now, content, false);
    found.sort((a, b) => a.hunk.line - b.hunk.line);
    return found.map(({ hunk, ...texts }, id) => ({ hunk: { id, ...hunk }, ...texts }));
  };

  const answer = (
    worktree: string,
    path: string,
    failed: string | null,
    save: number | null = null,
  ): FileHunks => ({
    worktree,
    path,
    version: read(worktree, path).version,
    index: `${staged(worktree, path)?.length ?? "-"}:${staged(worktree, path) ?? ""}`,
    hunks: hunksOf(worktree, path).map((h) => h.hunk),
    note: null,
    failed,
    save,
  });
  const send = (worktree: string, path: string, failed: string | null = null, save?: number) =>
    later({ type: "file_hunks", ...answer(worktree, path, failed, save) });

  return {
    /** Undoes the discard `id` of `worktree`; false when it is none. */
    undo(worktree: string, id: number): boolean {
      const save = saves.get(id);
      if (!save) return false;
      const { path, texts } = save;
      const moved = read(worktree, path).content !== texts[1];
      const error = moved ? `${path} changed since the restore: its undo would lose that` : null;
      const done = moved ? { files: 0, save: null } : { files: 1, save: id };
      if (!moved) disk.write(worktree, path, texts[0]);
      later({ type: "restored", path: worktree, ...done, undone: true, error });
      if (!moved) changed(worktree);
      return true;
    },
    /** The files list staged or unstaged `paths` whole. */
    forget(worktree: string, paths: string[]) {
      for (const path of paths) index.delete(keyOf(worktree, path));
    },
    async listHunks(worktree: string, path: string) {
      send(worktree, path);
    },
    async applyHunk(worktree: string, path: string, ask: HunkAsk) {
      const now = answer(worktree, path, null);
      const found = hunksOf(worktree, path).find((h) => h.hunk.id === ask.id);
      const same = now.version === ask.version && now.index === ask.index;
      if (!found || !same || found.hunk.staged !== (ask.action === "unstage")) {
        return send(worktree, path, MOCK_MOVED);
      }
      if (ask.action === "discard") {
        const why = disk.why(worktree);
        if (why || found.without === undefined) return send(worktree, path, why ?? MOCK_MOVED);
        lastSave += 1;
        const before = read(worktree, path).content as string;
        saves.set(lastSave, { worktree, path, texts: [before, found.without] });
        disk.write(worktree, path, found.without);
        send(worktree, path, null, lastSave);
        return changed(worktree);
      }
      index.set(keyOf(worktree, path), found.after);
      const { content, base } = read(worktree, path);
      const state = found.after === base ? "no" : found.after === content ? "yes" : "partly";
      files[worktree] = (files[worktree] ?? []).map((f) =>
        f.path === path ? { ...f, staged: state } : f,
      );
      send(worktree, path);
      changed(worktree);
    },
  };
}

// The lines of a file's diff that moved (37.16): the service finds them (`hive::moved`); here is
// only for which file they are asked, and whether an answer is about the text shown.

import type { FileText, MovedText } from "./protocol";
import { type HiveState, mayOwn, type OpenFile, renderedShown, tableShown } from "./store";
import { asideFile, fileKey } from "./tabs";
import { isFor } from "./viewer/buffer";

/** The service's answer about the very text shown, on both its sides; null for none. */
export function movedIn(s: HiveState, text: FileText): MovedText | null {
  const moved = s.moved[fileKey(text)];
  const same =
    moved?.version === text.version && moved.base_version === (text.base_version ?? null);
  return moved && same ? moved : null;
}

/** Why nothing was looked for in the diff of `f`, in words; null when it was, or not asked yet. */
export const movedError = (s: HiveState, f: OpenFile): string | null =>
  s.moved[fileKey(f)]?.error ?? null;

/** `moved`, an `answer` added, for the files shown only: a file's goes once it is left. */
export function withMoved(s: HiveState, answer: MovedText): HiveState["moved"] {
  const shown = [s.openFile, asideFile(s)].flatMap((f) => (f ? [fileKey(f)] : []));
  const key = fileKey(answer);
  const old = s.moved[key];
  // An equal answer keeps its object, so the marks are not drawn again under the focus.
  const kept = old && JSON.stringify(old) === JSON.stringify(answer) ? old : answer;
  const all = { ...s.moved, [key]: kept };
  return Object.fromEntries(Object.entries(all).filter(([k]) => shown.includes(k)));
}

/**
 * The text whose moved lines the pane state `s` (`paneState`) can show: a change's, as its diff
 * with the base ("Since I saw it" compares with another text, 37.12), on a Hive of the user's own
 * (a teammate's request is refused).
 */
export function movedShown(s: HiveState): FileText | null {
  const { openFile, file } = s;
  if (!openFile || !file || !isFor(file, openFile) || !mayOwn(s)) return null;
  if (s.editing || renderedShown(s) || tableShown(s) || file.since_seen) return null;
  if (file.error || file.binary || file.too_large) return null;
  const listed = s.changes[openFile.worktree]?.files.some((f) => f.path === openFile.path);
  return listed ? file : null;
}

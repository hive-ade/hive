// The lines of a file's diff that moved (37.16): the service finds them (`hive::moved`); here is
// only for which file they are asked, and whether an answer is about the text shown.

import type { FileText, MovedText } from "./protocol";
import { baseKey, diffBase, type HiveState, mayOwn, renderedShown, tableShown } from "./store";
import { asideFile, fileKey } from "./tabs";
import { isFor } from "./viewer/buffer";

/** The service's answer for `text`'s file against the base picked; null for none. */
function answered(s: HiveState, text: FileText): MovedText | null {
  const moved = s.moved[fileKey(text)];
  return moved && baseKey(moved.base) === baseKey(diffBase(s, text.worktree)) ? moved : null;
}

/**
 * The service's answer about the very text shown, on both its sides, against the base picked: with
 * another one the file's own text may be the same and its other ends elsewhere. Null for none.
 */
export function movedIn(s: HiveState, text: FileText): MovedText | null {
  const moved = answered(s, text);
  const same =
    moved?.version === text.version && moved.base_version === (text.base_version ?? null);
  return moved && same ? moved : null;
}

/**
 * What the diff the pane state `s` shows says of how its moved lines were looked for: why they were
 * not, or how many files were too large to look in; null for nothing to say.
 */
export function movedNote(s: HiveState): string | null {
  const text = movedShown(s);
  if (!text) return null;
  const error = answered(s, text)?.error;
  if (error) return `Moved lines are not marked: ${error}.`;
  const large = movedIn(s, text)?.too_large ?? 0;
  if (large === 0) return null;
  const files =
    large === 1 ? "1 changed file over 1 MiB was" : `${large} changed files over 1 MiB were`;
  return `${files} not compared for moved lines.`;
}

/** What the pane state `s` says after going to a moved block's other end there, if anything. */
export function movedSaid(s: HiveState): string | null {
  const { openFile, movedSaid: said } = s;
  if (!openFile || !said || !isFor(said, openFile)) return null;
  // Its edits saved or dropped, its diff can be shown: no longer true.
  if (said.what === "edits") {
    return s.editing ? "The moved lines are not shown: this file has unsaved edits." : null;
  }
  return s.editing ? null : "The whole diff is shown again, for the moved lines.";
}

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

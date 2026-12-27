import { IntersectIcon } from "@phosphor-icons/react";
import { useState } from "react";
import { UNSHOWN } from "../notify";
import type { ConflictWith, NotCompared, WorktreeConflicts } from "../protocol";
import { findWorktree, openModal, select, useHive } from "../store";
import { fileName } from "../tabs";
import { Picker, PickerGroup, PickerRow } from "../ui/Picker";
import { openAt } from "../viewer/references";

// The conflict radar's part of the window (37.11): the service finds which worktrees would
// conflict if they were merged; a quiet mark on a worktree's row says so and opens the list.

/** The most worktrees the mark names, and the most files the list draws. */
const NAMED = 3;
export const CONFLICT_ROWS = 200;

/** A branch's or a file's name as shown: without control or bidi characters. */
const shown = (name: string) => name.replace(UNSHOWN, "");

const counted = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

/** The folder a file is in, empty at the worktree's root. */
const folderName = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));

/**
 * "fix-login: 2 files"; a conflict git names no file of (a renamed folder) is its name only. One
 * from before a change says so.
 */
const withText = ({ name, files, more = 0, old }: ConflictWith) => {
  const n = files.length + more;
  const text = n === 0 ? shown(name) : `${shown(name)}: ${counted(n, "file")}`;
  return old ? `${text} (before the last change)` : text;
};

const WHY: Record<NotCompared, string> = {
  git: "git is older than 2.38",
  size: "the changes are too large",
  many: "too many files, commits or worktrees",
  history: "their histories cross",
  failed: "git failed or took too long",
  waiting: "still to be compared",
};

/** `others` with their counts, at most three named. */
const namedText = (others: ConflictWith[]) => {
  const named = others.slice(0, NAMED).map(withText);
  const more = others.length - named.length;
  return [...named, ...(more > 0 ? [`${more} more`] : [])].join(", ");
};

/** The files too large to compare, which may conflict or not. */
const LARGE = "Changed by both, too large to compare, with ";
const largeText = (found: WorktreeConflicts | undefined) =>
  found?.large?.length ? `${LARGE}${namedText(found.large)}` : "";

/** With how many others it was not compared, and why: "Not compared with 2 other worktrees: …". */
const notComparedText = (found: WorktreeConflicts | undefined) => {
  const parts = (found?.unchecked ?? []).map(
    ({ why, others }, i) =>
      `${i === 0 ? counted(others, "other worktree") : `${others} more`}: ${WHY[why]}`,
  );
  return parts.length === 0 ? "" : `Not compared with ${parts.join("; ")}`;
};

const sentences = (...parts: string[]) => parts.filter(Boolean).join(". ");

/**
 * What is not known of a worktree and why, never told as free of conflicts, nor as one; nothing
 * when all was compared.
 */
export const uncheckedText = (found: WorktreeConflicts | undefined): string =>
  sentences(largeText(found), notComparedText(found));

/** The mark's words: "Conflicts with fix-login: 2 files", at most three named. */
export const conflictText = (found: WorktreeConflicts): string =>
  sentences(`Conflicts with ${namedText(found.with)}`, uncheckedText(found));

export const showConflicts = (worktree: string) => openModal("conflicts", null, worktree);

/** The mark on a worktree's row, when merging it would conflict; a click opens the list. */
export function ConflictMark({ worktree }: { worktree: string }) {
  const found = useHive((s) => s.conflicts[worktree]);
  if (!found || found.with.length === 0) return null;
  const text = conflictText(found);
  return (
    <button
      type="button"
      className="conflict-mark"
      title={text}
      aria-label={text}
      aria-haspopup="dialog"
      onClick={() => showConflicts(worktree)}
    >
      <IntersectIcon size={12} aria-hidden="true" />
    </button>
  );
}

const close = () => openModal(null);

/**
 * What a worktree conflicts with: each branch or worktree with the files both changed, then those
 * too large to compare. Enter (or a click) opens the file as it is in the worktree; the list
 * follows the service while it is open. One with no file to list, or one the worktree does not
 * have, is a row too, for the keyboard to reach: it shows the worktree.
 */
export function ConflictsDialog() {
  const path = useHive((s) => s.modalWorktree) as string;
  const found = useHive((s) => s.conflicts[path]);
  const name = useHive((s) => findWorktree(s.projects, path)?.name ?? fileName(path));
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const q = query.toLowerCase();
  const sure = found?.with ?? [];
  const others = [
    ...sure.map((other) => ({ other, large: false })),
    ...(found?.large ?? []).map((other) => ({ other, large: true })),
  ];
  const all = others.flatMap(({ other }, group) =>
    (other.files.length > 0 ? other.files : [null])
      .filter((file) => `${other.name} ${file ?? ""}`.toLowerCase().includes(q))
      .map((file) => ({ group, file, opens: file !== null && !other.absent?.includes(file) })),
  );
  const rows = all.slice(0, CONFLICT_ROWS).map((row, i) => ({ ...row, i }));
  const picked = Math.min(index, Math.max(0, rows.length - 1));
  const pick = (i: number) => {
    const row = rows[i];
    if (!row) return;
    close();
    select(path);
    if (row.file !== null && row.opens) openAt(path, row.file, null);
  };
  const notes = [
    sure.length === 0 && "No conflicts found",
    others.length > 0 && q !== "" && rows.length === 0 && "No matching files",
    all.length > rows.length && `Only the first ${rows.length} files are listed`,
    notComparedText(found),
  ].filter(Boolean);
  return (
    <Picker
      label={`Conflicts of ${shown(name)}`}
      placeholder={`Conflicts of ${shown(name)}…`}
      search="Filter files"
      query={query}
      onQuery={(next) => {
        setQuery(next);
        setIndex(0);
      }}
      index={picked}
      count={rows.length}
      onMove={setIndex}
      onHover={setIndex}
      onPick={pick}
      onClose={close}
      action={rows[picked]?.opens === false ? "show the worktree" : "open the file"}
      note={notes.length > 0 && notes.join(". ")}
    >
      {others.map(({ other, large }, group) => {
        const files = rows.filter((row) => row.group === group);
        if (files.length === 0) return null;
        return (
          <PickerGroup
            key={`${large} ${other.worktree ?? `branch:${other.name}`}`}
            name={`${large ? LARGE : "With "}${withText(other)}`}
          >
            {files.map(({ file, i, opens }) => (
              <PickerRow key={file} i={i} className="conflict-row">
                {file === null ? (
                  <span className="picker-name">
                    {other.more ? "Files not listed" : "A renamed folder"}
                  </span>
                ) : (
                  <>
                    <span className="picker-name" title={shown(file)}>
                      {shown(fileName(file))}
                    </span>
                    <span className="picker-path">
                      {[!opens && "not in this worktree", shown(folderName(file))]
                        .filter(Boolean)
                        .join(" · ")}
                    </span>
                  </>
                )}
              </PickerRow>
            ))}
          </PickerGroup>
        );
      })}
    </Picker>
  );
}

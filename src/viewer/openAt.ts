import { setEditing, setOpenFile, useHive } from "../store";
import { isDirty } from "./buffer";

/**
 * Opens `path` of `worktree` at the 0-based `line` (null: where it was), as `leaveFile`
 * (RightPanel) opens a search result: editable text, or, outside the worktree (`external`), its
 * read-only text.
 */
export function openAt(
  worktree: string,
  path: string,
  line: number | null,
  external = false,
): void {
  const editing = !external;
  setOpenFile({ worktree, path }, editing, line === null ? undefined : line + 1);
  const s = useHive.getState();
  if (s.editing !== editing && !(s.edit && isDirty(s.edit))) setEditing(editing);
}

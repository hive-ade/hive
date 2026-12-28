import type { ReactNode } from "react";
import { stageFiles } from "../git";
import { hunksOff, shownHunks } from "../hunks";
import { type HiveState, type OpenFile, setDiffBase, setSinceSeen, useHive } from "../store";
import { paneState } from "../tabs";

/** A line over the diff, with what to do about it. */
function Note(props: { children: ReactNode; action: string; title?: string; run: () => void }) {
  return (
    <div className="file-notice hunk-note" role="note">
      <span>{props.children}</span>
      <button type="button" className="ghost text" title={props.title} onClick={props.run}>
        {props.action}
      </button>
    </div>
  );
}

/**
 * What the diff of `file` (without one, the open file) says of staging its changes one by one
 * (37.15): why this diff has no buttons for it and the way to one that has, what the service
 * cannot do by change, and why the last action did nothing.
 */
export function HunkNotes({ file }: { file?: OpenFile }) {
  const pane = (s: HiveState) => (file ? paneState(s, file) : s);
  const off = useHive((s) => hunksOff(pane(s)));
  const hunks = useHive((s) => shownHunks(pane(s)));
  const open = useHive((s) => pane(s).openFile);
  const staged = useHive(
    (s) => s.changes[open?.worktree ?? ""]?.files.find((f) => f.path === open?.path)?.staged,
  );
  if (!open || off === "none") return null;
  const { worktree, path } = open;
  if (off === "base") {
    return (
      <Note action="Compare with HEAD" run={() => setDiffBase(worktree, "head")}>
        Changes can be staged or discarded one by one only against HEAD.
      </Note>
    );
  }
  if (off === "since") {
    return (
      <Note action="Show the whole diff" run={() => setSinceSeen(false)}>
        Changes can be staged or discarded one by one only in the whole diff.
      </Note>
    );
  }
  if (!hunks) return null;
  const whole = staged !== "yes";
  return (
    <>
      {hunks.note && (
        <Note
          action={whole ? "Stage the whole file" : "Unstage the whole file"}
          run={() => stageFiles(worktree, [path], whole)}
        >
          {hunks.note}
        </Note>
      )}
      {hunks.failed && (
        <div className="files-error" role="alert">
          {hunks.failed}
        </div>
      )}
    </>
  );
}

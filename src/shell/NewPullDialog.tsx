import { useEffect, useState } from "react";
import type { PushTarget } from "../git";
import { setPullBusy } from "../pulls";
import { findWorktree, owner, useHive } from "../store";
import { transport } from "../transport";
import { Dialog } from "../ui/Dialog";

/** Whether the branch has work GitHub lacks: no upstream yet, commits ahead, or not known. */
export const needsPush = (target: PushTarget | undefined) =>
  !!target && target.error === null && (target.set_upstream || target.ahead !== 0);

/**
 * "Create pull request" (9.31) from the dialog's worktree's branch: title, description, base
 * (the main worktree's branch at first) and draft. The service checks them and runs
 * `gh pr create`. When the branch is not on GitHub yet, or has commits it lacks, "Push first"
 * (27.6, ticked) has the service push it before. Closes when the pull request is opened; git's
 * or `gh`'s refusal shows here.
 */
export function NewPullDialog() {
  const w = useHive((s) => findWorktree(s.projects, s.modalWorktree));
  const project = useHive((s) => owner(s.projects, s.modalWorktree));
  const busy = useHive((s) => s.pullBusy?.action === "create");
  const error = useHive((s) => (s.pullError?.number === null ? s.pullError.message : null));
  const main = project?.worktrees.find((x) => x.main)?.branch ?? "main";
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [base, setBase] = useState(main);
  const [draft, setDraft] = useState(false);
  const path = w?.path;
  const target = useHive((s) => (path ? s.pushTargets[path] : undefined));
  const offer = needsPush(target);
  const [push, setPush] = useState(true);
  // Where its branch would go, to offer pushing it first.
  useEffect(() => {
    if (path) void transport.getPushTarget(path);
  }, [path]);
  if (!w || !project) return null;
  return (
    <Dialog
      focus="input[name=title]"
      onSubmit={() => {
        setPullBusy({ project: project.id, number: null, action: "create" });
        const to = offer && push ? (target?.at ?? null) : null;
        void transport.createPull(w.path, title, body, base, draft, to);
      }}
    >
      <Dialog.Header>Create pull request</Dialog.Header>
      <Dialog.Body>
        <p className="hint">
          From <b>{w.branch}</b>.
        </p>
        <div className="field">
          <label htmlFor="new-pull-title-input">Title</label>
          <input
            id="new-pull-title-input"
            name="title"
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            maxLength={256}
            autoComplete="off"
          />
        </div>
        <div className="field">
          <label htmlFor="new-pull-base">Into</label>
          <input
            id="new-pull-base"
            value={base}
            onChange={(e) => setBase(e.target.value)}
            spellCheck={false}
            autoComplete="off"
          />
        </div>
        <div className="field">
          <label htmlFor="new-pull-body">Description</label>
          <textarea
            id="new-pull-body"
            value={body}
            onChange={(e) => setBody(e.target.value)}
            rows={8}
          />
        </div>
        <label className="checkbox">
          <input type="checkbox" checked={draft} onChange={(e) => setDraft(e.target.checked)} />
          Draft
        </label>
        {offer && target && (
          <label className="checkbox">
            <input type="checkbox" checked={push} onChange={(e) => setPush(e.target.checked)} />
            {target.set_upstream
              ? `Push ${target.branch} to ${target.target} first: it is not on GitHub yet`
              : `Push ${target.branch} to ${target.target} first${target.ahead ? ` (${target.ahead} ${target.ahead === 1 ? "commit" : "commits"} not pushed)` : ""}`}
          </label>
        )}
        {error && (
          <span className="field-error" role="alert">
            {error}
          </span>
        )}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <button type="submit" className="primary" disabled={busy || !title.trim()}>
          {busy ? "Creating…" : "Create"}
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

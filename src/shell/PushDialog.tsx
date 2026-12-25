import { push } from "../git";
import { findWorktree, useHive } from "../store";
import { Dialog } from "../ui/Dialog";

/**
 * "Push…" (27.6, D27.3) for the dialog's worktree: where its branch goes, as the service says
 * (its upstream, or `origin/<branch>` set as its upstream), and Push. Never forced: there is no
 * option for it. Closes once pushed; git's refusal (a rejected push) shows here as is.
 */
export function PushDialog() {
  const w = useHive((s) => findWorktree(s.projects, s.modalWorktree));
  const target = useHive((s) => (w ? s.pushTargets[w.path] : undefined));
  const git = useHive((s) => (w ? s.git[w.path] : undefined));
  if (!w) return null;
  const busy = git?.busy === "push";
  const failed = git?.error?.action === "push" ? git.error.message : null;
  const ahead = target?.ahead;
  return (
    <Dialog
      focus="button.primary"
      onSubmit={() => {
        if (target?.branch && target.at && ahead !== 0) {
          push({ ...target, branch: target.branch, at: target.at });
        }
      }}
    >
      <Dialog.Header>Push</Dialog.Header>
      <Dialog.Body>
        {!target && <p className="field-help">Looking for where {w.branch ?? "it"} goes…</p>}
        {target?.error && (
          <span className="field-error" role="alert">
            {target.error}
          </span>
        )}
        {target && !target.error && (
          <p>
            Push <b>{target.branch}</b> to <b>{target.target}</b>
            {target.set_upstream ? ", and make it its upstream" : ""}?
            {ahead ? ` ${ahead} ${ahead === 1 ? "commit" : "commits"} to send.` : ""}
            {ahead === 0 ? " It has no commit to send." : ""}
          </p>
        )}
        {target && !target.error && (
          <p className="field-help">
            The repository's hooks run as git runs them; credentials are git's own.
          </p>
        )}
        {failed && (
          <pre className="field-error git-output" role="alert">
            {failed}
          </pre>
        )}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <button
          type="submit"
          className="primary"
          // Nothing to send (35.1): a push would only say "Everything up-to-date".
          disabled={busy || !target || target.error !== null || ahead === 0}
        >
          {busy ? "Pushing…" : "Push"}
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

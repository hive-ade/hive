import { useEffect } from "react";
import type { RestoreChange, RestorePlan } from "../protocol";
import { confirmRestore, filesText, isLate, momentText } from "../restore";
import { findWorktree, openModal, useHive } from "../store";
import { transport } from "../transport";
import { Dialog } from "../ui/Dialog";

const CHANGES: [change: RestoreChange, title: string][] = [
  ["write", "Written over"],
  ["delete", "Deleted"],
  ["bring_back", "Brought back"],
];

/** Files under a heading that counts them; each `why` beside its file. */
function Files(props: { title: string; files: { path: string; why?: string }[] }) {
  const { title, files } = props;
  if (files.length === 0) return null;
  return (
    <section aria-label={title}>
      <h3>
        {title} <span className="restore-count">{files.length}</span>
      </h3>
      <ul>
        {files.map(({ path, why }) => (
          <li key={path}>
            <code title={path}>{path}</code>
            {why && <span className="restore-why">{why}</span>}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** What the plan found, said as it comes; nothing when it failed, which an alert says. */
function found(plan: RestorePlan | null): string {
  if (!plan) return "Looking at what changes…";
  const { files, kept, error } = plan;
  if (error) return "";
  if (files.length > 0) {
    const left = kept.length > 0 ? `, and ${kept.length} that differ or may differ stay` : "";
    return `This changes ${filesText(files.length)}${left}:`;
  }
  return kept.length > 0
    ? "Nothing here can be restored: these stay as they are."
    : "There is no file to restore.";
}

/**
 * Asks before a restore (37.13) with everything the service says it changes, and what it leaves as
 * it is with why. It is destructive, so it opens on Cancel. The service restores only what is
 * listed here: once any of it changed, it refuses, and the list is made again.
 */
export function RestoreDialog() {
  const asked = useHive((s) => s.restoreAsked);
  const name = useHive((s) => findWorktree(s.projects, s.restoreAsked?.path ?? null)?.name);
  const moment = useHive((s) => asked && momentText(s, asked.path, asked.from));
  const late = useHive((s) => asked !== null && isLate(s, asked.path, asked.from));
  const looking = asked?.plan === null;
  useEffect(() => {
    const now = useHive.getState().restoreAsked;
    if (looking && now) void transport.planRestore(now.path, now.from, now.file);
  }, [looking]);
  if (!asked) return null;
  const { file, plan, busy, refused } = asked;
  const files = plan?.files ?? [];
  const close = () => {
    openModal(null);
    useHive.setState({ restoreAsked: null });
  };
  return (
    <Dialog destructive className="restore" busy={busy} onClose={close} onSubmit={confirmRestore}>
      <Dialog.Header subject={name}>
        {file ? "Restore this file?" : "Restore the worktree?"}
      </Dialog.Header>
      <Dialog.Body>
        <p>
          {file ? <code>{file}</code> : "Its files"} {file ? "goes" : "go"} back to{" "}
          {file ? "what it was" : "what they were"} {moment}.
        </p>
        {late && (
          <p className="field-help">
            Hive kept them after this turn had begun to edit: its first edit may be in them, and
            would stay.
          </p>
        )}
        {refused && refused !== plan?.error && (
          <p className="field-error" role="alert">
            {refused}
          </p>
        )}
        <p className="field-help" role="status">
          {found(plan)}
        </p>
        {plan?.error && (
          <p className="field-error" role="alert">
            {plan.error}
          </p>
        )}
        {plan && files.length + plan.kept.length > 0 && (
          // biome-ignore lint/a11y/noNoninteractiveTabindex: the keyboard scrolls it.
          <section className="restore-files hive-scroll" tabIndex={0} aria-label="Files">
            {CHANGES.map(([change, title]) => (
              <Files key={change} title={title} files={files.filter((f) => f.change === change)} />
            ))}
            <Files title="Left as they are" files={plan.kept} />
          </section>
        )}
        <p className="field-help">
          Commits, the branch and what is staged stay as they are. Files git ignores, and
          repositories inside this one, are neither looked at nor touched. What it replaces is kept
          first, so it can be undone.
        </p>
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <Dialog.Submit disabled={busy || files.length === 0}>
          {busy
            ? "Restoring…"
            : files.length > 0
              ? `Restore ${filesText(files.length)}`
              : "Restore"}
        </Dialog.Submit>
      </Dialog.Footer>
    </Dialog>
  );
}

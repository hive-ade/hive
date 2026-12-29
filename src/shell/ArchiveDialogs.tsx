import { useEffect } from "react";
import {
  archiveFacts,
  askBack,
  askDelete,
  cameBack,
  confirmArchive,
  confirmBack,
  filesText,
} from "../archives";
import type { ArchivePlan } from "../protocol";
import { memoryText } from "../resources";
import { openModal, useHive } from "../store";
import { transport } from "../transport";
import { Dialog, Fact } from "../ui/Dialog";

// Archived worktrees (38.13): putting one away, their list, and bringing one back.

/** Why nothing was done, or cannot be: one line for each of the service's. */
const Alert = ({ children }: { children: string }) => (
  <p className="field-error archive-alert" role="alert">
    {children}
  </p>
);

/** What the plan keeps, said as it comes; nothing when it failed, which an alert says. */
function kept(plan: ArchivePlan | null): string {
  if (!plan) return "Looking at what it has…";
  if (plan.error) return "";
  const changed = plan.changed > 0 ? `${filesText(plan.changed)} not committed` : "no changes";
  const branch = plan.branch ? `the branch ${plan.branch}` : "the commit it is on";
  const session = plan.session ? `, and the session “${plan.session}”` : "";
  return `Kept: ${changed}, ${branch}${session}.`;
}

/**
 * Asks before archiving a worktree, with all that is not kept. It removes a folder, so it opens on
 * Cancel. The service archives only what is listed here, and refuses once that changed. When it
 * says the user may go past what it refused for (something runs there, the archive script failed),
 * the button becomes "Archive anyway".
 */
export function ArchiveDialog() {
  const asked = useHive((s) => s.archiving.asked);
  const looking = asked?.plan === null;
  const path = asked?.path;
  useEffect(() => {
    if (looking && path) void transport.planArchive(path);
  }, [looking, path]);
  if (!asked) return null;
  const { plan, busy, refused, risks } = asked;
  const lost = plan?.not_kept ?? [];
  return (
    <Dialog destructive refusal={refused} busy={busy} className="restore" onSubmit={confirmArchive}>
      <Dialog.Header subject={asked.name}>Archive worktree</Dialog.Header>
      <Dialog.Body>
        <p>
          Hive saves it, then removes its folder. “Archived worktrees…” in the project's menu brings
          it back, and keeps it until you delete it there.
        </p>
        <p className="field-help" role="status">
          {kept(plan)}
        </p>
        {refused && refused !== plan?.error && <Alert>{refused}</Alert>}
        {plan?.error && <Alert>{plan.error}</Alert>}
        {plan && !plan.error && (
          <p className="field-warning">
            {lost.length > 0
              ? "Files git ignores are not kept. These are lost:"
              : "Files git ignores are not kept: it has none now."}
          </p>
        )}
        {lost.length > 0 && (
          // biome-ignore lint/a11y/noNoninteractiveTabindex: the keyboard scrolls it.
          <section className="restore-files hive-scroll" tabIndex={0} aria-label="Not kept">
            <ul>
              {lost.map((file) => (
                <li key={`${file.path}\n${file.why}`}>
                  <code title={file.path}>{file.path}</code>
                  <span className="restore-why">{file.why}</span>
                </li>
              ))}
              {(plan?.more ?? 0) > 0 && <li>and {plan?.more} more</li>}
            </ul>
          </section>
        )}
        {plan?.notes.map((note) => (
          <p key={note} className="field-warning">
            {note}
          </p>
        ))}
        <p className="field-help">
          Also lost: empty folders, the permissions of folders, dates and tags of files, git's marks
          to skip a file (skip-worktree, assume-unchanged), settings of this worktree alone, and
          commits only its reflog has. Its note, review comments and turn history are deleted.
        </p>
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <Dialog.Submit disabled={busy || !plan || plan.error !== null}>
          {busy ? "Archiving…" : risks.length > 0 ? "Archive anyway" : "Archive"}
        </Dialog.Submit>
      </Dialog.Footer>
    </Dialog>
  );
}

/** Every archived worktree, the latest first, of the projects no longer in Hive too. */
export function ArchivesDialog() {
  const { list, failure } = useHive((s) => s.archiving);
  const projects = useHive((s) => s.projects);
  useEffect(() => void transport.listArchives(), []);
  const archives = list?.archives ?? [];
  const bytes = archives.reduce((sum, a) => sum + a.bytes, 0);
  const nameOf = (id: string) => projects?.[id]?.name ?? id.slice(id.lastIndexOf("/") + 1);
  return (
    <Dialog className="archives">
      <Dialog.Header>Archived worktrees</Dialog.Header>
      <Dialog.Body>
        {failure && <Alert>{failure}</Alert>}
        {list?.error && <Alert>{`Some cannot be read:\n${list.error}`}</Alert>}
        {!list && (
          <p className="field-help" role="status">
            Loading…
          </p>
        )}
        {list && archives.length === 0 && (
          <p>
            No archived worktrees. “Archive…” in a worktree's menu saves it here and removes its
            folder.
          </p>
        )}
        {archives.length > 0 && (
          <ul className="archive-list hive-scroll" aria-label="Archived worktrees">
            {archives.map((archive) => (
              <li key={archive.id} className="archive-row">
                <div className="archive-main">
                  <strong className="label" title={archive.path}>
                    {archive.name}
                  </strong>
                  <span className="field-help">
                    {archiveFacts(archive, nameOf(archive.project))}
                  </span>
                  {archive.session && (
                    <span className="field-help label" title={archive.session}>
                      {archive.session}
                    </span>
                  )}
                </div>
                <button
                  type="button"
                  className="secondary"
                  aria-label={`Restore ${archive.name}…`}
                  onClick={() => askBack(archive)}
                >
                  Restore…
                </button>
                <button
                  type="button"
                  className="secondary"
                  aria-label={`Delete the archive of ${archive.name}…`}
                  onClick={() => askDelete(archive)}
                >
                  Delete…
                </button>
              </li>
            ))}
          </ul>
        )}
      </Dialog.Body>
      <Dialog.Footer
        line={
          archives.length > 0 && (
            <span>
              {archives.length} archived · {memoryText(bytes)} on disk
            </span>
          )
        }
      >
        <Dialog.Cancel>Close</Dialog.Cancel>
      </Dialog.Footer>
    </Dialog>
  );
}

/** Asks before restoring an archived worktree, with where and on what it comes back. */
export function RestoreArchiveDialog() {
  const back = useHive((s) => s.archiving.back);
  const created = useHive((s) => s.worktreeDialog.created);
  const looking = back?.plan === null;
  const id = back?.id;
  useEffect(() => {
    if (looking && id !== undefined) void transport.planArchiveRestore(id);
  }, [looking, id]);
  useEffect(() => {
    if (back?.busy && back.plan && created?.path === back.plan.path) {
      cameBack(back.plan, back.name, created.notes);
    }
  }, [back, created]);
  if (!back) return null;
  const { plan, busy, refused } = back;
  const ready = plan !== null && plan.error === null;
  return (
    <Dialog
      busy={busy}
      focus="button.primary"
      onClose={() => openModal("archives")}
      onSubmit={confirmBack}
    >
      <Dialog.Header subject={back.name}>Restore worktree</Dialog.Header>
      <Dialog.Body>
        <p role="status">
          {plan
            ? ready && "It comes back with its changes, and stays archived until you delete it."
            : "Looking at how it comes back…"}
        </p>
        {refused && refused !== plan?.error && <Alert>{refused}</Alert>}
        {plan?.error && <Alert>{plan.error}</Alert>}
        {plan?.notes.map((note) => (
          <p key={note} className="field-warning archive-note">
            {note}
          </p>
        ))}
        {plan?.resume && (
          <p className="field-help">
            A terminal opens there with <code>claude --resume</code> typed: press Enter to go on
            with its session.
          </p>
        )}
      </Dialog.Body>
      <Dialog.Footer
        line={
          ready && (
            <>
              <Fact name="folder">{plan.path}</Fact>
              <Fact name="branch">{plan.branch ?? "none"}</Fact>
            </>
          )
        }
      >
        <Dialog.Cancel />
        <Dialog.Submit disabled={busy || !ready}>{busy ? "Restoring…" : "Restore"}</Dialog.Submit>
      </Dialog.Footer>
    </Dialog>
  );
}

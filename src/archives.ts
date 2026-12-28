import type { Archive, ArchiveRestorePlan, WorktreeUse } from "./protocol";
import { memoryText } from "./resources";
import { ago } from "./sessions";
import { type Archiving, ask, findWorktree, openModal, select, showNotice, useHive } from "./store";
import { resumeRefused, resumeTerminal } from "./terminals";
import { transport } from "./transport";

// Archived worktrees (38.13). The service saves, removes and restores (#37); here is what the
// dialogs ask it, and what its answers change.

type Asked = NonNullable<Archiving["asked"]>;
type Back = NonNullable<Archiving["back"]>;

const patch = (part: (archiving: Archiving) => Partial<Archiving>) =>
  useHive.setState((s) => ({ archiving: { ...s.archiving, ...part(s.archiving) } }));

const setAsked = (asked: Asked) => patch(() => ({ asked }));
const setBack = (back: Back) => patch(() => ({ back }));

/** Asks before archiving the worktree at `path`, with what is not kept. */
export function openArchive(path: string): void {
  const name = findWorktree(useHive.getState().projects, path)?.name ?? path;
  setAsked({ path, name, plan: null, busy: false, refused: null });
  openModal("archive-worktree", null, path);
}

/** The archived worktrees, of every project. */
export function openArchives(): void {
  patch(() => ({ failure: null }));
  openModal("archives");
}

/**
 * The user agreed to the plan shown: the service archives as it says, or not at all. Asked again
 * after a refusal, it goes on although something runs there or the archive script fails.
 */
export function confirmArchive(): void {
  const { asked } = useHive.getState().archiving;
  if (!asked?.plan || asked.plan.error || asked.busy) return;
  setAsked({ ...asked, busy: true });
  transport
    .archiveWorktree(asked.path, asked.plan.token, asked.refused !== null)
    .catch((error: unknown) => setAsked({ ...asked, refused: String(error) }));
}

/** Asks before restoring `archive`, with where it comes back. */
export function askBack({ id, name }: Archive): void {
  setBack({ id, name, plan: null, busy: false, refused: null });
  openModal("restore-archive");
}

/** The user agreed to where it comes back. */
export function confirmBack(): void {
  const { back } = useHive.getState().archiving;
  if (!back?.plan || back.plan.error || back.busy) return;
  const { path, branch } = back.plan;
  setBack({ ...back, busy: true, refused: null });
  transport
    .restoreArchive(back.id, path, branch)
    .catch((error: unknown) => setBack({ ...back, refused: String(error) }));
}

/**
 * The archive of `plan` is a worktree again: it is shown, and its Claude session is typed in a new
 * terminal, where the user presses Enter (D36.2). `notes` are what its creation says.
 */
export function cameBack({ path, resume }: ArchiveRestorePlan, name: string, notes: string[]) {
  patch(() => ({ back: null }));
  openModal(null);
  select(path);
  showNotice("info", `Restored ${name}`, notes.join("\n") || undefined);
  if (!resume) return;
  const typed = { id: resume, fork: false, typed: true, cwd: path };
  resumeTerminal(typed).catch((error: unknown) => {
    const why = resumeRefused(error) ? error.message : String(error);
    showNotice("error", `Cannot resume the session in ${path}`, why);
  });
}

/** Asks before deleting `archive` for good; the list is shown again either way. */
export function askDelete({ id, name, changed }: Archive): void {
  patch(() => ({ failure: null }));
  const files = changed > 0 ? ` with its ${filesText(changed)} not committed` : "";
  ask({
    title: "Delete this archive?",
    text: `The archive of ${name}${files} is deleted for good, and so are its commits that no branch has.`,
    action: "Delete",
    back: "archives",
    run: () => void transport.deleteArchive(id),
  });
}

/** "1 file", "3 files". */
export const filesText = (n: number) => `${n} file${n === 1 ? "" : "s"}`;

/** What an archive's row says of it, after its name. */
export function archiveFacts(archive: Archive, project: string): string {
  const { branch, archived_ms, restored_ms, changed, bytes } = archive;
  return [
    project,
    branch ?? "no branch",
    `archived ${ago(archived_ms)}`,
    restored_ms !== null && `restored ${ago(restored_ms)}`,
    changed > 0 && `${filesText(changed)} not committed`,
    memoryText(bytes),
  ]
    .filter(Boolean)
    .join(" · ");
}

/** What a worktree takes on disk and when it was last used. */
export const diskText = ({ bytes, partial, last_use_ms }: WorktreeUse) =>
  `${partial ? "at least " : ""}${memoryText(bytes)} · used ${ago(last_use_ms)}`;

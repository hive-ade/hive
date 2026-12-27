import {
  ArrowUpIcon,
  BinocularsIcon,
  BroomIcon,
  CopyIcon,
  FolderOpenIcon,
  GitBranchIcon,
  GitMergeIcon,
  NoteIcon,
  PencilSimpleIcon,
  PlayIcon,
  PlusIcon,
  TerminalWindowIcon,
  TrashIcon,
} from "@phosphor-icons/react";
import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { openPush } from "../git";
import { useShortcut } from "../keymap";
import type { Worktree } from "../protocol";
import { runScript, worktreeScripts } from "../scripts";
import {
  findWorktree,
  mayChange,
  mayOwn,
  onRemote,
  openMenu,
  openModal,
  openNote,
  openProjectMenu,
  owner,
  showNotice,
  useHive,
} from "../store";
import { openTerminal, showOpenFailure } from "../terminals";
import { transport } from "../transport";
import { Dialog } from "../ui/Dialog";
import { openInEditor } from "../viewer/external";
import { isMac } from "../window";
import { askRemoveProject } from "./ConfirmDialog";
import { ICON } from "./icons";

const closeMenu = () => openMenu(null);

/** A menu's enabled items: actions, and settings it switches (the bell's, 29.16). */
const ITEMS = "[role=menuitem]:not(:disabled), [role=menuitemcheckbox]:not(:disabled)";

const itemsOf = (menu: HTMLElement) => [...menu.querySelectorAll<HTMLElement>(ITEMS)];

/**
 * Up/down move between the menu's enabled items, wrapping around; from the menu itself, to its last
 * and first. Esc and Tab close it.
 */
function moveInMenu(event: KeyboardEvent<HTMLElement>, onClose: () => void): void {
  const items = itemsOf(event.currentTarget);
  const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
  const on = items.indexOf(document.activeElement as HTMLElement);
  const at = on < 0 && step === -1 ? 0 : on;
  if (event.key === "Escape" || event.key === "Tab") onClose();
  else if (step) items[(at + step + items.length) % items.length]?.focus();
  else return;
  event.preventDefault();
}

/**
 * A context menu at `at` (kept inside the window), focused on its first enabled item, or on itself
 * when it has none (its label and `describedBy` then say what it holds, 34.1). It closes
 * (`onClose`, which must not change between renders) on a click outside it and its `anchor`
 * (the button that toggles it, if any), Esc, Tab, scrolling outside it, resizing or the window
 * losing focus.
 */
export function ContextMenu(props: {
  at: { x: number; y: number };
  label: string;
  onClose: () => void;
  anchor?: HTMLElement | null;
  className?: string;
  /** The ids of what in it is not an item but is read with it (a heading, a note). */
  describedBy?: string;
  children: ReactNode;
}) {
  const { at, onClose, anchor } = props;
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const outside = (e: Event) => {
      const target = e.target as Node;
      if (!ref.current?.contains(target) && !anchor?.contains(target)) onClose();
    };
    document.addEventListener("pointerdown", outside, true);
    document.addEventListener("scroll", outside, true);
    window.addEventListener("blur", onClose);
    window.addEventListener("resize", onClose);
    return () => {
      document.removeEventListener("pointerdown", outside, true);
      document.removeEventListener("scroll", outside, true);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("resize", onClose);
    };
  }, [onClose, anchor]);
  // Closed with Esc, Tab or an item, focus goes back where it was (9.24), not to `<body>`;
  // unless it moved on meanwhile (a dialog the item opened, a click elsewhere).
  useLayoutEffect(() => {
    const before = document.activeElement as HTMLElement | null;
    const el = ref.current as HTMLDivElement;
    return () => {
      const now = document.activeElement;
      if (!now || now === document.body || el.contains(now)) before?.focus();
    };
  }, []);
  useLayoutEffect(() => {
    const el = ref.current as HTMLDivElement;
    el.style.left = `${Math.max(0, Math.min(at.x, window.innerWidth - el.offsetWidth))}px`;
    el.style.top = `${Math.max(0, Math.min(at.y, window.innerHeight - el.offsetHeight))}px`;
    // A disabled item cannot take the focus (the terminal menu's Copy with no selection).
    (el.querySelector<HTMLElement>(ITEMS) ?? el).focus();
  }, [at]);
  // The item the focus was on is gone (a row of the bell's, 36.11): the focus goes to the same
  // one drawn elsewhere (`data-item`), else to the item now in its place, else to the menu.
  const last = useRef<{ place: number; item: string | undefined }>({ place: 0, item: undefined });
  const remember = () => {
    const place = itemsOf(ref.current as HTMLDivElement).indexOf(
      document.activeElement as HTMLElement,
    );
    if (place < 0) return;
    last.current = { place, item: (document.activeElement as HTMLElement).dataset.item };
  };
  useLayoutEffect(() => {
    if (document.activeElement !== document.body) return remember();
    const el = ref.current as HTMLDivElement;
    const items = itemsOf(el);
    const { place, item } = last.current;
    const same = item && items.find((i) => i.dataset.item === item);
    (same || items[Math.min(place, items.length - 1)] || el).focus();
  });
  return (
    <div
      ref={ref}
      className={props.className ? `context-menu ${props.className}` : "context-menu"}
      role="menu"
      aria-label={props.label}
      aria-describedby={props.describedBy}
      tabIndex={-1}
      onFocus={remember}
      onKeyDown={(e) => moveInMenu(e, onClose)}
    >
      {props.children}
    </div>
  );
}

/**
 * A worktree row's context menu (right click). What it does is the service's: deleting and
 * renaming go through their dialogs, "Open in Explorer" ("Reveal in Finder" on macOS) asks for
 * the folder's path as the OS sees it.
 */
export function WorktreeMenu() {
  const menu = useHive((s) => s.menu);
  const w = useHive((s) => findWorktree(s.projects, s.menu?.worktree ?? null));
  const project = useHive((s) => owner(s.projects, w?.id ?? null)?.id);
  const listed = useHive((s) => (w ? s.scripts[w.path] : undefined));
  const settings = useHive((s) => s.settings);
  // A remote space's folder is not on this Mac (26.18).
  const remote = useHive(onRemote);
  // What the user's role on a joined Hive allows (29.13c): the rest is not offered.
  const change = useHive(mayChange);
  const own = useHive(mayOwn);
  const path = menu && w?.path;
  // The repository's scripts too (23.4); the settings' until the service answers.
  useEffect(() => {
    if (path && change) void transport.listScripts(path);
  }, [path, change]);

  if (!menu || !w) return null;
  const runs = worktreeScripts(listed, settings, project);
  const act = (action: () => void) => () => {
    closeMenu();
    action();
  };
  const copy = () =>
    navigator.clipboard
      .writeText(w.path)
      .then(() => showNotice("info", `Copied ${w.path}`))
      .catch((error) => showNotice("error", `Cannot copy the path: ${error}`));
  return (
    <ContextMenu at={menu} label={`Worktree ${w.name}`} onClose={closeMenu}>
      {change && (
        <button
          type="button"
          role="menuitem"
          onClick={act(() => showOpenFailure(openTerminal(w.path)))}
        >
          <TerminalWindowIcon {...ICON} />
          New terminal here
        </button>
      )}
      {(change ? runs : []).map((run) => (
        <button
          type="button"
          role="menuitem"
          key={run.name}
          title={run.command}
          onClick={act(() => showOpenFailure(runScript(w.path, run)))}
        >
          <PlayIcon {...ICON} />
          Run: {run.name}
        </button>
      ))}
      <button type="button" role="menuitem" onClick={act(copy)}>
        <CopyIcon {...ICON} />
        Copy path
      </button>
      {/* A remote space's folder is not on this Mac (26.18). */}
      {!remote && (
        <button type="button" role="menuitem" onClick={act(() => openInEditor(w.path, "", true))}>
          <FolderOpenIcon {...ICON} />
          {isMac() ? "Reveal in Finder" : "Show in Explorer"}
        </button>
      )}
      {/* 27.6: asked in its dialog, never forced. */}
      {own && (
        <button
          type="button"
          role="menuitem"
          disabled={!w.branch || !project}
          title={w.branch ? undefined : "This worktree is on no branch"}
          onClick={act(() => openPush(project as string, w))}
        >
          <ArrowUpIcon {...ICON} />
          Push…
        </button>
      )}
      {/* 36.12: the owner's alone; a teammate is never sent one. */}
      {own && (
        <button
          type="button"
          role="menuitem"
          onClick={act(() => openNote({ kind: "worktree", path: w.path }, w.name))}
        >
          <NoteIcon {...ICON} />
          Note…
        </button>
      )}
      {change && <WorktreeChanges worktree={w} act={act} />}
    </ContextMenu>
  );
}

/** What a worktree's menu offers to change it (a Viewer's has none, 29.13c). */
function WorktreeChanges({
  worktree: w,
  act,
}: {
  worktree: Worktree;
  act: (action: () => void) => () => void;
}) {
  const renameWhy = w.main
    ? "The main worktree cannot be renamed"
    : !w.claude
      ? "Only worktrees under .claude/worktrees can be renamed"
      : undefined;
  return (
    <>
      <hr />
      <button
        type="button"
        role="menuitem"
        disabled={!w.branch}
        title={w.branch ? undefined : "A detached worktree has no branch to review"}
        onClick={act(() => openModal("review-worktree", null, w.id))}
      >
        <BinocularsIcon {...ICON} />
        Review in a new worktree…
      </button>
      {w.review_of && (
        <>
          <button
            type="button"
            role="menuitem"
            onClick={act(() => openModal("bring-back", null, w.id))}
          >
            <GitMergeIcon {...ICON} />
            Bring changes back…
          </button>
          <button
            type="button"
            role="menuitem"
            className="danger"
            onClick={act(() => openModal("discard-review", null, w.id))}
          >
            <TrashIcon {...ICON} />
            Discard review…
          </button>
        </>
      )}
      <hr />
      <button
        type="button"
        role="menuitem"
        disabled={renameWhy !== undefined}
        title={renameWhy}
        onClick={act(() => openModal("rename-worktree", null, w.id))}
      >
        <PencilSimpleIcon {...ICON} />
        Rename…
      </button>
      <button
        type="button"
        role="menuitem"
        className="danger"
        disabled={w.main}
        title={w.main ? "The main worktree cannot be deleted" : undefined}
        onClick={act(() => openModal("remove-worktree", null, w.id))}
      >
        <TrashIcon {...ICON} />
        Delete…
      </button>
    </>
  );
}

const closeProjectMenu = () => openProjectMenu(null);

/** A project row's context menu (right click). */
export function ProjectMenu() {
  const menu = useHive((s) => s.projectMenu);
  const project = useHive((s) => s.projects?.[menu?.project ?? ""]);
  const newKeys = useShortcut("new-worktree");
  // What the user's role on a joined Hive allows (29.13c): a Viewer's menu has nothing, nor a
  // Collaborator's of a group.
  const change = useHive(mayChange);
  const own = useHive(mayOwn);
  // A group (14.1) has no worktrees; a group's repository leaves only with its group. A folder
  // project (23.1) can become a repository.
  const group = !!project?.group;
  const folder = !!project?.folder;
  if (!menu || !change || (group && !own)) return null;
  const dialog = (modal: "new-worktree" | "remove-merged") => () => {
    closeProjectMenu();
    openModal(modal, menu.project);
  };
  return (
    <ContextMenu at={menu} label="Project" onClose={closeProjectMenu}>
      {folder && own && (
        <>
          <button
            type="button"
            role="menuitem"
            title="Run git init in this folder: it becomes a git project"
            onClick={() => {
              closeProjectMenu();
              void transport.initGit(menu.project);
            }}
          >
            <GitBranchIcon {...ICON} />
            Initialize git
          </button>
          <hr />
        </>
      )}
      {!group && (
        <>
          <button type="button" role="menuitem" onClick={dialog("new-worktree")}>
            <PlusIcon {...ICON} />
            New worktree… {newKeys && <kbd>{newKeys}</kbd>}
          </button>
          <button type="button" role="menuitem" onClick={dialog("remove-merged")}>
            <BroomIcon {...ICON} />
            Remove merged worktrees…
          </button>
        </>
      )}
      {!project?.parent && own && (
        <>
          {!group && <hr />}
          <button
            type="button"
            role="menuitem"
            className="danger"
            onClick={() => {
              closeProjectMenu();
              askRemoveProject(menu.project);
            }}
          >
            <TrashIcon {...ICON} />
            {group && !folder ? "Remove group…" : "Remove project…"}
          </button>
        </>
      )}
    </ContextMenu>
  );
}

/** A linked worktree the service reports merged into the main worktree's branch, with no changes. */
const removable = (w: Worktree) => !w.main && w.status?.merged && w.status.changes === 0;

/**
 * Removing a project's merged, clean worktrees at once: each checked one gets a plain
 * `remove_worktree` (never `--force`), and its own result. Nothing is ever merged (#12).
 */
export function RemoveMergedDialog() {
  const project = useHive((s) => s.projects?.[s.modalProject ?? ""]);
  const failures = useHive((s) => s.worktreeDialog.removeFailures);
  // As listed when the dialog opened: a removed worktree stays, with its result.
  const [listed] = useState(() => project?.worktrees.filter(removable) ?? []);
  const [unchecked, setUnchecked] = useState<Set<string>>(new Set());
  const [sent, setSent] = useState<Set<string>>(new Set());
  const present = new Set(project?.worktrees.map((w) => w.path));
  const chosen = listed.filter((w) => !unchecked.has(w.path) && !sent.has(w.path));
  const toggle = (path: string) =>
    setUnchecked((was) => {
      const next = new Set(was);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  const result = (path: string) => failures[path] ?? (present.has(path) ? "Removing…" : "Removed");
  return (
    // Destructive: Close has the focus, so Enter removes nothing (R32.4.1).
    <Dialog
      destructive
      onSubmit={() => {
        for (const w of chosen) {
          // Not sent (a toast says why): the row is no longer "Removing…".
          transport
            .removeWorktree(w.path, false)
            .catch(() => setSent((was) => new Set([...was].filter((path) => path !== w.path))));
        }
        setSent(new Set([...sent, ...chosen.map((w) => w.path)]));
      }}
    >
      <Dialog.Header>Remove merged worktrees</Dialog.Header>
      <Dialog.Body>
        {listed.length === 0 ? (
          <p>No merged worktrees without changes.</p>
        ) : (
          <>
            <p className="field-help">
              Every commit of these is on the main worktree's branch and they have no changes. Their
              branches are kept.
            </p>
            <ul className="merged-list">
              {listed.map((w) => (
                <li key={w.path} className="merged-item">
                  <label>
                    <input
                      type="checkbox"
                      checked={!unchecked.has(w.path)}
                      disabled={sent.has(w.path)}
                      onChange={() => toggle(w.path)}
                    />
                    <span className="label">{w.name}</span>
                    <span className="field-help">
                      last commit {new Date(w.status?.last_commit_ms ?? 0).toLocaleDateString()}
                    </span>
                  </label>
                  {sent.has(w.path) && (
                    <span className={failures[w.path] ? "field-error" : "field-help"} role="status">
                      {result(w.path)}
                    </span>
                  )}
                </li>
              ))}
            </ul>
          </>
        )}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel>Close</Dialog.Cancel>
        <button type="submit" className="primary danger" disabled={chosen.length === 0}>
          Remove ({chosen.length})
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

/**
 * Deleting a worktree (Delete worktree, Discard review): the first attempt is plain; when the
 * service refuses it (changes, or a process working there) the reason shows and the button
 * becomes "<verb> anyway" (`--force`). Opened on Cancel, and on Cancel again after a refusal
 * (R32.4.1): Enter, then Enter again, deletes nothing. `children` say what goes and what stays.
 */
export function DeleteWorktreeDialog(props: {
  worktree: Worktree;
  title: string;
  verb: string;
  remove: (path: string, force: boolean) => Promise<unknown>;
  children: ReactNode;
}) {
  const { worktree: w, verb } = props;
  const failure = useHive((s) => s.worktreeDialog.failure);
  const failed = failure?.path === w.path && failure.name === null ? failure.message : null;
  return (
    <Dialog destructive refusal={failed} onSubmit={() => void props.remove(w.path, !!failed)}>
      <Dialog.Header>{props.title}</Dialog.Header>
      <Dialog.Body>
        {props.children}
        {failed && (
          <p className="field-error" role="alert">
            {failed}
          </p>
        )}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <button type="submit" className="primary danger">
          {failed ? `${verb} anyway` : verb}
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

/** Deleting a worktree from its menu. The branch is always kept. */
export function RemoveWorktreeDialog() {
  const w = useHive((s) => findWorktree(s.projects, s.modalWorktree));
  if (!w) return null;
  return (
    <DeleteWorktreeDialog
      worktree={w}
      title="Delete worktree"
      verb="Delete"
      remove={(path, force) => transport.removeWorktree(path, force)}
    >
      <p>
        Delete <strong>{w.name}</strong> and its folder <code>{w.path}</code>?
      </p>
      {w.branch && (
        <p className="field-help">
          The branch <code>{w.branch}</code> is kept.
        </p>
      )}
    </DeleteWorktreeDialog>
  );
}

/**
 * Renaming a Claude worktree from its menu: the name is checked by the service as the user
 * types (#33), and the folder and its `worktree-<name>` branch move together.
 */
export function RenameWorktreeDialog() {
  const w = useHive((s) => findWorktree(s.projects, s.modalWorktree));
  const project = useHive((s) => owner(s.projects, s.modalWorktree)?.id ?? "");
  const { nameChecks, failure } = useHive((s) => s.worktreeDialog);
  const [name, setName] = useState(w?.name ?? "");
  useEffect(() => void transport.validateWorktreeName(project, name), [project, name]);
  if (!w) return null;

  const check = nameChecks[name]?.project === project ? nameChecks[name] : null;
  const failed = failure?.path === w.path && failure.name === name ? failure.message : null;
  const same = name === w.name;
  const error = failed ?? (name && !same ? check?.error : null);
  const canRename = !same && check?.error === null && !failed;
  // The branch follows only while the worktree is still on its own `worktree-<name>`.
  const ownBranch = w.branch === `worktree-${w.name}`;
  return (
    <Dialog
      focus="input[name=name]"
      onSubmit={() => {
        if (canRename) void transport.renameWorktree(w.path, name);
      }}
    >
      <Dialog.Header>Rename worktree</Dialog.Header>
      <Dialog.Body>
        <div className="field">
          <label htmlFor="rename-worktree-name">New name</label>
          <input
            id="rename-worktree-name"
            name="name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            spellCheck={false}
            autoComplete="off"
            aria-invalid={Boolean(error)}
          />
          {error && (
            <span className="field-error" role="alert">
              {error}
            </span>
          )}
        </div>
        <div className="plan">
          <div>
            <span className="plan-label">Folder: </span>
            {check?.folder}
          </div>
          <div>
            <span className="plan-label">Branch: </span>
            {ownBranch ? check?.branch : `${w.branch ?? "detached"} (unchanged)`}
          </div>
        </div>
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <button type="submit" className="primary" disabled={!canRename}>
          Rename
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

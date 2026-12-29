import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { LOST } from "../archiveAnswers";
import { diskText, filesText, openArchive, openArchives } from "../archives";
import { openPush } from "../git";
import { useShortcut } from "../keymap";
import type { AgentState, Worktree } from "../protocol";
import { runScript, worktreeScripts } from "../scripts";
import { ago } from "../sessions";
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
import { fileName } from "../tabs";
import { openTerminal, showOpenFailure } from "../terminals";
import { transport } from "../transport";
import { Dialog, Fact, useWaiting } from "../ui/Dialog";
import { focusHolder } from "../ui/focus";
import { openInEditor } from "../viewer/external";
import { isMac } from "../window";
import { askRemoveProject } from "./ConfirmDialog";
import { StateCell } from "./StateCell";

const closeMenu = () => openMenu(null);

/** The least room between a menu and the window's edges: `--space-4`, as its largest size leaves. */
const MENU_MARGIN = 8;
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
 * What a menu is about, its first line (36.1): its name, a `literal` (a branch, a file) in the
 * terminal's font, after an agent's state; and the path it is at.
 */
type MenuSubject = { name: string; literal?: true; state?: AgentState; path?: string };

/** A file or a folder as a menu's subject: its name, then the folder it is in. */
export const fileSubject = (path: string): MenuSubject => ({
  name: fileName(path),
  literal: true,
  path: path.slice(0, Math.max(0, path.lastIndexOf("/"))),
});

/**
 * A fixed menu's own size. Measured at the window's corner: where it is now, an edge near it
 * would squeeze it, and its lines wrap.
 */
export function menuSize(el: HTMLElement) {
  el.style.left = "0";
  el.style.top = "0";
  return { width: el.offsetWidth, height: el.offsetHeight };
}

/** Puts a menu at `at`, clear of the window's edges: its corners and last item are never cut. */
function placeMenu(el: HTMLElement, at: { x: number; y: number }) {
  const inside = (from: number, size: number, room: number) =>
    `${Math.max(MENU_MARGIN, Math.min(from, room - size - MENU_MARGIN))}px`;
  const { width, height } = menuSize(el);
  el.style.left = inside(at.x, width, window.innerWidth);
  el.style.top = inside(at.y, height, window.innerHeight);
}

/** An item's words, when they are the user's (a session's title): one line, whole in its `title`. */
export const MenuLabel = ({ children }: { children: string }) => (
  <span className="menu-label" title={children}>
    {children}
  </span>
);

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
  /** What was clicked, named atop the menu (36.1). */
  subject?: MenuSubject | null;
  /** The ids of what in it is not an item but is read with it (a heading, a note). */
  describedBy?: string;
  children: ReactNode;
}) {
  const { at, onClose, anchor } = props;
  const subjectId = useId();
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
    const before = focusHolder();
    const el = ref.current as HTMLDivElement;
    return () => {
      const now = document.activeElement;
      if (!now || now === document.body || el.contains(now)) before?.focus();
    };
  }, []);
  useLayoutEffect(() => {
    const el = ref.current as HTMLDivElement;
    placeMenu(el, at);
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
  // What is in it may come later (a worktree's scripts) and make it taller.
  useLayoutEffect(() => placeMenu(ref.current as HTMLDivElement, at));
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
      aria-describedby={
        [props.subject && subjectId, props.describedBy].filter(Boolean).join(" ") || undefined
      }
      tabIndex={-1}
      onFocus={remember}
      onKeyDown={(e) => moveInMenu(e, onClose)}
    >
      {props.subject && (
        // The menu's description, read from here; a menu has only items for children.
        <div className="menu-subject" id={subjectId} aria-hidden>
          {props.subject.state && <StateCell state={props.subject.state} />}
          <span
            className="menu-name"
            data-literal={props.subject.literal}
            title={props.subject.name}
          >
            {props.subject.name}
          </span>
          {props.subject.path && (
            <span className="menu-path" title={props.subject.path}>
              {/* Read left to right in a line cut at its start. */}
              <bdi>{props.subject.path}</bdi>
            </span>
          )}
        </div>
      )}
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
      .then(() => showNotice("info", "Copied", w.path))
      .catch((error) => showNotice("error", "Cannot copy the path", String(error)));
  return (
    <ContextMenu
      at={menu}
      label={`Worktree ${w.name}`}
      onClose={closeMenu}
      subject={{ name: w.name, literal: true, path: w.path }}
    >
      {change && (
        <button
          type="button"
          role="menuitem"
          onClick={act(() => showOpenFailure(openTerminal(w.path)))}
        >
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
          Run <code className="menu-label">{run.name}</code>
        </button>
      ))}
      <button type="button" role="menuitem" onClick={act(copy)}>
        Copy path
      </button>
      {/* A remote space's folder is not on this Mac (26.18). */}
      {!remote && (
        <button type="button" role="menuitem" onClick={act(() => openInEditor(w.path, "", true))}>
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
  const own = useHive(mayOwn);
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
        Review in a new worktree…
      </button>
      {w.review_of && (
        <>
          <button
            type="button"
            role="menuitem"
            onClick={act(() => openModal("bring-back", null, w.id))}
          >
            Bring changes back…
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={act(() => openModal("discard-review", null, w.id))}
          >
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
        Rename…
      </button>
      {/* 38.13: the owner's alone; a review is brought back or discarded. */}
      {own && !w.review_of && (
        <button
          type="button"
          role="menuitem"
          disabled={w.main}
          title={w.main ? "The main worktree cannot be archived" : undefined}
          onClick={act(() => openArchive(w.path))}
        >
          Archive…
        </button>
      )}
      <button
        type="button"
        role="menuitem"
        disabled={w.main}
        title={w.main ? "The main worktree cannot be deleted" : undefined}
        onClick={act(() => openModal("remove-worktree", null, w.id))}
      >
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
    <ContextMenu
      at={menu}
      label="Project"
      onClose={closeProjectMenu}
      subject={project && { name: project.name, path: project.id }}
    >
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
            Initialize git
          </button>
          <hr />
        </>
      )}
      {!group && (
        <>
          <button type="button" role="menuitem" onClick={dialog("new-worktree")}>
            New worktree… {newKeys && <kbd>{newKeys}</kbd>}
          </button>
          <button type="button" role="menuitem" onClick={dialog("remove-merged")}>
            Remove merged worktrees…
          </button>
          {own && !folder && (
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                closeProjectMenu();
                openArchives();
              }}
            >
              Archived worktrees…
            </button>
          )}
        </>
      )}
      {!project?.parent && own && (
        <>
          {!group && <hr />}
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              closeProjectMenu();
              askRemoveProject(menu.project);
            }}
          >
            {group && !folder ? "Remove group…" : "Remove project…"}
          </button>
        </>
      )}
    </ContextMenu>
  );
}

/** A linked worktree the service reports merged into the main worktree's branch, with no changes. */
const removable = (w: Worktree) => !w.main && !!w.status?.merged && w.status.changes === 0;

/**
 * Why an idle worktree that is not merged is archived, not removed: what removing it would lose
 * (its branch, when it has one, keeps its commits).
 */
function losing(w: Worktree): string | null {
  if (!w.status) return "Git could not tell its changes";
  const { changes } = w.status;
  if (changes > 0) return `${filesText(changes)} not committed`;
  return w.branch ? null : "Its commits are on no branch";
}

/** One worktree of the removal's list: a box to choose it, what it takes, and its result. */
function RemovalRow(props: {
  worktree: Worktree;
  checked: boolean;
  /** Being removed, or done: what came of it. */
  result: { text: string; failed: boolean } | null;
  use: string;
  /** Why it is not removed here; Archive is offered. */
  why?: string | null;
  onToggle: () => void;
}) {
  const { worktree: w, result, why } = props;
  const facts = `last commit ${ago(w.status?.last_commit_ms ?? 0)}${props.use && ` · ${props.use}`}`;
  return (
    <li className="merged-item">
      <label>
        <input
          type="checkbox"
          checked={props.checked}
          disabled={result !== null || !!why}
          onChange={props.onToggle}
        />
        <span className="label" title={w.name}>
          {w.name}
        </span>
        <span className="field-help">{facts}</span>
      </label>
      {why && !result && (
        <span className="merged-why">
          <span className="field-help">{why}</span>
          <button
            type="button"
            className="secondary"
            aria-label={`Archive ${w.name}…`}
            onClick={() => openArchive(w.path)}
          >
            Archive…
          </button>
        </span>
      )}
      {/* Always here, empty until then: a status added with its text is not announced. */}
      <span
        className={result?.failed ? "said-region field-error" : "said-region field-help"}
        role="status"
      >
        {result?.text}
      </span>
    </li>
  );
}

/**
 * Removing a project's merged, clean worktrees at once: each checked one gets a plain
 * `remove_worktree` (never `--force`), and its own result. Nothing is ever merged (#12). Those the
 * service measures as idle are listed too (38.13): none is chosen but by the user, and one that
 * would lose something is only archived.
 */
export function RemoveMergedDialog() {
  const id = useHive((s) => s.modalProject);
  const project = useHive((s) => s.projects?.[id ?? ""]);
  const failures = useHive((s) => s.worktreeDialog.removeFailures);
  const uses = useHive((s) => s.archiving.uses);
  const own = useHive(mayOwn);
  // As listed when the dialog opened: a removed worktree stays, with its result.
  const [all] = useState(() => project?.worktrees.filter((w) => !w.main) ?? []);
  const merged = all.filter(removable);
  const [toggled, setToggled] = useState<Set<string>>(new Set());
  const [sent, setSent] = useState<Set<string>>(new Set());
  // Measured only while the dialog is open: it reads every file's size (38.13).
  useEffect(() => {
    if (!own || !id) return;
    useHive.setState((s) => ({ archiving: { ...s.archiving, uses: {} } }));
    void transport.measureWorktrees(id);
    return () => void transport.stopMeasuring();
  }, [own, id]);
  const idle = own ? all.filter((w) => !removable(w) && uses[w.path]?.idle) : [];
  const present = new Set(project?.worktrees.map((w) => w.path));
  // The merged ones are chosen from the start, the others by hand.
  const checked = (w: Worktree) => removable(w) !== toggled.has(w.path);
  const chosen = [...merged, ...idle.filter((w) => !losing(w))].filter(
    (w) => checked(w) && !sent.has(w.path),
  );
  const toggle = (path: string) =>
    setToggled((was) => {
      const next = new Set(was);
      if (!next.delete(path)) next.add(path);
      return next;
    });
  const result = (path: string) => {
    if (!sent.has(path)) return null;
    const failure = failures[path];
    const text = failure ?? (present.has(path) ? "Removing…" : "Removed");
    return { text, failed: failure !== undefined };
  };
  const rows = (worktrees: Worktree[], why?: (w: Worktree) => string | null) => (
    <ul className="merged-list">
      {worktrees.map((w) => {
        const use = uses[w.path];
        return (
          <RemovalRow
            key={w.path}
            worktree={w}
            checked={checked(w)}
            result={result(w.path)}
            use={use ? diskText(use) : own ? "measuring…" : ""}
            why={why?.(w)}
            onToggle={() => toggle(w.path)}
          />
        );
      })}
    </ul>
  );
  const measuring = own && all.some((w) => !uses[w.path]);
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
      <Dialog.Header subject={project?.name}>Remove merged worktrees</Dialog.Header>
      <Dialog.Body>
        {merged.length === 0 ? (
          <p>No merged worktrees without changes.</p>
        ) : (
          <>
            <p className="field-help">
              Every commit of these is on the main worktree's branch and they have no changes. Their
              branches are kept.
            </p>
            {rows(merged)}
          </>
        )}
        {idle.length > 0 && (
          <section className="merged-idle" aria-label="Not used for a week, not merged">
            <h3>Not used for a week, not merged</h3>
            <p className="field-help">
              Removing one keeps its branch, with its commits. Files git ignores are lost.
            </p>
            {rows(idle, losing)}
          </section>
        )}
        {measuring && <p className="field-help">Looking for those not used for a week…</p>}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel>Close</Dialog.Cancel>
        <Dialog.Submit disabled={chosen.length === 0}>Remove ({chosen.length})</Dialog.Submit>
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
  /** The message `remove` sends, as `not_allowed` names it. */
  request: string;
  remove: (path: string, force: boolean) => Promise<unknown>;
  /** What to say of "anyway" once refused. */
  instead?: string | null;
  children: ReactNode;
}) {
  const { worktree: w, verb } = props;
  const failure = useHive((s) => s.worktreeDialog.failure);
  const failed = failure?.path === w.path && failure.name === null ? failure.message : null;
  const { waiting, lost, wait } = useWaiting((s) => s.worktreeDialog.failure);
  const wrong = lost ? `${LOST} if it was deleted, it is not in the sidebar` : failed;
  return (
    <Dialog
      destructive
      // None while it is asked again: the same one again is still a refusal.
      refusal={waiting ? null : wrong}
      onSubmit={() => wait(props.request, () => props.remove(w.path, !!failed))}
    >
      <Dialog.Header>{props.title}</Dialog.Header>
      <Dialog.Body>
        {props.children}
        {wrong && (
          <p className="field-error" role="alert">
            {wrong}
          </p>
        )}
        {failed && props.instead && <p className="field-help">{props.instead}</p>}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <Dialog.Submit waiting={waiting}>
          {waiting ? `${verb.replace(/e$/, "")}ing…` : failed ? `${verb} anyway` : verb}
        </Dialog.Submit>
      </Dialog.Footer>
    </Dialog>
  );
}

/** Deleting a worktree from its menu. The branch is always kept. */
export function RemoveWorktreeDialog() {
  const w = useHive((s) => findWorktree(s.projects, s.modalWorktree));
  const own = useHive(mayOwn);
  if (!w) return null;
  const keeps = own && !w.review_of && (w.status?.changes ?? 0) > 0;
  return (
    <DeleteWorktreeDialog
      worktree={w}
      title="Delete worktree"
      verb="Delete"
      instead={keeps ? "“Archive…” in its menu keeps the changes not committed." : null}
      request="remove_worktree"
      remove={(path, force) => transport.removeWorktree(path, force)}
    >
      <p>
        Delete <strong>{w.name}</strong> and its folder <code>{w.path}</code>?
      </p>
      <p className="field-help">
        {w.branch && (
          <>
            The branch <code>{w.branch}</code> is kept.{" "}
          </>
        )}
        Files git ignores are lost.
      </p>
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
  // What will exist: nothing of a name the service refuses, which would never be.
  const made = check?.error === null || same ? check : null;
  return (
    <Dialog
      focus="input[name=name]"
      onSubmit={() => {
        if (canRename) void transport.renameWorktree(w.path, name);
      }}
    >
      <Dialog.Header subject={w.name}>Rename worktree</Dialog.Header>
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
      </Dialog.Body>
      <Dialog.Footer
        line={
          <>
            <Fact name="folder">{made?.folder ?? ""}</Fact>
            {ownBranch ? (
              <Fact name="branch">{made?.branch ?? ""}</Fact>
            ) : (
              <Fact name="branch" note="(unchanged)">
                {w.branch ?? "detached"}
              </Fact>
            )}
          </>
        }
      >
        <Dialog.Cancel />
        <Dialog.Submit disabled={!canRename}>Rename</Dialog.Submit>
      </Dialog.Footer>
    </Dialog>
  );
}

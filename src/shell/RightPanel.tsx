import {
  ChatTextIcon,
  ClockCounterClockwiseIcon,
  FilesIcon,
  GitPullRequestIcon,
  ListMagnifyingGlassIcon,
  MagnifyingGlassIcon,
  PlayCircleIcon,
  PlusMinusIcon,
  TerminalIcon as PromptIcon,
} from "@phosphor-icons/react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  type CSSProperties,
  type DragEvent,
  Fragment,
  type KeyboardEvent,
  lazy,
  type MouseEvent,
  memo,
  type ReactNode,
  Suspense,
  useEffect,
  useId,
  useMemo,
  useReducer,
  useRef,
  useState,
} from "react";
import { useShallow } from "zustand/react/shallow";
import { rememberFile } from "../closed";
import { stageFiles } from "../git";
import { drawnHunks, hunksAwaited } from "../hunks";
import { useKeymap, withKeys } from "../keymap";
import { inSlot } from "../layout";
import { movedNote, movedSaid } from "../moved";
import { editorPart, markdownPart, usePart } from "../parts";
import { LIMITS } from "../persist";
import { inUse, isPluginView, viewId } from "../pluginViews";
import type {
  ChangedFile,
  Changes,
  DiffBase,
  FileClass,
  FileStatus,
  FileText,
  MovedBlock,
  PastTurn,
  PluginInfo,
  Project,
  ReviewComment,
  SearchMatch,
  SeenBy,
  SeenMark,
  TableText,
  Worktree,
} from "../protocol";
import { grouped, groupKey, leftToRead, seenByIn, toRead, treeKey } from "../reading";
import { askRestore, openTurnHistory, restoreFrom, turnAt, turnTime } from "../restore";
import {
  baseKey,
  diffBase,
  editOpenTable,
  type FileTarget,
  focusFilePane,
  type HiveState,
  isTable,
  isWorkbook,
  keepFile,
  mayChange,
  mayOwn,
  type OpenFile,
  onRemote,
  openFileMenu,
  type PanelView,
  panelOpen,
  panelWorktree,
  previewOf,
  renderedShown,
  setDiffBase,
  setEditing,
  setEditorNotice,
  setOpenFile,
  setRendered,
  setRightPanel,
  setSinceSeen,
  setTableShown,
  showPanelView,
  sinceSeenShown,
  tableShown,
  terminalShown,
  useHive,
  withCollapsed,
  within,
} from "../store";
import { dropFile, fileTabState, paneState } from "../tabs";
import { terminal } from "../terminals";
import { transport } from "../transport";
import { Select, type SelectOption } from "../ui/Select";
import { BufferNotes } from "../viewer/BufferNotes";
import { useBlockEdit } from "../viewer/blockEdit";
import { type EditBuffer, isDirty, isFor, notice } from "../viewer/buffer";
import { CodeStatusLine } from "../viewer/CodeStatus";
import { openInEditor } from "../viewer/external";
import { asMedia, isPage, MediaView, PagePreview, SvgPreview } from "../viewer/MediaView";
import { useRenderedPlace } from "../viewer/place";
import { noSelection, sendReference } from "../viewer/reference";
import { CommentButton, CommentInput, CommentsView } from "../viewer/review";
import { SendButton } from "../viewer/SendButton";
import { saveOpenFile } from "../viewer/save";
import { commandKey, isMac, keyText } from "../window";
import { CommitBox } from "./CommitBox";
import { CommitPicker } from "./CommitPicker";
import { askDiscard } from "./ConfirmDialog";
import { askDelete } from "./FileMenu";
import { HunkNotes } from "./HunkNotes";
import {
  BranchIcon,
  ChevronIcon,
  CloseIcon,
  ExternalIcon,
  EyeIcon,
  PlainFolderIcon,
  SeenIcon,
  TableIcon,
  TerminalIcon,
} from "./icons";
import { Late } from "./Late";
import type { Markdown as MarkdownView } from "./Markdown";
import { PluginView } from "./PluginView";
import { PullsView } from "./PullsView";
import { keepViewPlace, useKept, useKeptScroll, viewKey, viewPlace } from "./panelPlace";
import { PluginIcon } from "./pluginIcons";
import { ReferencesView } from "./ReferencesView";
import { RunsView } from "./RunsView";
import { ResizeHandle } from "./resize";
import { ScriptsView } from "./ScriptsView";
import { SearchField } from "./SearchField";
import { SessionsView } from "./SessionsView";

/**
 * How a git status shows (screen 1g): its letter (colored by CSS) and its weight when a
 * folder shows the strongest status inside. An untracked file shows as added.
 */
const STATUS: Record<FileStatus, { letter: string; rank: number }> = {
  modified: { letter: "M", rank: 1 },
  renamed: { letter: "R", rank: 2 },
  added: { letter: "A", rank: 3 },
  untracked: { letter: "A", rank: 3 },
  deleted: { letter: "D", rank: 4 },
};

/**
 * A file of the tree: a changed one, or in "All" one git lists unchanged (`status` null), or
 * one git ignores (`ignored`, shown dimmed).
 */
export type TreeFile = Omit<ChangedFile, "status"> & { status: FileStatus | null; ignored?: true };

export type FileRow =
  | {
      kind: "folder";
      key: string;
      /** Relative to the worktree. */
      path: string;
      name: string;
      depth: number;
      open: boolean;
      status: FileStatus | null;
      /** The lines changed below the folder (`Folder`). */
      added: number;
      removed: number;
      /** Ignored as a whole: shown dimmed, its contents listed only while it is open. */
      ignored?: true;
    }
  | { kind: "file"; key: string; name: string; depth: number; file: TreeFile }
  | GroupRow;

/** A group's row in the Diff's reading order (37.14), over its files' own tree. */
type GroupRow = {
  kind: "group";
  key: string;
  name: string;
  depth: 0;
  open: boolean;
  /** Its files listed: with "Unseen only", those. */
  files: ChangedFile[];
  added: number;
  removed: number;
  /** The comments not resolved on its files (27.3). */
  comments: number;
};

/**
 * A folder of the tree: its folders by name (sorted), its files, the strongest status inside
 * and the lines changed below it (binary files add none).
 */
export type Folder = {
  folders: [string, Folder][];
  files: TreeFile[];
  status: FileStatus | null;
  added: number;
  removed: number;
  ignored?: true;
};

/**
 * "All": every file the service lists (`files`, sorted), each with its status from the
 * changes, plus the changed files it no longer lists (deleted ones), and the ignored files of
 * `ignored` (its folders, `dir/`, go to `fileTree`), in path order.
 */
export function allFiles(
  listed: string[],
  changed: ChangedFile[],
  ignored: string[] = [],
): TreeFile[] {
  const byPath = new Map(changed.map((f) => [f.path, f]));
  const listedPaths = new Set(listed);
  const unchanged = (path: string): TreeFile => ({
    path,
    status: null,
    old_path: null,
    added: null,
    removed: null,
    staged: null,
  });
  return [
    ...listed.map((path) => byPath.get(path) ?? unchanged(path)),
    ...changed.filter((f) => !listedPaths.has(f.path)),
    ...ignored
      .filter((path) => !path.endsWith("/"))
      .map((path): TreeFile => ({ ...unchanged(path), ignored: true })),
  ].sort((a, b) => (a.path < b.path ? -1 : 1));
}

/** The status of higher rank; null when neither changed. */
const stronger = (a: FileStatus | null, b: FileStatus | null) =>
  b && (!a || STATUS[b].rank > STATUS[a].rank) ? b : a;

/**
 * `files` (sorted by the service) grouped into folders, each folder's strongest status and line
 * counts computed while building. Built once per listing (9.23): moving in the tree or opening a folder only
 * walks it again (`fileRows`). Grouping paths is presentation; statuses and counts are the
 * service's. `folders` (created from the tree) show even when git lists nothing in them, and
 * so do the ignored folders of `ignored` (`dir/`), marked.
 */
export function fileTree(
  files: TreeFile[],
  folders: string[] = [],
  ignored: string[] = [],
): Folder {
  type Building = { folders: Map<string, Building>; files: TreeFile[]; ignored?: true };
  const root: Building = { folders: new Map(), files: [] };
  const folderOf = (parts: string[]) => {
    let folder = root;
    for (const part of parts) {
      const next = folder.folders.get(part) ?? { folders: new Map(), files: [] };
      folder.folders.set(part, next);
      folder = next;
    }
    return folder;
  };
  for (const path of folders) folderOf(path.split("/"));
  for (const path of ignored.filter((p) => p.endsWith("/"))) {
    folderOf(path.slice(0, -1).split("/")).ignored = true;
  }
  for (const file of files) folderOf(file.path.split("/").slice(0, -1)).files.push(file);
  const finish = (folder: Building): Folder => {
    const inner = [...folder.folders]
      .sort(([a], [b]) => (a < b ? -1 : 1))
      .map(([name, f]): [string, Folder] => [name, finish(f)]);
    const below = [...folder.files, ...inner.map(([, f]) => f)];
    return {
      ignored: folder.ignored,
      folders: inner,
      files: folder.files,
      status: below.reduce<FileStatus | null>((a, f) => stronger(a, f.status), null),
      added: below.reduce((n, f) => n + (f.added ?? 0), 0),
      removed: below.reduce((n, f) => n + (f.removed ?? 0), 0),
    };
  };
  return finish(root);
}

/**
 * The visible rows of `root` (from `fileTree`), folders before files. A folder starts collapsed
 * and is open only when `collapsed["<tree>:<worktree>/<path>"]` is false: each tree (Files,
 * Diff) opens its own folders, and so does each `group` of the Diff's reading order (its key's
 * `//` is in no path).
 */
export function fileRows(
  worktree: string,
  root: Folder,
  collapsed: Record<string, boolean>,
  tree: "files" | "changes" = "files",
  group?: FileClass,
): FileRow[] {
  const rows: FileRow[] = [];
  const at = treeKey(worktree, tree, group);
  const walk = (folder: Folder, prefix: string, depth: number) => {
    for (const [name, inner] of folder.folders) {
      const key = `${at}/${prefix}${name}`;
      const open = collapsed[key] === false;
      const path = `${prefix}${name}`;
      const { status, added, removed, ignored } = inner;
      rows.push({ kind: "folder", key, path, name, depth, open, status, added, removed, ignored });
      if (open) walk(inner, `${prefix}${name}/`, depth + 1);
    }
    for (const file of folder.files) {
      rows.push({
        kind: "file",
        key: file.path,
        name: file.path.slice(prefix.length),
        depth,
        file,
      });
    }
  };
  walk(root, "", 0);
  return rows;
}

/** The groups of the Diff's reading order (37.14), each with its files as a tree. */
const readingTrees = (files: ChangedFile[]) =>
  grouped(files).map((group) => ({ ...group, root: fileTree(group.files) }));

/** The visible rows of the reading order's `groups`: each group's own, and its tree while open. */
export function readingRows(
  worktree: string,
  groups: ReturnType<typeof readingTrees>,
  collapsed: Record<string, boolean>,
  comments: ReviewComment[],
): FileRow[] {
  const open = comments.filter((c) => !c.resolved).map((c) => c.file);
  return groups.flatMap(({ id, label, noise, files, root }) => {
    const key = groupKey(worktree, id);
    const paths = new Set(files.map((f) => f.path));
    const row: GroupRow = {
      kind: "group",
      key,
      name: label,
      depth: 0,
      open: !(collapsed[key] ?? noise),
      files,
      added: root.added,
      removed: root.removed,
      comments: open.filter((path) => paths.has(path)).length,
    };
    return row.open ? [row, ...fileRows(worktree, root, collapsed, "changes", id)] : [row];
  });
}

/** The files below `folder` as its tree shows them, folders first. */
const filesBelow = (folder: Folder): TreeFile[] => [
  ...folder.folders.flatMap(([, inner]) => filesBelow(inner)),
  ...folder.files,
];

/** Whether "Next unseen file" (37.14) has one to go to in the shown worktree. */
export function unseenAhead(s: HiveState): boolean {
  const changes = s.changes[panelWorktree(s)?.worktree.path ?? ""];
  return !!changes && leftToRead(changes, s.fileOrder);
}

/** Shows `path`'s row in the Diff of `worktree`: its group's (`id`) and folders open. */
function showRow(worktree: string, path: string, id?: FileClass): void {
  const folders = path.split("/").slice(0, -1);
  const above = folders.map((_, i) => folders.slice(0, i + 1).join("/"));
  const keys = above.map((folder) => `${treeKey(worktree, "changes", id)}/${folder}`);
  if (id) keys.push(groupKey(worktree, id));
  useHive.setState((now) => ({
    collapsed: withCollapsed(now.collapsed, Object.fromEntries(keys.map((key) => [key, false]))),
    movedRow: { worktree, path, diff: true },
  }));
}

/**
 * Goes to the other end of `block`, lines of a diff of `worktree` that moved (37.16): the diff of
 * its file with the base, the one that marks them, at the line where they are, or were, there.
 */
export function goToMoved(worktree: string, block: MovedBlock): void {
  const { path, line } = block.other;
  const s = useHive.getState();
  const file = s.changes[worktree]?.files.find((f) => f.path === path);
  // A row "Unseen only" hides is not shown later, once it is turned off.
  if (file && !(s.unseenOnly && file.seen === "seen")) {
    const group = s.fileOrder === "path" ? undefined : grouped([file])[0]?.id;
    showRow(worktree, path, group);
  }
  leaveFile({ worktree, path });
  const side = block.side === "base" ? "worktree" : "base";
  const since = sinceSeenShown(useHive.getState());
  setSinceSeen(false);
  setRendered(false);
  setTableShown(false);
  // Unsaved edits keep it a text being edited, which has no line of the base.
  const text = useHive.getState().editing && side === "base";
  const what = text ? "edits" : since ? "whole" : null;
  useHive.setState({
    gotoLine: text ? null : { worktree, path, line, moved: side },
    movedSaid: what && { worktree, path, what },
  });
}

/**
 * "Next unseen file" (37.14): opens the diff of the next file to read not seen yet, in the order
 * the Diff lists them, after the file shown (from the start again past the last one), and shows
 * its row there.
 */
export function goToUnseen(): void {
  const s = useHive.getState();
  const worktree = panelWorktree(s)?.worktree.path ?? "";
  const files = toRead(s.changes[worktree]?.files ?? [], s.fileOrder);
  const trees =
    s.fileOrder === "path" ? [{ id: undefined, root: fileTree(files) }] : readingTrees(files);
  const inOrder = trees.flatMap(({ id, root }) => filesBelow(root).map((file) => ({ id, file })));
  const shown = s.fileShown && s.openFile?.worktree === worktree ? s.openFile.path : null;
  const at = inOrder.findIndex(({ file }) => file.path === shown) + 1;
  const next = [...inOrder.slice(at), ...inOrder.slice(0, at)].find((f) => f.file.seen !== "seen");
  if (!next) return;
  const { path } = next.file;
  showRow(worktree, path, next.id);
  leaveFile({ worktree, path });
}

/**
 * What the tree's menu acts on for `row`: new files go in the folder, or the file's folder, or
 * the root (no row: the tree's background, or a group's); a folder or a file still on disk can
 * be renamed (a folder is its own `folder`).
 */
export function fileTarget(worktree: string, row: FileRow | undefined): FileTarget {
  if (!row || row.kind === "group") return { worktree, folder: "", path: null };
  if (row.kind === "folder") return { worktree, folder: row.path, path: row.path };
  const folder = row.key.slice(0, Math.max(row.key.lastIndexOf("/"), 0));
  return { worktree, folder, path: row.file.status === "deleted" ? null : row.key };
}

/** Opens the tree's menu for `row` at the pointer, or under `at` (the Menu key or Shift+F10). */
function openTreeMenu(worktree: string, row: FileRow | undefined, at?: Element | null) {
  return (event: MouseEvent<HTMLElement>) => {
    event.preventDefault();
    event.stopPropagation();
    const box = (at ?? event.currentTarget).getBoundingClientRect();
    const pointer = event.clientX || event.clientY;
    const x = pointer ? event.clientX : box.left;
    const y = pointer ? event.clientY : box.bottom;
    const file = row?.kind === "file" ? { file: row.key } : {};
    openFileMenu({ ...fileTarget(worktree, row), ...file, x, y });
  };
}

const plus = (n: number | null) => (n ? `+${n}` : "");
const minus = (n: number | null) => (n ? `−${n}` : "");

/** The "+a −d" line counts; a binary file (null) shows none, nor a side that is 0. */
export function Counts({ added, removed }: { added: number | null; removed: number | null }) {
  return (
    <>
      <span className="count-added">{plus(added)}</span>
      <span className="count-removed">{minus(removed)}</span>
    </>
  );
}

/**
 * The shown worktree's name (not its project's: the panel always shows the worktree of the
 * project you are in), and under it `children` (e.g. its change totals).
 */
function WorktreeInfo(props: { worktree: Worktree; folder: boolean; children?: ReactNode }) {
  return (
    <div className="files-info">
      <div className="files-worktree">
        {/* A folder project (23.1) has no branch: its mark is the sidebar's. */}
        {props.folder ? <PlainFolderIcon /> : <BranchIcon />}
        <span className="name">{props.worktree.name}</span>
      </div>
      {props.children}
    </div>
  );
}

/**
 * The worktree the files views show (the selected worktree, or the selected agent's, or the
 * shown terminal's); its changes are asked for when it is shown and whenever it or its base
 * changes, and its review comments (27.3) when it is shown.
 */
function useShownWorktree() {
  const target = useHive(useShallow(panelWorktree));
  const shown = target?.worktree.path;
  // A folder project's folder (23.1) has no changes.
  const path = target?.project.folder ? undefined : shown;
  const base = useHive((s) => (path ? diffBase(s, path) : null));
  useEffect(() => {
    if (path && base) void transport.listChanges(path, base);
  }, [path, base]);
  useEffect(() => {
    if (shown) void transport.listComments(shown);
  }, [shown]);
  return target;
}

const NOTHING_SHOWN = "Select a project or agent to see its files.";

/** Why a Viewer of a joined Hive edits no table (29.13c). */
const VIEWER_READ_ONLY = "Read-only: a Viewer of this Hive edits nothing.";

type PanelViewEntry = {
  view: PanelView;
  label: string;
  icon: ReactNode;
  /** The rail draws a separator between groups (25.3); the plugins' views are a group (31.2h). */
  group: "worktree" | "repository" | "history" | "plugin";
};

const VIEWS: PanelViewEntry[] = [
  {
    view: "files",
    label: "Files",
    group: "worktree",
    icon: <FilesIcon size={14} aria-hidden="true" />,
  },
  {
    view: "changes",
    label: "Diff",
    group: "worktree",
    icon: <PlusMinusIcon size={14} aria-hidden="true" />,
  },
  // 27.3.
  {
    view: "comments",
    label: "Comments",
    group: "worktree",
    icon: <ChatTextIcon size={14} aria-hidden="true" />,
  },
  {
    view: "scripts",
    label: "Scripts",
    group: "worktree",
    icon: <PromptIcon size={14} aria-hidden="true" />,
  },
  // 30.3.
  {
    view: "references",
    label: "References",
    group: "worktree",
    icon: <ListMagnifyingGlassIcon size={14} aria-hidden="true" />,
  },
  // 9.31 and 9.32.
  {
    view: "pulls",
    label: "PRs",
    group: "repository",
    icon: <GitPullRequestIcon size={14} aria-hidden="true" />,
  },
  {
    view: "actions",
    label: "Actions",
    group: "repository",
    icon: <PlayCircleIcon size={14} aria-hidden="true" />,
  },
  {
    view: "sessions",
    label: "Sessions",
    group: "history",
    icon: <ClockCounterClockwiseIcon size={14} aria-hidden="true" />,
  },
];

/** The panel's views for `project`: a folder project (23.1) has only its files and sessions. */
export const panelViews = (project: Project | undefined) =>
  project?.folder ? VIEWS.filter((v) => v.view === "files" || v.view === "sessions") : VIEWS;

/** The panel views of the plugins in use (31.2h), `<plugin>.<id>`, after Hive's. */
export const pluginPanelViews = (plugins: readonly PluginInfo[]): PanelViewEntry[] =>
  plugins.filter(inUse).flatMap((plugin) =>
    plugin.views
      .filter((v) => v.place === "panel")
      .map((v) => ({
        view: viewId(plugin.id, v.id) as PanelView,
        label: v.label,
        group: "plugin" as const,
        icon: <PluginIcon name={v.icon} />,
      })),
  );

/**
 * The rail's views (31.2e): those of `views` in the layout's `order` (`panel.<view>`); one the
 * layout hides, or the place lacks, has no icon.
 */
const railViews = (views: PanelViewEntry[], order: string[]): PanelViewEntry[] =>
  order.flatMap((id) => views.filter((v) => railId(v.view) === id));

/** A view's id in the layout: `panel.<view>`, a plugin's as it is (31.2h). */
const railId = (view: PanelView) => (isPluginView(view) ? view : `panel.${view}`);

/**
 * The panel's view switcher (25.3): a vertical tablist of icons on the panel's outer edge, the
 * same at every width and with the view closed, when no icon shows as selected and the last
 * view keeps the Tab stop (26.12). One Tab stop: ↑/↓, Home and End move along it, selecting as
 * they go; a click or a move opens the view it lands on.
 */
function PanelRail(props: { views: PanelViewEntry[]; view: PanelView; open: boolean }) {
  const { views, view, open } = props;
  // The view shown may have no icon here (31.2e: hidden, opened by a command): the first one
  // keeps the Tab stop, and the arrows start from the ends.
  const at = views.findIndex((v) => v.view === view);
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const count = views.length;
    const moves =
      at < 0
        ? { ArrowDown: 0, ArrowUp: count - 1, Home: 0, End: count - 1 }
        : { ArrowDown: at + 1, ArrowUp: at + count - 1, Home: 0, End: count - 1 };
    const next = moves[event.key as keyof typeof moves];
    if (next === undefined || count === 0) return;
    event.preventDefault();
    showPanelView((views[next % count] as PanelViewEntry).view);
    const tabs = event.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]');
    tabs[next % count]?.focus();
  };
  return (
    <div
      className="panel-rail"
      role="tablist"
      aria-label="Panel"
      aria-orientation="vertical"
      onKeyDown={onKeyDown}
    >
      {views.map((v, i) => (
        <Fragment key={v.view}>
          {i > 0 && views[i - 1]?.group !== v.group && (
            <span className="panel-rail-separator" aria-hidden="true" />
          )}
          <button
            type="button"
            role="tab"
            aria-selected={open && view === v.view}
            aria-label={v.label}
            title={v.label}
            tabIndex={view === v.view || (at < 0 && i === 0) ? 0 : -1}
            onClick={() => showPanelView(v.view)}
          >
            {v.icon}
          </button>
        </Fragment>
      ))}
    </div>
  );
}

/** Gives the keyboard to the rail's icon of the view shown: from there Tab goes into the view. */
export function focusPanel(): void {
  document.querySelector<HTMLElement>('.panel-rail [role="tab"][tabindex="0"]')?.focus();
}

/**
 * The open view: its bar, whose X closes it, and its content. Mounted only while it is open, so a
 * closed view asks the service for nothing.
 */
function OpenView({ shown }: { shown: PanelViewEntry }) {
  // Its tooltips name the keymap's chords (28.7).
  useKeymap();
  const target = useShownWorktree();
  const view = shown.view;
  return (
    <>
      <div className="bar">
        <span className="panel-title">{shown.label}</span>
        <button
          type="button"
          className="ghost"
          title={withKeys("Close", "toggle-panel")}
          onClick={() => setRightPanel(null)}
        >
          <CloseIcon />
        </button>
      </div>
      {target ? (
        <section className="panel-view" aria-label={shown.label}>
          <WorktreeInfo worktree={target.worktree} folder={!!target.project.folder}>
            {view === "changes" && <Summary worktree={target.worktree.path} />}
            {view === "changes" && <CommitBox worktree={target.worktree} />}
          </WorktreeInfo>
          {view === "files" && <FilesView worktree={target.worktree.path} />}
          {view === "references" && <ReferencesView worktree={target.worktree.path} />}
          {view === "comments" && <CommentsView worktree={target.worktree.path} />}
          {view === "changes" && <FileTree worktree={target.worktree.path} changedOnly />}
          {view === "sessions" && <SessionsView worktree={target.worktree.id} />}
          {view === "pulls" && <PullsView project={target.project} worktree={target.worktree} />}
          {view === "scripts" && (
            <ScriptsView project={target.project} worktree={target.worktree} />
          )}
          {view === "actions" && (
            <RunsView
              key={target.worktree.id}
              project={target.project}
              worktree={target.worktree}
            />
          )}
          {isPluginView(view) && <PanelPluginView view={view} worktree={target.worktree.path} />}
        </section>
      ) : (
        <div className="right-panel-empty">{NOTHING_SHOWN}</div>
      )}
    </>
  );
}

/** A plugin's panel view (31.2h) for `worktree` of the host shown. */
function PanelPluginView({ view, worktree }: { view: string; worktree: string }) {
  const host = useHive((s) => s.host);
  const plugin = view.split(".")[0] as string;
  const place = { plugin, view: view.slice(plugin.length + 1), host, worktree };
  return <PluginView place={place} />;
}

/**
 * The right panel (screen 1g, grown): the rail, always there, and the view it picks, for the
 * shown worktree: every file with a search ("Files"), the changed files with their totals
 * ("Diff"), its scripts, the repository's pull requests and Actions runs, or its Claude sessions.
 * Ctrl+Shift+B or the view's X closes the view only, and the rail keeps its width (26.12).
 */
export function RightPanel() {
  const project = useHive((s) => panelWorktree(s)?.project);
  const selected = useHive((s) => s.panelView);
  const open = useHive(panelOpen);
  const plugins = useHive((s) => s.plugins.plugins);
  const views = [...panelViews(project), ...pluginPanelViews(plugins)];
  const order = useHive((s) => inSlot(s.layout, "panel.rail"));
  const rail = railViews(views, order);
  const opened = useHive((s) => s.panelViewOpened);
  // A view whose icon the layout hides shows only when a command, a link or the rail opened it
  // (31.2e); otherwise, as a view the shown place lacks, the rail's first shows (its files when
  // every icon is hidden).
  const picked = rail.some((v) => v.view === selected) || opened === selected;
  const shown = ((picked ? views.find((v) => v.view === selected) : undefined) ??
    rail[0] ??
    views[0]) as PanelViewEntry;
  const width = useHive((s) => s.panelWidth);
  // Closed with the keyboard in it (its X, its key, or for want of room), the view leaves it to
  // what shows beside it, not to the page (38.15).
  const wasOpen = useRef(open);
  useEffect(() => {
    const closed = wasOpen.current && !open;
    wasOpen.current = open;
    if (!closed || document.activeElement !== document.body) return;
    const s = useHive.getState();
    if (terminalShown(s)) terminal(s.activeTab as number)?.focus();
    else focusShownFile();
  }, [open]);
  return (
    <aside
      className={open ? "right-panel" : "right-panel view-closed"}
      aria-label="Side panel"
      // In a narrow window the open view gives way first, down to its least width, then the
      // sidebar, then the terminals, instead of running past the window's edge.
      style={open ? { width, minWidth: LIMITS.panel.min } : undefined}
    >
      {open && <ResizeHandle side="panel" />}
      <PanelRail views={rail} view={shown.view} open={open} />
      {open && <OpenView shown={shown} />}
    </aside>
  );
}

/** How long typing must pause before the service is asked to search the contents. */
export const SEARCH_DELAY_MS = 250;
/** Most file names listed for a name search. */
export const NAME_LIMIT = 500;

type SearchMode = "names" | "contents";

/**
 * Files: every file of the shown worktree, with the changes' statuses. Typing in "Find files"
 * lists the files whose path holds the text ("Names"), or the lines holding it, searched by
 * the service ("Contents"); a line opens its file there. The query and the mode are each
 * worktree's own, kept for this run while the view closes (28.27).
 */
export function FilesView({ worktree }: { worktree: string }) {
  const host = useHive((s) => s.host);
  const [query, setQuery] = useKept(viewKey("files-query", host, worktree), "");
  const [mode, setMode] = useKept<SearchMode>(viewKey("files-mode", host, worktree), "names");
  const q = query.trim();
  const tab = (value: SearchMode, label: string) => (
    <button type="button" aria-pressed={mode === value} onClick={() => setMode(value)}>
      {label}
    </button>
  );
  return (
    <>
      <div className="files-search">
        <SearchField
          aria-label="Find files"
          placeholder={mode === "names" ? "Find files" : "Search in files"}
          value={query}
          onChange={setQuery}
          spellCheck={false}
          autoComplete="off"
        >
          <MagnifyingGlassIcon size={14} aria-hidden="true" />
        </SearchField>
        <fieldset className="segmented" aria-label="Search in">
          {tab("names", "Names")}
          {tab("contents", "Contents")}
        </fieldset>
      </div>
      {q === "" ? (
        <FileTree worktree={worktree} changedOnly={false} />
      ) : mode === "names" ? (
        <NameResults worktree={worktree} query={q} />
      ) : (
        <ContentResults key={worktree} worktree={worktree} query={q} />
      )}
    </>
  );
}

/** The tree's icons: monochrome through CSS (`.tree-icon`), at the size of the panel's other icons. */
const TREE_ICON = { className: "tree-icon", width: 14, height: 14, "aria-hidden": true } as const;

/**
 * The icon library maps every name it knows, so it cannot be tree-shaken: it loads in its own chunk the first time
 * the tree shows, and each row keeps the icon's place until then.
 */
const symbols = () => import("@react-symbols/icons/utils");

/** A file's icon by its name, from the library's own name and extension mapping (its default for unknown ones). */
const LazyFileIcon = lazy(async () => {
  const { getIconForFile } = await symbols();
  return {
    default: ({ name }: { name: string }) =>
      getIconForFile({ fileName: name, autoAssign: true, ...TREE_ICON }),
  };
});

/**
 * A folder's icon by its name; the library has an open variant only for its default folder, so a named folder keeps
 * its icon open or closed.
 */
const LazyFolderIcon = lazy(async () => {
  const { DefaultFolderIcon, DefaultFolderOpenedIcon, getIconForFolder } = await symbols();
  return {
    default: ({ name, open }: { name: string; open: boolean }) => {
      const icon = getIconForFolder({ folderName: name, ...TREE_ICON });
      return open && icon.type === DefaultFolderIcon ? (
        <DefaultFolderOpenedIcon {...TREE_ICON} />
      ) : (
        icon
      );
    },
  };
});

const iconSpace = <span className="tree-icon-space" />;

/** A file's icon as the Files view shows it, a blank of its size while the icons load. */
export const TreeFileIcon = ({ name }: { name: string }) => (
  <Suspense fallback={iconSpace}>
    <LazyFileIcon name={name} />
  </Suspense>
);

const TreeFolderIcon = ({ name, open }: { name: string; open: boolean }) => (
  <Suspense fallback={iconSpace}>
    <LazyFolderIcon name={name} open={open} />
  </Suspense>
);

/**
 * A file of the search results: its name in its status's colour (as the tree's), then its folder,
 * then its status letter; `query`, when given, marked in both where the path holds it (a search
 * by name, 35.2): one that crosses a folder ("auth/ses") has its two parts marked.
 */
function ResultFile({ file, query }: { file: TreeFile; query?: string }) {
  const slash = file.path.lastIndexOf("/");
  const name = file.path.slice(slash + 1);
  const folder = file.path.slice(0, Math.max(slash, 0));
  return (
    <>
      <TreeFileIcon name={name} />
      <span className="result-name">
        {query ? <Marked text={name} query={query} path={file.path} at={slash + 1} /> : name}
      </span>
      <span className="result-folder">
        {query ? <Marked text={folder} query={query} path={file.path} /> : folder}
      </span>
      {file.status && (
        <span className="status-letter" data-status={STATUS[file.status].letter}>
          {STATUS[file.status].letter}
        </span>
      )}
    </>
  );
}

/** The worktree's files (listed and changed) as the tree shows them, by path. */
function useTreeFiles(worktree: string): TreeFile[] {
  const listing = useHive((s) => (s.worktreeFiles?.path === worktree ? s.worktreeFiles : null));
  const changes = useHive((s) => s.changes[worktree]);
  return useMemo(() => allFiles(listing?.files ?? [], changes?.files ?? []), [listing, changes]);
}

/** "Names": the files whose path holds `query`, in any case. */
function NameResults({ worktree, query }: { worktree: string; query: string }) {
  const files = useTreeFiles(worktree);
  const q = query.toLowerCase();
  const found = files.filter((f) => f.path.toLowerCase().includes(q));
  return (
    <ul className="search-results hive-scroll" aria-label="Matching files">
      {found.length === 0 && <li className="hint">No file name holds “{query}”.</li>}
      {found.slice(0, NAME_LIMIT).map((file) => (
        <li key={file.path}>
          <button
            type="button"
            className="result-file"
            title={file.path}
            data-status={file.status ? STATUS[file.status].letter : undefined}
            onClick={() => leaveFile({ worktree, path: file.path }, true)}
          >
            <ResultFile file={file} query={query} />
          </button>
        </li>
      ))}
      {found.length > NAME_LIMIT && (
        <li className="hint">
          Showing {NAME_LIMIT} of {found.length} files: type more to narrow them.
        </li>
      )}
    </ul>
  );
}

/**
 * `text` with every occurrence of `query` (any case) marked; when it is the part of `path` that
 * starts `at`, the path's occurrences, each where it falls in it.
 */
function Marked(props: { text: string; query: string; path?: string; at?: number }) {
  const { text, query, path = text, at = 0 } = props;
  const parts: ReactNode[] = [];
  const lower = path.toLowerCase();
  const q = query.toLowerCase();
  let done = 0;
  for (let i = lower.indexOf(q); i >= 0; i = lower.indexOf(q, i + q.length)) {
    const [from, to] = [Math.max(i - at, 0), Math.min(i + q.length - at, text.length)];
    if (to <= from) continue;
    parts.push(text.slice(done, from), <mark key={i}>{text.slice(from, to)}</mark>);
    done = to;
  }
  parts.push(text.slice(done));
  return <>{parts}</>;
}

/**
 * "Contents": the lines holding `query`, found by the service once typing pauses, grouped by
 * file. A line opens its file with that line shown.
 */
function ContentResults({ worktree, query }: { worktree: string; query: string }) {
  useEffect(() => {
    const later = setTimeout(() => void transport.searchFiles(worktree, query), SEARCH_DELAY_MS);
    return () => clearTimeout(later);
  }, [worktree, query]);
  const results = useHive((s) =>
    s.searchResults?.worktree === worktree && s.searchResults.query === query
      ? s.searchResults
      : null,
  );
  const files = useTreeFiles(worktree);
  const byFile = useMemo(() => new Map(files.map((f) => [f.path, f])), [files]);
  if (!results) return <div className="hint search-hint">Searching…</div>;
  if (results.error) return <p className="panel-error">{results.error}</p>;
  const byPath = new Map<string, SearchMatch[]>();
  for (const m of results.matches) byPath.set(m.path, [...(byPath.get(m.path) ?? []), m]);
  const fileOf = (path: string): TreeFile =>
    byFile.get(path) ?? {
      path,
      status: null,
      old_path: null,
      added: null,
      removed: null,
      staged: null,
    };
  return (
    <ul className="search-results hive-scroll" aria-label="Matching lines">
      {byPath.size === 0 && <li className="hint">No file holds “{query}”.</li>}
      {[...byPath].map(([path, matches]) => {
        const file = fileOf(path);
        return (
          <li key={path}>
            <div
              className="result-file"
              title={path}
              data-status={file.status ? STATUS[file.status].letter : undefined}
            >
              <ResultFile file={file} />
              <span className="result-count">{matches.length}</span>
            </div>
            <ul>
              {matches.map((m) => (
                <li key={m.line}>
                  <button
                    type="button"
                    className="result-line"
                    title={`${path}:${m.line}`}
                    onClick={() => leaveFile({ worktree, path }, true, m.line)}
                  >
                    <span className="line-number">{m.line}</span>
                    <span className="line-text">
                      <Marked text={m.text} query={query} />
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </li>
        );
      })}
      {results.truncated && (
        <li className="hint">Too many matches: only the first {results.matches.length} show.</li>
      )}
    </ul>
  );
}

/** The base menu's items that open the commit picker (27.2) and the turn history (37.13). */
const PICK_COMMIT = "pick-commit";
const TURN_HISTORY = "turn-history";

/**
 * The base menu's items for `changes`, `asked` being the base picked (9.11, 27.2): with the turn
 * history (37.13) when it is the `owner`'s, `turn` being the one of it compared with.
 */
export function baseOptions(
  changes: Changes,
  asked: DiffBase,
  owner = false,
  turn?: PastTurn,
): SelectOption[] {
  const branch = changes.branch;
  const failed = baseKey(asked) !== baseKey(changes.base);
  const options: SelectOption[] = [
    { value: "head", label: "HEAD", title: "Compare with HEAD: what is not committed yet" },
  ];
  if (branch) {
    const fell = failed && asked === "branch";
    options.push({
      value: "branch",
      label: branch,
      disabled: fell,
      title: fell
        ? (changes.base_error ?? undefined)
        : `Compare with where this branch left ${branch}: all its work`,
    });
  }
  for (const turn of changes.turns ?? []) {
    const late = turn.late ? " (may miss its first edit)" : "";
    options.push({
      value: baseKey({ turn: { session: turn.session } }),
      label: `Since ${turn.title}'s last turn${late}`,
      title: `What changed in this worktree since ${turn.title} started its last turn: yours and other agents' changes since then show too`,
    });
  }
  const base = changes.base;
  if (typeof base === "object" && "past_turn" in base) {
    options.push({
      value: baseKey(base),
      label: turn ? `Since ${turnTime(turn.started_ms)}, ${turn.title}` : "Since an earlier turn",
      title: turn?.prompt ?? "Compare with the worktree when that turn started",
    });
  }
  if (typeof base === "object" && "commit" in base) {
    const id = base.commit.id;
    options.push({ value: baseKey(base), label: id.slice(0, 7), title: `Compare with ${id}` });
  }
  if (owner) {
    const title = "Compare with an earlier turn, or restore what a restore replaced";
    options.push({ value: TURN_HISTORY, label: "Turn history…", title });
  }
  options.push({ value: PICK_COMMIT, label: "A commit…", title: "Compare with a commit you pick" });
  return options;
}

/**
 * What the changes are compared with (9.11, 27.2), as a menu: HEAD (what is not committed yet),
 * the main worktree's branch (the merge-base with it: all the work of this branch; disabled with
 * the reason when it fell back), one item per agent whose last turn's snapshot is of this
 * worktree, and "A commit…", which opens the commit picker. It shows the base used.
 */
function BaseMenu({ changes }: { changes: Changes }) {
  const asked = useHive((s) => diffBase(s, changes.path));
  const owner = useHive(mayOwn);
  const turn = useHive((s) => turnAt(s, changes.path, changes.base));
  const [picking, setPicking] = useState(false);
  // A turn picked in an earlier run: the history names it.
  const unnamed = owner && !turn && typeof changes.base === "object" && "past_turn" in changes.base;
  useEffect(() => {
    if (unnamed) void transport.listTurns(changes.path);
  }, [unnamed, changes.path]);
  const pick = (value: string) => {
    if (value === PICK_COMMIT) setPicking(true);
    else if (value === TURN_HISTORY) openTurnHistory(changes.path);
    else if (value === "head" || value === "branch") setDiffBase(changes.path, value);
    else setDiffBase(changes.path, { turn: { session: value.slice("turn:".length) } });
  };
  return (
    <>
      <Select
        className="diff-base"
        aria-label="Compare with"
        value={baseKey(changes.base)}
        options={baseOptions(changes, asked, owner, turn)}
        onChange={pick}
      />
      {picking && <CommitPicker path={changes.path} onClose={() => setPicking(false)} />}
    </>
  );
}

/**
 * Asks the service to mark `paths` of `changes` as seen, or not (27.1): as they are on disk now,
 * or, for a file on view, only as it was `shown` (37.12, {@link shownVersion}).
 */
export function markSeen(changes: Changes, paths: string[], seen: boolean, shown?: string): void {
  const at = shown === undefined ? [] : [shown];
  void transport.markSeen(changes.path, changes.base, paths, seen, ...at);
}

/**
 * The version of the text on view (37.12): its buffer's (after "Keep mine", not one never looked
 * at), or the last answer's; empty for a file shown as gone. Undefined when none is shown (not read yet, too large to be).
 */
export function shownVersion(text: FileText | null, edit: EditBuffer | null): string | undefined {
  if (edit) return (edit.shown === undefined ? edit.version : edit.shown) ?? "";
  if (!text || text.error || (text.too_large && text.version === null)) return undefined;
  return text.version ?? "";
}

/** The files of `changes` not marked seen, changed since seen included (27.1). */
export const unseenFiles = (changes: Changes) => changes.files.filter((f) => f.seen !== "seen");

/**
 * "N files changed +a −d" and the base toggle, or why the service could not list them; under
 * it the "Unseen only" filter, the reading order (37.14) and "k of N seen" (27.1), the count at
 * the right end over the rows' eye buttons it counts (28.20).
 */
function Summary({ worktree }: { worktree: string }) {
  const changes = useHive((s) => s.changes[worktree]);
  const unseenOnly = useHive((s) => s.unseenOnly);
  const order = useHive((s) => s.fileOrder);
  const own = useHive(mayOwn);
  if (!changes) return null;
  const n = changes.files.length;
  const read = toRead(changes.files, order);
  const seen = read.filter((f) => f.seen === "seen").length;
  const reading = order === "reading";
  const from = own ? restoreFrom(changes.base) : null;
  return (
    <>
      <div className="files-summary">
        {/* When git could not list them, its reason says so below, not "No changes". */}
        {!(n === 0 && changes.error) && (
          <span>{n === 0 ? "No changes" : `${n} ${n === 1 ? "file" : "files"} changed`}</span>
        )}
        {n > 0 && <Counts added={changes.added} removed={changes.removed} />}
        <BaseMenu changes={changes} />
      </div>
      {changes.base_error && <div className="files-base-error">{changes.base_error}</div>}
      {n > 0 && (
        <div className="files-seen">
          <button
            type="button"
            className="ghost text"
            aria-pressed={unseenOnly}
            title={unseenOnly ? "Show every changed file" : "Show only the files not seen yet"}
            onClick={() => useHive.setState({ unseenOnly: !unseenOnly })}
          >
            Unseen only
          </button>
          {from && (
            <button
              type="button"
              className="ghost text"
              title="Put the worktree's files back as they were when this turn started"
              onClick={() => askRestore(worktree, from)}
            >
              Restore…
            </button>
          )}
          <button
            type="button"
            className="ghost text"
            aria-pressed={reading}
            title={
              reading
                ? "Code, tests, docs and settings, then generated and renamed files, folded: list by path instead"
                : "Listed by path: list code first, then tests, docs and settings, and fold the rest"
            }
            onClick={() => useHive.setState({ fileOrder: reading ? "path" : "reading" })}
          >
            Reading order
          </button>
          {/* Nothing to count while every file is folded as nothing to read. */}
          {read.length > 0 && (
            <span className="files-seen-count">
              {`${seen} of ${read.length} seen`}
              <SeenIcon seen />
            </span>
          )}
        </div>
      )}
      {changes.error && <p className="panel-error">{changes.error}</p>}
    </>
  );
}

/**
 * The tree, virtualized (#30). It is one focusable element (#35): ↑/↓ move the active row,
 * ←/→ collapse and expand a folder, Enter opens a file or toggles a folder; a click does the
 * same. Unless `changedOnly`, it shows every file the service lists for the watched worktree
 * with the changes' statuses; until that list arrives, the changed files.
 */
function FileTree({ worktree, changedOnly }: { worktree: string; changedOnly: boolean }) {
  const changes = useHive((s) => s.changes[worktree]);
  const listing = useHive((s) => (s.worktreeFiles?.path === worktree ? s.worktreeFiles : null));
  const all = changedOnly ? null : listing;
  // Only this tree's folders: another tree's or the sidebar's opening one walks nothing (19.17).
  const prefixes = changedOnly
    ? [`changes:${worktree}/`, `group:${worktree}/`]
    : [`files:${worktree}/`];
  const collapsed = useHive(
    useShallow((s) =>
      Object.fromEntries(
        Object.entries(s.collapsed).filter(([key]) => prefixes.some((p) => key.startsWith(p))),
      ),
    ),
  );
  const open = useHive((s) => (s.openFile?.worktree === worktree ? s.openFile.path : null));
  const newFolders = useHive((s) => (changedOnly ? undefined : s.newFolders[worktree]));
  // The Diff view's "Unseen only" (27.1).
  const unseenOnly = useHive((s) => changedOnly && s.unseenOnly);
  // The Diff view's reading order (37.14), its groups saying the comments on their files.
  const reading = useHive((s) => changedOnly && s.fileOrder === "reading");
  const comments = useHive((s) => (reading ? s.comments[worktree] : undefined)) ?? NO_COMMENTS;
  const root = useMemo(() => {
    const changed = changes ? (unseenOnly ? unseenFiles(changes) : changes.files) : [];
    if (reading) return readingTrees(changed);
    return fileTree(
      all ? allFiles(all.files, changed, all.ignored) : changed,
      newFolders,
      all?.ignored,
    );
  }, [all, changes, newFolders, unseenOnly, reading]);
  // Only opening or closing a folder walks the tree again, not moving in it or dragging (9.23).
  const rows = useMemo(
    () =>
      Array.isArray(root)
        ? readingRows(worktree, root, collapsed, comments)
        : fileRows(worktree, root, collapsed, changedOnly ? "changes" : "files"),
    [worktree, root, collapsed, changedOnly, comments],
  );
  // Its active row and scroll, as this view of this worktree was left (28.19).
  const host = useHive((s) => s.host);
  const change = useHive(mayChange);
  const place = viewKey(changedOnly ? "changes" : "files", host, worktree);
  const [, rendered] = useReducer((n: number) => n + 1, 0);
  const kept = viewPlace(place);
  const keptAt = kept?.row === undefined ? -1 : rows.findIndex((r) => r.key === kept.row);
  const active = keptAt >= 0 ? keptAt : (kept?.index ?? 0);
  const setActive = (index: number) => {
    keepViewPlace(place, { row: rows[index]?.key, index });
    rendered();
  };
  const scroller = useRef<HTMLDivElement>(null);
  const id = useId();
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => 22,
    overscan: 8,
  });
  // After the virtualizer's, whose own effect starts it at the top.
  const onScroll = useKeptScroll(place, scroller, changedOnly ? !!changes : !!listing);
  const at = Math.min(active, rows.length - 1);
  // Named to a screen reader only while it is drawn: the tree may be scrolled away from it.
  const drawn = virtual.getVirtualItems().some((item) => item.index === at);
  // The Diff tab opens a file as its diff; the Files tab as editable text (#31).
  const pick = (row: FileRow) =>
    row.kind === "file"
      ? leaveFile({ worktree, path: row.key }, !changedOnly)
      : useHive.setState((s) => ({
          collapsed: withCollapsed(s.collapsed, { [row.key]: row.open }),
        }));
  // The Diff tree's boxes stage a file or unstage it (27.6): what is left to commit only, and
  // never a Viewer's (29.13c).
  const stageable = (row: FileRow | undefined) =>
    change && changedOnly && row?.kind === "file" && row.file.staged !== null ? row.file : null;
  const toggleStage = (row: FileRow | undefined) => {
    const file = stageable(row);
    if (file) stageFiles(worktree, [file.path], file.staged !== "yes");
    return file !== null;
  };
  const drag = useFileDrag(worktree, rows);
  // The entry just renamed or moved, or the file just gone to (37.14), becomes the active row once
  // the listing shows it.
  const moved = useHive((s) =>
    s.movedRow?.worktree === worktree && !!s.movedRow.diff === changedOnly ? s.movedRow.path : null,
  );
  const movedAt =
    moved === null ? -1 : rows.findIndex((r) => (r.kind === "folder" ? r.path : r.key) === moved);
  useEffect(() => {
    if (movedAt < 0) return;
    keepViewPlace(place, { row: rows[movedAt]?.key, index: movedAt });
    rendered();
    virtual.scrollToIndex(movedAt);
    useHive.setState({ movedRow: null });
  }, [movedAt, virtual, place, rows]);
  const onKeyDown = (event: KeyboardEvent) => {
    const row = rows[at];
    if (!row) return;
    const move = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (move) {
      const next = Math.max(0, Math.min(rows.length - 1, at + move));
      setActive(next);
      virtual.scrollToIndex(next);
    } else if (event.key === " " && toggleStage(row)) {
      // Space stages the active file in the Diff tree; Enter opens it.
    } else if (event.key === "Enter" || event.key === " ") {
      pick(row);
    } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
      if (row.kind !== "file" && row.open === (event.key === "ArrowLeft")) pick(row);
    } else if (event.key === "Delete" || (isMac() && event.metaKey && event.key === "Backspace")) {
      // A Viewer of a joined Hive deletes nothing (29.13c).
      if (change) askDelete(fileTarget(worktree, row));
    } else {
      return;
    }
    event.preventDefault();
  };
  return (
    <div
      className="files-tree hive-scroll"
      ref={scroller}
      onScroll={onScroll}
      data-file-drop={drag.over === ""}
      {...(changedOnly ? {} : drag.handlers)}
    >
      {/* The Diff's summary already says "No changes" (or git's reason): said once. */}
      {unseenOnly && changes && changes.files.length > 0 && rows.length === 0 && (
        <div className="hint">Every changed file is seen.</div>
      )}
      {/* What is left is folded: nothing in it to read (37.14). */}
      {unseenOnly && reading && changes && rows.length > 0 && !leftToRead(changes, "reading") && (
        <div className="hint">Every file to read is seen.</div>
      )}
      {/* Only once the listing is here: a folder project never gets changes to go by. */}
      {all && rows.length === 0 && <div className="hint">No files in this worktree.</div>}
      {all?.truncated && <div className="hint">Too many files: the list is cut short.</div>}
      <div
        role="tree"
        aria-label="Files"
        tabIndex={0}
        aria-activedescendant={drawn ? `${id}-${at}` : undefined}
        onKeyDown={onKeyDown}
        // The rows' clicks, menus and drags are handled here, so a row renders again only when
        // what it shows changes, not on every ↑/↓ (9.23).
        onClick={(e) => {
          const index = indexAt(e);
          if (index < 0) return;
          setActive(index);
          const row = rows[index] as FileRow;
          // A row's eye button (27.1, 28.20) marks its file, or unmarks it, and opens nothing; a
          // group's marks what of it is not seen, or unmarks it all, in one request (37.14).
          if (onSeenMark(e)) {
            if (changes) markRow(changes, row);
          } else if ((e.target as Element).closest("[data-stage]")) toggleStage(row);
          else pick(row);
        }}
        // A double click keeps the file's tab (11.1): its first click opened it as the preview.
        onDoubleClick={(e) => {
          const row = rows[indexAt(e)];
          const box = onSeenMark(e) || !!(e.target as Element).closest("[data-stage]");
          if (row?.kind === "file" && !box) keepFile({ worktree, path: row.key });
        }}
        // On a row, its menu; on the tree itself: a click below the rows (the root), or the Menu
        // key (the active row).
        onContextMenu={(e) => {
          const index = indexAt(e);
          if (index >= 0) setActive(index);
          const on = index >= 0 ? index : e.clientX || e.clientY ? -1 : at;
          openTreeMenu(worktree, rows[on], document.getElementById(`${id}-${on}`))(e);
        }}
        onDragStart={(e) => {
          const row = rows[indexAt(e)];
          if (row) drag.start(e, row);
        }}
        style={{ height: virtual.getTotalSize(), position: "relative" }}
      >
        {virtual.getVirtualItems().map((item) => {
          const row = rows[item.index] as FileRow;
          return (
            <TreeRow
              key={row.key}
              row={row}
              index={item.index}
              start={item.start}
              id={id}
              active={item.index === at}
              selected={row.kind === "file" && row.key === open}
              dropTarget={row.kind === "folder" && row.path === drag.over}
              movable={change && !changedOnly}
              stageable={change && changedOnly}
              seenMark={changedOnly}
              level={rowLevel(row, reading)}
            />
          );
        })}
      </div>
    </div>
  );
}

const NO_COMMENTS: ReviewComment[] = [];

/** Marks the file or the files of `row` seen, or, when they all are, not seen. */
function markRow(changes: Changes, row: FileRow): void {
  const files = row.kind === "group" ? row.files : row.kind === "file" ? [row.file] : [];
  const unseen = files.filter((f) => f.seen !== "seen");
  const some = unseen.length > 0;
  markSeen(
    changes,
    (some ? unseen : files).map((f) => f.path),
    some,
  );
}

/** Which row of the tree an event happened on; -1 for the tree itself. */
function indexAt(e: { target: EventTarget }): number {
  const at = (e.target as Element).closest("[data-index]")?.getAttribute("data-index");
  return at == null ? -1 : Number(at);
}

/** A row's level in the tree as a screen reader says it: a group's tree is below its row. */
const rowLevel = (row: FileRow, grouped: boolean) =>
  row.kind === "group" ? 1 : row.depth + (grouped ? 2 : 1);

/** Whether an event happened on a row's eye button (27.1, 28.20). */
const onSeenMark = (e: { target: EventTarget }) => !!(e.target as Element).closest(".seen-mark");

/** A seen mark's tooltip: what pressing it does, or that the file changed since (27.1). */
const seenTitle = (seen?: SeenMark) =>
  seen === "changed"
    ? "Changed since seen: mark as seen again"
    : seen === "seen"
      ? "Seen"
      : "Mark as seen";

/**
 * A Diff row's "seen" mark (27.1) at its right end: an eye button, pressed (filled) while the
 * file's diff is the one it was marked on (28.20); a file changed since it was marked shows a dot
 * before it, unpressed. Out of the tab order (the tree has the keys); the tree handles its click.
 */
function SeenMarkButton({ file }: { file: { path: string; seen?: SeenMark } }) {
  const seen = file.seen === "seen";
  return (
    <>
      {file.seen === "changed" && <span className="seen-changed" title="Changed since seen" />}
      <button
        type="button"
        className="seen-mark"
        aria-pressed={seen}
        aria-label={`Seen: ${file.path}`}
        title={seenTitle(file.seen)}
        tabIndex={-1}
      >
        <SeenIcon seen={seen} />
      </button>
    </>
  );
}

/**
 * A group's row in the Diff's reading order (37.14): its heading, how many files it has and,
 * while folded, the comments and the lines in it, so nothing is hidden without a word; its eye
 * at the rows' eyes, pressed once every file of it is seen.
 */
function GroupContent({ row }: { row: GroupRow }) {
  const seen = row.files.every((f) => f.seen === "seen");
  const files = `${row.files.length} ${row.files.length === 1 ? "file" : "files"}`;
  const comments = `${row.comments} ${row.comments === 1 ? "comment" : "comments"}`;
  return (
    <>
      <ChevronIcon open={row.open} />
      <span className="name">{row.name}</span>
      <span className="panel-count" role="img" aria-label={files} title={files}>
        {row.files.length}
      </span>
      <span className="group-space" />
      {!row.open && row.comments > 0 && (
        <span className="group-comments" role="img" aria-label={comments} title={comments}>
          <ChatTextIcon size={14} aria-hidden="true" />
          {row.comments}
        </span>
      )}
      {!row.open && <Counts added={row.added} removed={row.removed} />}
      <button
        type="button"
        className="seen-mark"
        aria-pressed={seen}
        aria-label={`Seen: the group ${row.name}`}
        title={seen ? "Mark the group as not seen" : "Mark the group as seen"}
        tabIndex={-1}
      >
        <SeenIcon seen={seen} />
      </button>
    </>
  );
}

/**
 * The diff header's "seen" box (27.1), checked while the file's diff is the one it was marked
 * on; a file changed since it was marked shows a dot before it, unchecked. Its label is the
 * header's.
 */
function SeenBox(props: {
  file: { path: string; seen?: SeenMark };
  onChange: (seen: boolean) => void;
  /** The id its visible label names. */
  id: string;
}) {
  const { file } = props;
  const changed = file.seen === "changed";
  return (
    <>
      {changed && <span className="seen-changed" title="Changed since seen" />}
      <input
        type="checkbox"
        className="seen-box"
        id={props.id}
        title={changed ? "Changed since seen: mark as seen again" : "Mark as seen"}
        checked={file.seen === "seen"}
        onChange={(e) => props.onChange(e.target.checked)}
      />
    </>
  );
}

/** A row of the files tree; the tree handles its keys, clicks, menu and drag. */
const TreeRow = memo(function TreeRow(props: {
  row: FileRow;
  index: number;
  start: number;
  id: string;
  active: boolean;
  selected: boolean;
  dropTarget: boolean;
  movable: boolean;
  /**
   * The Diff tree: each row starts with its staging box (27.6), or the space of one, in one
   * column under the commit box's (28.20); the row's indent follows it.
   */
  stageable: boolean;
  /** A file row's eye button at its right end (the Diff view, 27.1, 28.20). */
  seenMark: boolean;
  level: number;
}) {
  const { row, index } = props;
  const staged = row.kind === "file" ? row.file.staged : null;
  // The indent is the stylesheet's (`--depth` steps of `--indent-step`): after the box's column
  // in the Diff tree, in the padding elsewhere.
  const space = <span className="stage-space" />;
  const box = !props.stageable ? null : staged === null ? (
    space
  ) : (
    <input
      type="checkbox"
      className="stage-box"
      data-stage
      tabIndex={-1}
      checked={staged === "yes"}
      readOnly
      aria-label={`${staged === "yes" ? "Unstage" : "Stage"} ${row.kind === "file" ? row.key : ""}`}
      title={
        staged === "partly"
          ? "Partly staged: stage all of it"
          : staged === "yes"
            ? "Staged: unstage it"
            : "Stage it for the next commit (Space)"
      }
      ref={(el) => {
        if (el) el.indeterminate = staged === "partly";
      }}
    />
  );
  const group = row.kind === "group";
  const status = group ? null : row.kind === "folder" ? row.status : row.file.status;
  const ignored = group ? false : row.kind === "folder" ? row.ignored : row.file.ignored;
  return (
    <div
      id={`${props.id}-${index}`}
      role="treeitem"
      tabIndex={-1}
      aria-level={props.level}
      aria-expanded={row.kind === "file" ? undefined : row.open}
      aria-selected={props.selected}
      className="file-row"
      data-active={props.active}
      data-group={group || undefined}
      data-status={status ? STATUS[status].letter : undefined}
      data-deleted={status === "deleted"}
      data-ignored={ignored ?? false}
      data-index={index}
      data-file-drop={props.dropTarget}
      data-staging={props.stageable || undefined}
      draggable={props.movable && (row.kind === "folder" || status !== "deleted")}
      title={row.kind === "file" ? row.key : undefined}
      style={
        {
          transform: `translateY(${props.start}px)`,
          "--depth": row.depth,
        } as CSSProperties
      }
    >
      {row.kind === "group" ? (
        <GroupContent row={row} />
      ) : row.kind === "folder" ? (
        <>
          {props.stageable && space}
          <ChevronIcon open={row.open} />
          <TreeFolderIcon name={row.name} open={row.open} />
          <span className="name">{row.name}</span>
          {!row.open && status && (
            <>
              <Counts added={row.added} removed={row.removed} />
              <span className="status-dot" />
            </>
          )}
        </>
      ) : (
        <>
          {box}
          <span className="chevron-space" />
          <TreeFileIcon name={row.name} />
          <span className="name">{row.name}</span>
          <Counts added={row.file.added} removed={row.file.removed} />
          {status && (
            <span className="status-letter" title={status}>
              {STATUS[status].letter}
            </span>
          )}
          {props.seenMark && <SeenMarkButton file={row.file} />}
        </>
      )}
    </div>
  );
});

/** How long a closed folder must be hovered while dragging before it opens. */
export const HOVER_OPEN_MS = 600;

/** The folder holding `path` ("" for the root). */
const parentOf = (path: string) => path.slice(0, Math.max(path.lastIndexOf("/"), 0));

/**
 * Dragging a file or a folder of the Files tree onto a folder, a file (its folder) or the tree
 * below the rows (the root) asks the service to move it there; its own folder does nothing, and
 * a folder never goes into itself (no drop line). A closed folder hovered for
 * [`HOVER_OPEN_MS`] opens; it closes again when the drag leaves it (its row and the rows inside
 * it) or ends without a drop. Folders open before the drag stay open, and the folder a drop
 * goes to opens with its parents, so the moved entry shows. `over` is the folder a drop would
 * go to.
 */
function useFileDrag(worktree: string, rows: FileRow[]) {
  const [dragged, setDragged] = useState<string | null>(null);
  const [over, setOver] = useState<string | null>(null);
  const hover = useRef<{ key: string; timer: ReturnType<typeof setTimeout> } | null>(null);
  // The folders this drag opened.
  const opened = useRef<string[]>([]);
  const setOpen = (folders: string[], open: boolean) => {
    if (folders.length === 0) return;
    const keys = folders.map((f) => [`files:${worktree}/${f}`, !open]);
    useHive.setState((s) => ({
      collapsed: withCollapsed(s.collapsed, Object.fromEntries(keys)),
    }));
  };
  // Closes the folders the drag opened, except those holding `folder`.
  const closeOutside = (folder: string | null) => {
    const holds = (f: string) => folder !== null && within(folder, f);
    setOpen(
      opened.current.filter((f) => !holds(f)),
      false,
    );
    opened.current = opened.current.filter(holds);
  };
  const unhover = () => {
    if (hover.current) clearTimeout(hover.current.timer);
    hover.current = null;
  };
  const end = () => {
    unhover();
    closeOutside(null);
    setDragged(null);
    setOver(null);
  };
  // A folder does not open after the tree is gone.
  useEffect(() => () => clearTimeout(hover.current?.timer), []);
  const rowAt = (e: DragEvent) => rows[indexAt(e)];
  const start = (e: DragEvent, row: FileRow) => {
    const { path } = fileTarget(worktree, row);
    if (path === null) return;
    e.dataTransfer.setData("text/plain", path);
    e.dataTransfer.effectAllowed = "move";
    setDragged(path);
  };
  const handlers = {
    onDragOver: (e: DragEvent) => {
      if (dragged === null) return;
      const row = rowAt(e);
      const folder = fileTarget(worktree, row).folder;
      closeOutside(folder);
      if (hover.current?.key !== row?.key) unhover();
      // A folder never goes into itself: no drop there.
      if (within(folder, dragged)) return setOver(null);
      e.preventDefault();
      e.dataTransfer.dropEffect = "move";
      setOver(folder);
      if (hover.current || row?.kind !== "folder" || row.open) return;
      const timer = setTimeout(() => {
        opened.current.push(row.path);
        setOpen([row.path], true);
      }, HOVER_OPEN_MS);
      hover.current = { key: row.key, timer };
    },
    onDragLeave: (e: DragEvent) => {
      if (e.currentTarget.contains(e.relatedTarget as Node | null)) return;
      unhover();
      closeOutside(null);
      setOver(null);
    },
    onDrop: (e: DragEvent) => {
      if (dragged === null) return;
      const folder = fileTarget(worktree, rowAt(e)).folder;
      if (within(folder, dragged)) return;
      e.preventDefault();
      if (folder !== parentOf(dragged)) {
        void transport.moveFile(worktree, dragged, folder);
        const parts = folder.split("/");
        setOpen(folder ? parts.map((_, i) => parts.slice(0, i + 1).join("/")) : [], true);
      }
      // The folders the drag opened stay open.
      opened.current = [];
      end();
    },
    onDragEnd: end,
  };
  return { over, start, handlers };
}

/**
 * Opens `next` in its tab (8.21), at `line` when given. A file already open switches to editable
 * text or its diff as asked, unless it has unsaved edits.
 */
export function leaveFile(next: OpenFile, editing = false, line?: number): void {
  setOpenFile(next, editing, line);
  const s = useHive.getState();
  if (s.editing !== editing && !(s.edit && isDirty(s.edit))) setEditing(editing);
}

/** Closes file `f`'s tab, once the user agrees to drop its unsaved edits, if any. */
export function closeFile(f: OpenFile): void {
  const { edit } = fileTabState(useHive.getState(), f);
  const close = () => {
    // For its Undo (36.20): with those edits, should it come back.
    rememberFile(f);
    useHive.setState((s) => dropFile(s, f));
  };
  if (edit && isDirty(edit)) askDiscard(f.path, close);
  else close();
}

/**
 * Whether the open file's diff can be "Since I saw it" (37.12): it changed since it was marked
 * seen, the service has its text of then, and it is its diff that shows. Once on, it is until it
 * is left, though that text goes meanwhile.
 */
export function sinceSeenOffered(s: HiveState): boolean {
  const { openFile, file } = s;
  if (!openFile || s.editing || renderedShown(s) || tableShown(s)) return false;
  const text = file && isFor(file, openFile) ? file : null;
  if (text && (notice(text) || asMedia(text))) return false;
  const changed = s.changes[openFile.worktree]?.files.find((f) => f.path === openFile.path);
  return !!changed && (!!changed.since_seen || sinceSeenShown(s));
}

/** What `read` reads as the pane of file `own` (25.1), or the store's for the open file. */
const usePane = <T,>(own: OpenFile | undefined, read: (s: HiveState) => T) =>
  useHive((s) => read(own ? paneState(s, own) : s));

/** "Since I saw it" (37.12): what its button does, and what the diff under it is compared with. */
const SINCE_SEEN_TITLE = "Show only what changed since you marked this file as seen";
const SINCE_SEEN_HINT = "Compared with the file as it was when you marked it as seen.";
const SINCE_SEEN_GONE =
  "The file as you saw it is no longer kept: this is the whole diff. Mark it as seen to start again.";

/** Why the header's "Seen" stayed off (37.12). */
const NOT_MARKED =
  "This file changed after it was shown, so it was not marked as seen. Mark it once you have read it as it is now.";

/** The preview button's name and tooltip: a Markdown file's (11.2), an SVG's (38.22). */
const PREVIEW_LABEL = { markdown: "Show rendered Markdown", svg: "Show as an image" };
const PREVIEW_TITLE = { markdown: "Show rendered", svg: "Show as an image" };

/** A file's body until the service answers (motion.md: loading is a line of text, at once). */
const LOADING = <div className="hint file-why">Loading…</div>;

/** The file views given the focus before their text came: their editor takes it. */
const awaiting = new WeakSet<HTMLElement>();

/**
 * Puts the focus in the file view `el`: its editor; without one the view itself, whose editor
 * takes it once it is there (`FileView`), never one of its buttons, which an Enter would press.
 * By CodeMirror's own `focus`: on the element's, WebKit scrolls the text to the caret,
 * `preventScroll` or not.
 */
function focusFile(el: HTMLElement) {
  const editor = editorPart.now()?.EditorView.findFromDOM(el);
  // Alone, a click leaves the focus where it is: only this gives it to the view.
  if (!editor) {
    el.tabIndex = -1;
    awaiting.add(el);
  }
  (editor ?? el).focus();
}

/** Puts the focus in the file shown, when one is and it is alone (a pair's pane takes its own). */
export function focusShownFile(): void {
  const el = document.querySelector<HTMLElement>(".file-view:not([data-pane])");
  if (el) focusFile(el);
}

/**
 * The open file's header and, under it, its diff against HEAD when it is among the changes,
 * else its text (CodeMirror, `src/viewer/`), shown in the open file's tab of the terminal area
 * (whose × closes it). While `editing` it is editable text (the diff stays read-only, #31):
 * a changed file switches with Edit / Diff, the header has Save
 * (Ctrl+S in the editor; its tab marks unsaved edits), and
 * "Open in external editor" hands it to Windows.
 */
export function FileView(props: {
  worktree: string;
  /**
   * The file of a pane of a pair (25.1), its side in `pane`: it reads what its tab keeps while
   * another file is the open one, and takes the focus on a click or a key. Without it, the open
   * file.
   */
  file?: OpenFile;
  pane?: "left" | "right";
  /** A right click on its header: the tab's menu (25.1). */
  onMenu?: (event: MouseEvent) => void;
}) {
  // Its tooltips name the keymap's chords (28.7).
  useKeymap();
  const { worktree, file: own, pane } = props;
  const remote = useHive(onRemote);
  // A Viewer of a joined Hive reads its files, never edits them (29.13c); every role marks its
  // own seen (29.17).
  const change = useHive(mayChange);
  const openFile = usePane(own, (s) => s.openFile);
  const file = useHive((s) => s.changes[worktree]?.files.find((f) => f.path === openFile?.path));
  const text = usePane(own, (s) =>
    s.file?.worktree === worktree && s.file.path === openFile?.path ? s.file : null,
  );
  const unsendable = usePane(own, noSelection);
  const editing = usePane(own, (s) => s.editing);
  const edit = usePane(own, (s) => s.edit);
  const editorNotice = usePane(own, (s) => s.editorNotice);
  const rendered = usePane(own, renderedShown);
  const preview = usePane(own, previewOf);
  const asTable = usePane(own, tableShown);
  const table = usePane(own, (s) =>
    s.table?.worktree === worktree && s.table.path === openFile?.path ? s.table : null,
  );
  const sinceOffered = usePane(own, sinceSeenOffered);
  const since = usePane(own, sinceSeenShown) && sinceOffered;
  const hunks = usePane(own, drawnHunks);
  const awaited = usePane(own, hunksAwaited);
  const notMarked = usePane(
    own,
    (s) => !!s.openFiles.find((t) => s.openFile && isFor(t, s.openFile))?.notMarked,
  );
  const movedLines = usePane(own, movedNote);
  const wentTo = usePane(own, movedSaid);
  const live = useHive((s) => !own || (!!s.openFile && isFor(own, s.openFile)));
  // The focus in a pair (25.1): a tab clicked in the bar brings it here, from the other pane.
  const focused = useHive((s) => !!pane && live && s.fileShown);
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    const el = section.current;
    if (!focused || !el || el.contains(document.activeElement)) return;
    focusFile(el);
  }, [focused]);
  // The editor's code loads after the first paint (38.26), or now.
  const { code: editor } = usePart(editorPart);
  // The focus given to the view while its text, or the editor, was on its way goes to the text
  // (38.15), unless the user took it elsewhere. Once every effect ran: React's strict mode makes
  // the editor twice.
  useEffect(() => {
    const el = section.current;
    if (!el || !editor || !(text || edit) || !awaiting.delete(el)) return;
    queueMicrotask(() => {
      if (document.activeElement === el) focusFile(el);
    });
  }, [text, edit, editor]);
  if (openFile?.worktree !== worktree) return null;
  const why = text && notice(text);
  const external = !!text?.external;
  const dirty = !!edit && isDirty(edit);
  // An HTML page (24.4) shows as its text, with a Preview as Markdown's.
  const page = text?.media && isPage(text.media) ? text.media : null;
  const media = text && asMedia(text);
  // Before the click it ends in: what a button acts on is the open file, this one by then.
  const take = own && pane ? () => focusFilePane(own) : undefined;
  // "Try again" had the focus, and went as the code came: it goes to the file (35.1).
  const toFile = () => focusFile(section.current as HTMLElement);
  return (
    <section
      ref={section}
      className="file-view"
      aria-label={openFile.path}
      data-pane={pane}
      tabIndex={pane && -1}
      onPointerDownCapture={take}
      onFocusCapture={take}
      onContextMenu={(event) => {
        if ((event.target as Element).closest(".file-view-bar")) props.onMenu?.(event);
      }}
    >
      <div className="file-view-bar">
        <span className="status-letter" data-status={file && STATUS[file.status].letter}>
          {file && STATUS[file.status].letter}
        </span>
        <span
          className="path"
          title={file?.old_path ? `${file.old_path} → ${openFile.path}` : openFile.path}
        >
          <bdi>
            {file?.old_path && <span className="path-from">{`${file.old_path} → `}</span>}
            {openFile.path}
          </bdi>
        </span>
        {/* They count the diff with the base, not "Since I saw it" (37.12). */}
        {file && (!since || text?.since_seen === false) && (
          <Counts added={file.added} removed={file.removed} />
        )}
        {sinceOffered && (
          <button
            type="button"
            className="ghost text"
            aria-pressed={since}
            title={since ? "Show the whole diff again" : SINCE_SEEN_TITLE}
            onClick={() => {
              setSinceSeen(!since);
              // Its button goes too when the text is gone: the focus goes to the file (35.1).
              if (!file?.since_seen) focusFile(section.current as HTMLElement);
            }}
          >
            Since I saw it
          </button>
        )}
        {edit && change && (
          <button
            type="button"
            className="ghost text"
            title={keyText("Save (Ctrl+S)")}
            disabled={!dirty || !!edit.saving}
            onClick={saveOpenFile}
          >
            Save
          </button>
        )}
        {file &&
          (editing ? (
            <button
              type="button"
              className="ghost text"
              title={dirty ? "Save or reload the file first" : "Show the diff"}
              disabled={dirty}
              onClick={() => {
                setRendered(false);
                setTableShown(false);
                setEditing(false);
              }}
            >
              Diff
            </button>
          ) : (
            <button
              type="button"
              className="ghost text"
              title="Edit the file"
              disabled={text?.content == null || !!why}
              onClick={() => {
                setRendered(false);
                setTableShown(false);
                setEditing(true);
              }}
            >
              Edit
            </button>
          ))}
        {preview && (
          <button
            type="button"
            className="ghost"
            aria-label={PREVIEW_LABEL[preview]}
            aria-pressed={rendered}
            title={withKeys(rendered ? "Show the text" : PREVIEW_TITLE[preview], "toggle-markdown")}
            onClick={() => setRendered(!rendered)}
          >
            <EyeIcon />
          </button>
        )}
        {page && (
          <button
            type="button"
            className="ghost"
            aria-label="Preview the page"
            aria-pressed={rendered}
            title={rendered ? "Show the text" : "Preview the page as saved"}
            onClick={() => setRendered(!rendered)}
          >
            <EyeIcon />
          </button>
        )}
        {isTable(openFile.path) && !isWorkbook(openFile.path) && (
          <button
            type="button"
            className="ghost"
            aria-label="Show as a table"
            aria-pressed={asTable}
            title={asTable ? "Show the text" : "Show as a table"}
            onClick={() => setTableShown(!asTable)}
          >
            <TableIcon />
          </button>
        )}
        {/* A file outside the worktree (30.3, Q5) is only read: no comment, no other app. */}
        {!external && <CommentButton live={live} />}
        {/* A remote space's file is not on this Mac (26.18). */}
        {!remote && !external && (
          <button
            type="button"
            className="ghost"
            aria-label="Open in external editor"
            title={`Open in external editor (the ${isMac() ? "" : "Windows "}default app for the file)`}
            onClick={() => openInEditor(worktree, openFile.path)}
          >
            <ExternalIcon />
          </button>
        )}
        <SendButton
          worktree={worktree}
          why={unsendable}
          className="ghost"
          label="Send to agent"
          title={withKeys("Send the selected lines' reference to the agent", "send-reference")}
          onSend={sendReference}
        >
          <TerminalIcon />
        </SendButton>
        {file && <HeaderSeenBox worktree={worktree} file={file} shown={shownVersion(text, edit)} />}
      </div>
      <CommentInput worktree={worktree} path={openFile.path} />
      {/* The editable file's language server (30.2a). */}
      {edit && change && !asTable && !rendered && (
        <CodeStatusLine
          worktree={worktree}
          path={openFile.path}
          leave={() => focusFile(section.current as HTMLElement)}
        />
      )}
      {editorNotice && (
        <div className="file-notice">
          <div className="files-error" role="alert">
            {editorNotice}
          </div>
          <button
            type="button"
            className="ghost"
            aria-label="Dismiss"
            title="Dismiss"
            onClick={() => {
              setEditorNotice(null);
              // Its button goes with it: the focus goes back to the file (35.1).
              focusFile(section.current as HTMLElement);
            }}
          >
            <CloseIcon />
          </button>
        </div>
      )}
      {/* Always there, so a screen reader hears what comes into it (37.12). */}
      <div className="file-said" role="status">
        {file && notMarked && <div>{NOT_MARKED}</div>}
        {since && text?.since_seen !== undefined && (
          <div>{text.since_seen ? SINCE_SEEN_HINT : SINCE_SEEN_GONE}</div>
        )}
        {/* Going to a moved block's other end, and how they were looked for (37.16). */}
        {wentTo && <div>{wentTo}</div>}
        {movedLines && <div>{movedLines}</div>}
      </div>
      <div className="file-view-body">
        {edit && (asTable || (rendered && !page)) && <BufferNotes edit={edit} />}
        {asTable ? (
          table ? (
            <EditableTable
              key={`${worktree}\n${openFile.path}`}
              table={table}
              text={text}
              onRetried={toFile}
              readOnly={
                why ? "Read-only: this file has no text to edit." : change ? null : VIEWER_READ_ONLY
              }
            />
          ) : (
            LOADING
          )
        ) : rendered && page ? (
          <PagePreview media={page} path={openFile.path} />
        ) : rendered && preview === "svg" && (edit || text) ? (
          // The text being edited, even when the file on disk has none to show any more (`why`).
          <SvgView
            file={openFile}
            text={edit ? edit.doc.toString() : (text?.content ?? "")}
            deleted={edit?.saved === null}
          />
        ) : rendered ? (
          why ? (
            <div className="hint file-why">{why}</div>
          ) : // Once there is text to render, so its kept scroll fits in it (21.3).
          edit || text ? (
            <Late
              key={markdownPart.name}
              part={markdownPart}
              onRetried={toFile}
              meanwhile={edit && <SaveMeanwhile edit={edit} rendered />}
            >
              {({ Markdown }) => (
                <RenderedView
                  file={openFile}
                  text={edit ? edit.doc.toString() : (text?.content ?? "")}
                  Markdown={Markdown}
                />
              )}
            </Late>
          ) : (
            LOADING
          )
        ) : edit && change ? (
          <Late
            key={editorPart.name}
            part={editorPart}
            onRetried={toFile}
            meanwhile={<SaveMeanwhile edit={edit} />}
          >
            {({ EditView }) => <EditView key={`${worktree}\n${openFile.path}`} edit={edit} />}
          </Late>
        ) : edit ? (
          // A Viewer of a joined Hive (29.13c): its text, said to be read-only as the table is.
          text && (
            <>
              <div className="hint">{VIEWER_READ_ONLY}</div>
              <Late part={editorPart} onRetried={toFile}>
                {({ CodeView }) => (
                  <CodeView key={`${worktree}\n${openFile.path}`} text={text} diff={false} />
                )}
              </Late>
            </>
          )
        ) : media ? (
          // An image or a PDF (24.2, 24.3) shows as itself, not as its text or diff.
          <MediaView media={media} path={openFile.path} />
        ) : why ? (
          <div className="hint file-why">{why}</div>
        ) : text ? (
          <>
            {external ? (
              <div className="hint">Read-only: outside the worktree.</div>
            ) : (
              !file && <div className="hint">No changes in this file.</div>
            )}
            <HunkNotes file={own} />
            <Late part={editorPart} onRetried={toFile}>
              {({ CodeView }) => (
                <CodeView
                  key={`${worktree}\n${openFile.path}`}
                  text={text}
                  diff={!!file}
                  hunks={hunks}
                  awaited={awaited}
                  onMoved={goToMoved}
                />
              )}
            </Late>
          </>
        ) : (
          LOADING
        )}
      </div>
    </section>
  );
}

/** What a chip of `seen_by` says (29.17): "bob saw 4 of 9". */
export const seenByLabel = (seen: SeenBy, total: number) =>
  `${seen.name} saw ${seen.count} of ${total}`;

/** The other people's counts of seen files (29.17), a chip each: their initial. */
function SeenByChips({ changes }: { changes: Changes }) {
  const order = useHive((s) => s.fileOrder);
  const seenBy = seenByIn(changes.seen_by ?? [], order);
  if (seenBy.length === 0) return null;
  const total = toRead(changes.files, order).length;
  return (
    <span className="seen-by">
      {seenBy.map((seen) => {
        const label = seenByLabel(seen, total);
        return (
          <span key={seen.name} className="seen-chip" role="img" aria-label={label} title={label}>
            {seen.name.charAt(0).toUpperCase()}
          </span>
        );
      })}
    </span>
  );
}

/**
 * The diff header's seen box (27.1), at its right end, for a file among the changes, after the
 * other people's counts (29.17). It marks the file as it is `shown` (37.12).
 */
function HeaderSeenBox(props: { worktree: string; file: ChangedFile; shown?: string }) {
  const { worktree, file, shown } = props;
  const changes = useHive((s) => s.changes[worktree]) as Changes;
  const id = useId();
  return (
    <span className="seen-label">
      <SeenByChips changes={changes} />
      <SeenBox
        file={file}
        id={id}
        onChange={(seen) => markSeen(changes, [file.path], seen, seen ? shown : undefined)}
      />
      <label htmlFor={id}>Seen</label>
    </span>
  );
}

/** ⌘S (Ctrl+S off a Mac) anywhere while a view with no editor of its own shows, if focused. */
function useSaveKey(file: OpenFile, save: () => void) {
  const latest = useRef({ file, save });
  latest.current = { file, save };
  useEffect(() => {
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      if (!commandKey(event) || event.shiftKey || event.altKey) return;
      if (event.key.toUpperCase() !== "S") return;
      // Only the focused pane's (25.1).
      const s = useHive.getState();
      if (!s.fileShown || !s.openFile || !isFor(s.openFile, latest.current.file)) return;
      event.preventDefault();
      latest.current.save();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}

/**
 * What a buffer has while the code of its view is on its way, or did not come (38.26): ⌘S, as in
 * that view, and over its text its notes (a `rendered` one's are there already).
 */
function SaveMeanwhile({ edit, rendered = false }: { edit: EditBuffer; rendered?: boolean }) {
  useSaveKey(edit, () => {
    saveOpenFile();
    if (rendered) setRendered(false);
  });
  return !rendered && <BufferNotes edit={edit} />;
}

/**
 * A table file's table (23.6), edited in place when it has text to save (25.4): never a workbook
 * (23.7), which has none. ⌘S first closes a cell being edited, so the save holds it.
 */
function EditableTable(props: {
  table: TableText;
  text: FileText | null;
  readOnly: string | null;
  onRetried: () => void;
}) {
  const { table, text, readOnly, onRetried } = props;
  const editable = !isWorkbook(table.path) && !readOnly && text?.content != null;
  useSaveKey(table, () => {
    const active = document.activeElement;
    if (active?.classList.contains("table-cell-input")) (active as HTMLElement).blur();
    saveOpenFile();
  });
  return (
    <Late part={editorPart} onRetried={onRetried}>
      {({ TableView }) => (
        <TableView
          table={table}
          onEdit={editable ? editOpenTable : undefined}
          readOnly={isWorkbook(table.path) ? null : readOnly}
        />
      )}
    </Late>
  );
}

/**
 * A Markdown file rendered (11.2), with its unsaved edits, by the sanitised renderer of #43; a
 * click on a block edits its source there (25.4). Ctrl+S saves any unsaved edits and shows the
 * text again; after a block was edited here, it stays.
 */
function RenderedView(props: { file: OpenFile; text: string; Markdown: typeof MarkdownView }) {
  const { file, text, Markdown } = props;
  const { shown, used, onClick, editor } = useBlockEdit(text);
  // Its scroll kept per file, and the text's place when switched (21.3).
  const scroller = useRenderedPlace(file, shown);
  useSaveKey(file, () => {
    saveOpenFile();
    if (!used()) setRendered(false);
  });
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: a block is edited with the mouse; the text view has the keys
    // biome-ignore lint/a11y/noStaticElementInteractions: each block's click, as one
    <div className="markdown-view hive-scroll" ref={scroller} onClick={onClick}>
      <Markdown text={shown} document />
      {editor}
    </div>
  );
}

/**
 * An SVG as its image (38.22), with its unsaved edits; Ctrl+S saves them and shows the text
 * again, as in a Markdown file's preview.
 */
function SvgView(props: { file: OpenFile; text: string; deleted?: boolean }) {
  const { file, text, deleted } = props;
  useSaveKey(file, () => {
    saveOpenFile();
    setRendered(false);
  });
  return <SvgPreview text={text} path={file.path} deleted={deleted} />;
}

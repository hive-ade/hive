import { useState } from "react";
import { askRestore, restoreFrom } from "../restore";
import {
  ask,
  type FileDialogKind,
  type FileTarget,
  mayChange,
  mayOwn,
  onRemote,
  openFileDialog,
  openFileMenu,
  useHive,
  within,
} from "../store";
import { transport } from "../transport";
import { Dialog, Fact } from "../ui/Dialog";
import { openInEditor } from "../viewer/external";
import { isMac } from "../window";
import { ContextMenu, fileSubject } from "./WorktreeMenu";

const closeMenu = () => openFileMenu(null);
const close = () => useHive.setState({ modal: null, fileDialog: null });

/** The file tree's menu (right click on a file, a folder or the tree's background). */
export function FileMenu() {
  const menu = useHive((s) => s.fileMenu);
  // A remote space's files are not on this Mac (26.18).
  const remote = useHive(onRemote);
  // A Viewer of a joined Hive changes no file; nothing on it opens here either (29.13c).
  const change = useHive(mayChange);
  // Compared with a turn, a file it changed can go back to it (37.13).
  const own = useHive(mayOwn);
  const changes = useHive((s) => menu && s.changes[menu.worktree]);
  const changed = changes?.files.some((f) => f.path === menu?.file);
  const from = own && changes && changed ? restoreFrom(changes.base) : null;
  if (!menu || !change) return null;
  const { x, y, file = null, ...target } = menu;
  const item = (label: string, kind: FileDialogKind) => (
    <button
      type="button"
      role="menuitem"
      onClick={() => {
        closeMenu();
        openFileDialog(target, kind);
      }}
    >
      {label}
    </button>
  );
  const { worktree, path } = target;
  // The service checks what may be revealed or opened (D19.1); a folder is its own `folder`.
  const outside = (label: string, reveal: boolean) =>
    path !== null &&
    !remote && (
      <button
        type="button"
        role="menuitem"
        onClick={() => {
          closeMenu();
          openInEditor(worktree, path, reveal, false);
        }}
      >
        {label}
      </button>
    );
  return (
    <ContextMenu
      at={menu}
      label={path ?? "Files"}
      onClose={closeMenu}
      subject={path === null ? null : fileSubject(path)}
    >
      {item("New file…", "file")}
      {item("New folder…", "folder")}
      {outside(isMac() ? "Reveal in Finder" : "Show in Explorer", true)}
      {path !== target.folder && outside("Open with default app", false)}
      {from && (
        <button
          type="button"
          role="menuitem"
          onClick={() => {
            closeMenu();
            askRestore(worktree, from, file);
          }}
        >
          Restore this file…
        </button>
      )}
      {target.path !== null && item("Rename…", "rename")}
      {target.path !== null && (
        <button
          type="button"
          role="menuitem"
          onClick={() => {
            closeMenu();
            askDelete(target);
          }}
        >
          Delete…
        </button>
      )}
    </ContextMenu>
  );
}

/**
 * Asks before deleting the file or folder `path` of `target` (nothing without one): the text
 * names it and, for a folder, how many of the tree's files it holds; on macOS it goes to the
 * Trash (D18.10).
 */
export function askDelete({ worktree, folder, path }: FileTarget) {
  if (path === null) return;
  const listing = useHive.getState().worktreeFiles;
  const listed = listing?.path === worktree ? listing.files : [];
  const count = listed.filter((p) => within(p, path)).length;
  // The tree lists what an ignored folder holds only while it is open: no count.
  const ignored = listing?.path === worktree && listing.ignored.includes(`${path}/`);
  const what =
    path !== folder
      ? path
      : ignored
        ? `the ignored folder ${path} and everything in it`
        : `the folder ${path} and the ${count} file${count === 1 ? "" : "s"} in it`;
  ask({
    title: path === folder ? "Delete folder?" : "Delete file?",
    text: isMac()
      ? `Delete ${what}? It moves to the Trash, where you can put it back.`
      : `Delete ${what}? Nothing goes to a trash: git can bring back tracked files, but untracked and ignored ones are lost for good.`,
    action: "Delete",
    run: () => void transport.deleteFile(worktree, path),
  });
}

const TITLES: Record<FileDialogKind, [title: string, submit: string]> = {
  file: ["New file", "Create"],
  folder: ["New folder", "Create"],
  rename: ["Rename file", "Rename"],
};

/**
 * "New file" or "New folder" (in the menu's folder) or "Rename file" / "Rename folder": the
 * service checks the name, creates or renames without ever overwriting, and its refusal shows
 * under the field.
 */
export function FileNameDialog() {
  const dialog = useHive((s) => s.fileDialog);
  const path = dialog?.kind === "rename" ? (dialog.path ?? "") : "";
  const current = path.slice(path.lastIndexOf("/") + 1);
  const [name, setName] = useState(current);
  if (!dialog) return null;
  const { worktree, kind, error } = dialog;
  const canSubmit = name !== "" && name !== current;
  const [file, action] = TITLES[kind];
  // A folder being renamed is its own `folder`; the dialog shows where it is.
  const title = kind === "rename" && path === dialog.folder ? "Rename folder" : file;
  const folder =
    kind === "rename" ? path.slice(0, Math.max(path.lastIndexOf("/"), 0)) : dialog.folder;
  return (
    <Dialog
      focus="input[name=name]"
      onClose={close}
      onSubmit={() => {
        if (!canSubmit) return;
        if (kind === "rename") void transport.renameFile(worktree, path, name);
        else if (kind === "folder") void transport.createFolder(worktree, folder, name);
        else void transport.createFile(worktree, folder, name);
      }}
    >
      <Dialog.Header subject={current || undefined}>{title}</Dialog.Header>
      <Dialog.Body>
        <div className="field">
          <label htmlFor="file-name">Name</label>
          <input
            id="file-name"
            name="name"
            value={name}
            onChange={(e) => {
              setName(e.target.value);
              useHive.setState({ fileDialog: { ...dialog, error: null } });
            }}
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
      <Dialog.Footer line={<Fact name="folder">{folder || "(worktree root)"}</Fact>}>
        <Dialog.Cancel />
        <Dialog.Submit disabled={!canSubmit}>{action}</Dialog.Submit>
      </Dialog.Footer>
    </Dialog>
  );
}

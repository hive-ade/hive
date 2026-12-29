import { useEffect, useRef, useState } from "react";
import { LOST } from "../archiveAnswers";
import { safeStorage } from "../persist";
import { clearAddProjectError, openModal, select, useHive } from "../store";
import { openClaude, showOpenFailure } from "../terminals";
import { transport } from "../transport";
import { Dialog, useWaiting } from "../ui/Dialog";
import { homeText } from "../window";
import { FolderField, useFolderListing } from "./FolderField";

const close = () => openModal(null);

/** Where the last Windows | WSL choice is remembered (a UI preference, not service data). */
const SIDE = "hive.folderSide";
/** Where the parent folder of the last new project is remembered (23.2), as it was typed. */
const PARENT = "hive.newProjectParent";

/** Whether the last choice was Windows. */
export const savedWindows = (storage: Pick<Storage, "getItem"> | null = safeStorage()) => {
  try {
    return storage?.getItem(SIDE) === "windows";
  } catch {
    return false;
  }
};

const saveWindows = (windows: boolean) => {
  try {
    safeStorage()?.setItem(SIDE, windows ? "windows" : "wsl");
  } catch {
    // A full or blocked storage only loses the preference.
  }
};

/** The parent folder of the last new project; empty (the home folder) when none was made. */
export const savedParent = (storage: Pick<Storage, "getItem"> | null = safeStorage()) => {
  try {
    return storage?.getItem(PARENT) ?? "";
  } catch {
    return "";
  }
};

const saveParent = (parent: string) => {
  try {
    safeStorage()?.setItem(PARENT, parent);
  } catch {
    // A full or blocked storage only loses the preference.
  }
};

type Mode = "add" | "new";

/**
 * Asks the service to follow a folder, typed or browsed in a `FolderField`, or (23.2, "New
 * project") to make one in a parent folder and follow it. With the service in WSL, a select picks
 * WSL or Windows paths; the service converts them. It answers with the project (the dialog closes;
 * a new project's terminal opens first, with `claude` typed when asked) or the reason it was
 * refused (shown under the field). Every rule, the name's too, is the service's. With the service
 * on Windows itself, every path is a Windows one (`\` or `/`, drive letters), listed by the
 * service as typed.
 */
export function AddProjectDialog() {
  const error = useHive((s) => s.addProjectError);
  const created = useHive((s) => s.projectCreated);
  const wsl = useHive((s) => s.connection.status === "connected" && s.connection.distro !== null);
  const [side, setSide] = useState(() => savedWindows());
  const windows = wsl && side;
  // Windows paths: the WSL service's Windows side, or every path of the service on Windows.
  const backslash = useHive((s) => windows || s.appMode?.mode === "native");
  const [mode, setMode] = useState<Mode>("add");
  const [path, setPath] = useState("");
  const [parent, setParent] = useState(() => savedParent());
  const [name, setName] = useState("");
  const [git, setGit] = useState(true);
  const [claude, setClaude] = useState(true);
  const creating = mode === "new";
  const folder = creating ? parent : path;
  const listing = useFolderListing(folder, windows);
  const typed = folder || listing?.path || "";
  const target = listing?.path === typed ? listing.linux_path : null;
  // From the submit to the answer: a project closes the dialog, a refusal is `error`.
  const { waiting, lost, wait, edited } = useWaiting((s) => s.addProjectError);
  /** An answer is about what was asked: it goes once that is edited. */
  const forget = () => {
    clearAddProjectError();
    edited();
  };
  // "New project" shows a name to fill in: it takes the focus.
  const nameField = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (creating) nameField.current?.focus();
  }, [creating]);
  const canSubmit = target !== null && (!creating || name !== "");

  // The service made the project: remember where, select it, open its terminal, close.
  const handled = useRef(created);
  useEffect(() => {
    if (!created || handled.current === created) return;
    handled.current = created;
    saveParent(typed);
    select(created.path);
    if (claude) showOpenFailure(openClaude(created.path));
    close();
  }, [created, claude, typed]);

  const sideProps = {
    windows,
    onWindows: (next: boolean) => {
      setSide(next);
      saveWindows(next);
    },
    placeholder: backslash ? "C:\\Users\\you\\projects\\shop" : homeText("/home/you/projects/shop"),
  };
  const wrong = error ?? (lost && `${LOST} if it was added, it is in the sidebar`);
  const refusal = wrong && (
    <span className="field-error" role="alert">
      {wrong}
    </span>
  );
  const aboutFolder = (
    <>
      {/* A network or cloud folder (D18.9): it can still be added. */}
      {target && listing?.warning && (
        <p className="field-warning" role="status">
          {listing.warning}
        </p>
      )}
      {windows && (
        <p className="field-help">
          Windows folders are slower and don't update live; WSL folders are recommended.
        </p>
      )}
    </>
  );
  return (
    <Dialog
      // The browser would focus the first control; the field is what the user needs.
      focus="input#add-project-path"
      onSubmit={() => {
        if (!canSubmit) return;
        // The same refusal again is still seen as an answer.
        clearAddProjectError();
        if (creating) wait("create_project", () => transport.createProject(target, name, git));
        else wait("add_project", () => transport.addProject(target));
      }}
    >
      <Dialog.Header>Add project</Dialog.Header>
      <Dialog.Body>
        <div className="field">
          <span id="add-project-mode">Project</span>
          <fieldset className="segmented" aria-labelledby="add-project-mode">
            {(["add", "new"] as const).map((m) => (
              <button
                type="button"
                key={m}
                aria-pressed={mode === m}
                onClick={() => {
                  setMode(m);
                  forget();
                }}
              >
                {m === "add" ? "Existing folder" : "New project"}
              </button>
            ))}
          </fieldset>
        </div>
        {creating ? (
          <>
            <div className="field">
              <label htmlFor="add-project-parent">Parent folder</label>
              <FolderField
                id="add-project-parent"
                value={parent}
                onChange={(to) => {
                  setParent(to);
                  forget();
                }}
                {...sideProps}
                home
                newFolder
              />
              {aboutFolder}
            </div>
            <div className="field">
              <label htmlFor="add-project-name">Name</label>
              <input
                id="add-project-name"
                ref={nameField}
                value={name}
                onChange={(e) => {
                  setName(e.target.value);
                  forget();
                }}
                placeholder="e.g. shop"
                spellCheck={false}
                autoComplete="off"
                aria-invalid={error !== null}
              />
              {refusal}
            </div>
          </>
        ) : (
          <div className="field">
            <label htmlFor="add-project-path">Folder</label>
            <FolderField
              id="add-project-path"
              value={path}
              onChange={(to) => {
                setPath(to);
                forget();
              }}
              {...sideProps}
              home
              newFolder
              invalid={error !== null}
            />
            {refusal}
            {aboutFolder}
            <p className="field-help">
              A git repository, or any folder inside one: the whole repository is added.
            </p>
          </div>
        )}
        {creating && (
          <>
            <label className="checkbox">
              <input type="checkbox" checked={git} onChange={(e) => setGit(e.target.checked)} />
              Initialize git
            </label>
            <label className="checkbox">
              <input
                type="checkbox"
                checked={claude}
                onChange={(e) => setClaude(e.target.checked)}
              />
              Open a terminal running claude
            </label>
          </>
        )}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <Dialog.Submit disabled={!canSubmit} waiting={waiting}>
          {creating
            ? waiting
              ? "Creating…"
              : "Create project"
            : waiting
              ? "Adding…"
              : "Add project"}
        </Dialog.Submit>
      </Dialog.Footer>
    </Dialog>
  );
}

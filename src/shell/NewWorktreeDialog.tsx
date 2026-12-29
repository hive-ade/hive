import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useId, useRef, useState } from "react";
import { LOST } from "../archiveAnswers";
import { openModal, scriptsOf, select, useHive } from "../store";
import {
  openClaude,
  openTerminal as openTerminalIn,
  openWith,
  showOpenFailure,
} from "../terminals";
import { transport } from "../transport";
import { Dialog, Fact, useWaiting } from "../ui/Dialog";
import { rowId } from "../ui/Picker";
import { Select } from "../ui/Select";
import { BranchIcon, CheckIcon } from "./icons";

const close = () => openModal(null);

type Row = { head: string } | { branch: string };

/** An issue number as typed: digits only, no leading zero; `null` otherwise. */
export function issueNumber(text: string): number | null {
  return /^[1-9][0-9]{0,14}$/.test(text.trim()) ? Number(text.trim()) : null;
}

/**
 * Screens 1c/1d. Every rule is the service's (#33, #37): it validates the name as the user
 * types and again on create, lists the branches and creates the worktree with the CLI's code.
 * The dialog only filters the branch list and shows the answers. "From issue" (17.24) asks
 * for an issue number instead of a name: the service names the branch from the issue, and
 * Hive only prepares the worktree (no "Start claude": the human starts it).
 */
export function NewWorktreeDialog() {
  const projects = Object.values(useHive((s) => s.projects) ?? {});
  const initial = useHive((s) => s.modalProject);
  const { branches, nameChecks, created, createFailure } = useHive((s) => s.worktreeDialog);
  const [project, setProject] = useState(initial ?? projects[0]?.id ?? "");
  const [name, setName] = useState("");
  const [fromIssue, setFromIssue] = useState(false);
  const [issue, setIssue] = useState("");
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<string | null>(null);
  const [openTerminal, setOpenTerminal] = useState(true);
  const [startClaude, setStartClaude] = useState(true);

  const { waiting, lost, wait, edited } = useWaiting((s) => s.worktreeDialog.createFailure);
  // The field "Start from" shows takes the focus: it is what is filled in next.
  const field = useRef<HTMLInputElement>(null);
  const shownFor = useRef(fromIssue);
  useEffect(() => {
    if (shownFor.current !== fromIssue) field.current?.focus();
    shownFor.current = fromIssue;
  }, [fromIssue]);

  useEffect(() => void transport.listBranches(project), [project]);
  useEffect(() => void transport.validateWorktreeName(project, name), [project, name]);

  // Answers for another project or name (the user kept typing) are ignored.
  const list = branches?.project === project ? branches : null;
  const check = nameChecks[name]?.project === project ? nameChecks[name] : null;
  const number = issueNumber(issue);
  const asked = fromIssue ? `#${number}` : name;
  const failed = createFailure?.project === project && createFailure.name === asked;
  const typed = fromIssue ? issue && !number && "Type the issue's number" : name && check?.error;
  const error = failed
    ? createFailure.message
    : typed || (lost && `${LOST} if it was created, it is in the sidebar`);

  // Refused, the button is off until the name changes: the focus goes from it to the name.
  useEffect(() => {
    if (failed && document.activeElement?.matches("body, [type=submit]")) field.current?.focus();
  }, [failed]);

  const q = query.toLowerCase();
  const match = (b: string) => b.toLowerCase().includes(q);
  const local = list?.local.filter(match) ?? [];
  const remote = list?.remote.filter(match) ?? [];
  const shown = [...local, ...remote];
  const wanted = picked ?? list?.current ?? list?.local[0] ?? null;
  // A branch hidden by the filter gives way to the first one shown, as in the prototype.
  const base =
    wanted && (shown.includes(wanted) || shown.length === 0) ? wanted : (shown[0] ?? null);
  const rows: Row[] = [
    ...(local.length ? [{ head: "Local" }, ...local.map((branch) => ({ branch }))] : []),
    ...(remote.length ? [{ head: "Remote" }, ...remote.map((branch) => ({ branch }))] : []),
  ];

  const listId = useId();
  const scroller = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: (i) => ("head" in rows[i] ? 22 : 24),
    overscan: 6,
  });

  // The base's row: a branch both local and remote is its first.
  const at = rows.findIndex((r) => "branch" in r && r.branch === base);
  // Named to a screen reader only while it is drawn: the list may be scrolled away from it.
  const drawn = virtual.getVirtualItems().some((item) => item.index === at);

  // The service created the worktree: run the project's setup script in a terminal of its
  // own (6.8), open its terminal, select it, and close unless the service had something to
  // say about it.
  const handled = useRef(created);
  useEffect(() => {
    if (!created || handled.current === created) return;
    handled.current = created;
    const setup = scriptsOf(useHive.getState().settings, created.project).setup;
    if (setup) showOpenFailure(openWith(created.path, setup));
    const claude = startClaude && !fromIssue;
    if (openTerminal) showOpenFailure((claude ? openClaude : openTerminalIn)(created.path));
    select(created.path);
    if (created.notes.length === 0) close();
  }, [created, openTerminal, startClaude, fromIssue]);

  const move = (step: number) => {
    const next = shown[Math.max(0, Math.min(shown.length - 1, shown.indexOf(base ?? "") + step))];
    if (next === undefined) return;
    setPicked(next);
    virtual.scrollToIndex(rows.findIndex((r) => "branch" in r && r.branch === next));
  };

  const canCreate = fromIssue
    ? number !== null && !failed
    : name !== "" && check?.error === null && !failed;

  // What will exist: nothing of a name the service refuses, which would never be.
  const made = check?.folder && (name === "" || check.error === null) ? check : undefined;
  const from = base ? `(from ${base})` : undefined;
  const plan = fromIssue ? (
    <>
      <span>branch </span>
      <span>named from the issue's number and title {from}</span>
    </>
  ) : (
    <>
      <Fact name="folder">{made ? made.folder : ""}</Fact>
      <Fact name="branch" note={made && from}>
        {made ? made.branch : ""}
      </Fact>
    </>
  );

  return (
    <Dialog
      focus="input[name=name]"
      onSubmit={() => {
        if (created) close();
        else if (canCreate && fromIssue)
          wait("create_issue_worktree", () =>
            transport.createIssueWorktree(project, number as number, base),
          );
        else if (canCreate)
          wait("create_worktree", () => transport.createWorktree(project, name, base));
      }}
    >
      <Dialog.Header subject={projects.find((p) => p.id === project)?.name}>
        New worktree
      </Dialog.Header>
      {created ? (
        <Dialog.Body>
          <p className="created">
            Created <code>{created.path}</code>
          </p>
          <ul className="notes">
            {created.notes.map((note) => (
              <li key={note}>{note}</li>
            ))}
          </ul>
        </Dialog.Body>
      ) : (
        <Dialog.Body>
          <div className="field">
            <span id="new-worktree-from">Start from</span>
            <fieldset className="segmented" aria-labelledby="new-worktree-from">
              {[false, true].map((issueMode) => (
                <button
                  type="button"
                  key={String(issueMode)}
                  aria-pressed={fromIssue === issueMode}
                  onClick={() => {
                    setFromIssue(issueMode);
                    edited();
                  }}
                >
                  {issueMode ? "From issue" : "New branch"}
                </button>
              ))}
            </fieldset>
          </div>
          <div className="field">
            <span id="new-worktree-project">Project</span>
            <Select
              aria-labelledby="new-worktree-project"
              value={project}
              options={projects.map((p) => ({ value: p.id, label: p.name }))}
              onChange={(value) => {
                setProject(value);
                edited();
                setPicked(null);
                setQuery("");
              }}
            />
          </div>
          <div className="field">
            {fromIssue ? (
              <>
                <label htmlFor="new-worktree-issue">Issue number</label>
                <input
                  id="new-worktree-issue"
                  ref={field}
                  name="issue"
                  value={issue}
                  onChange={(e) => {
                    setIssue(e.target.value);
                    edited();
                  }}
                  placeholder="e.g. 42"
                  inputMode="numeric"
                  spellCheck={false}
                  autoComplete="off"
                  aria-invalid={Boolean(error)}
                />
              </>
            ) : (
              <>
                <label htmlFor="new-worktree-name">Worktree name</label>
                <input
                  id="new-worktree-name"
                  ref={field}
                  name="name"
                  value={name}
                  onChange={(e) => {
                    setName(e.target.value);
                    edited();
                  }}
                  placeholder="e.g. fix-cart"
                  spellCheck={false}
                  autoComplete="off"
                  aria-invalid={Boolean(error)}
                />
              </>
            )}
            {error && (
              <span className="field-error" role="alert">
                {error}
              </span>
            )}
          </div>
          <div className="field">
            <label htmlFor="new-worktree-filter">Base branch</label>
            <div className="branch-picker">
              <input
                id="new-worktree-filter"
                className="branch-filter"
                role="combobox"
                aria-expanded="true"
                aria-autocomplete="list"
                aria-controls={listId}
                aria-activedescendant={drawn ? rowId(listId, at) : undefined}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
                  if (!step) return;
                  e.preventDefault();
                  move(step);
                }}
                placeholder="Filter local and remote branches"
                spellCheck={false}
                autoComplete="off"
              />
              <kbd>↑↓</kbd>
              {list && rows.length === 0 && (
                <div className="branch-empty" role="status">
                  {list.error ?? "No branches found"}
                </div>
              )}
              <div
                className="branch-list"
                ref={scroller}
                role="listbox"
                id={listId}
                aria-label="Branches"
                hidden={list !== null && rows.length === 0}
              >
                <div style={{ height: virtual.getTotalSize(), position: "relative" }}>
                  {virtual.getVirtualItems().map((item) => {
                    const row = rows[item.index];
                    const style = { transform: `translateY(${item.start}px)` };
                    if ("head" in row) {
                      return (
                        <div
                          key={row.head}
                          className="branch-head"
                          role="presentation"
                          style={style}
                        >
                          {row.head}
                        </div>
                      );
                    }
                    return (
                      // The filter keeps the focus and moves through them with ↑↓.
                      // biome-ignore lint/a11y/useKeyWithClickEvents: as above.
                      <div
                        key={row.branch}
                        id={rowId(listId, item.index)}
                        role="option"
                        tabIndex={-1}
                        aria-selected={row.branch === base}
                        className="branch-row"
                        style={style}
                        onMouseDown={(e) => e.preventDefault()}
                        onClick={() => setPicked(row.branch)}
                      >
                        <BranchIcon />
                        <span className="branch-name">{row.branch}</span>
                        {row.branch === list?.current && <span className="badge">default</span>}
                        {row.branch === base && <CheckIcon />}
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>
          <label className="checkbox">
            <input
              type="checkbox"
              checked={openTerminal}
              onChange={(e) => setOpenTerminal(e.target.checked)}
            />
            Open a terminal in the new worktree
          </label>
          {!fromIssue && (
            <label className="checkbox">
              <input
                type="checkbox"
                checked={openTerminal && startClaude}
                disabled={!openTerminal}
                onChange={(e) => setStartClaude(e.target.checked)}
              />
              Start claude in the terminal
            </label>
          )}
        </Dialog.Body>
      )}
      <Dialog.Footer line={created ? undefined : plan}>
        {created ? (
          <Dialog.Submit>Close</Dialog.Submit>
        ) : (
          <>
            <Dialog.Cancel />
            <Dialog.Submit disabled={!canCreate} waiting={waiting}>
              {waiting ? "Creating…" : "Create worktree"}
            </Dialog.Submit>
          </>
        )}
      </Dialog.Footer>
    </Dialog>
  );
}

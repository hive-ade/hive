import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { EditorState } from "@codemirror/state";
import { BlockType, EditorView } from "@codemirror/view";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { asMac } from "../../test/mac";
import { onMessage } from "../connect";
import type { FileText } from "../protocol";
import { apply } from "../reduce";
import { ConfirmDialog } from "../shell/ConfirmDialog";
import { TerminalArea } from "../shell/TerminalArea";
import { codeKey, initialState, setOpenFile, useHive } from "../store";
import { transport } from "../transport";
import { FLUSH_MS } from "./codeSync";
import { saveOpenFile } from "./EditView";
import { atCursor } from "./references";

afterEach(() => {
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

const worktree = "/w";
const answer = (content: string | null, patch: Partial<FileText> = {}) =>
  apply({
    type: "file",
    worktree,
    path: "a.ts",
    content,
    base: "base\n",
    version: content && `v:${content}`,
    binary: false,
    too_large: false,
    error: null,
    ...patch,
  });
const view = () => EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement);
const type = (text: string) =>
  act(() => view()?.dispatch({ changes: { from: 0, to: view()?.state.doc.length, insert: text } }));
const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
// The file tab's × turns into the unsaved dot, and says so in its name.
const dirty = () => screen.queryByRole("button", { name: /\(unsaved changes\)$/ });
const banner = () => screen.queryByRole("alert");

/** A file without changes, opened from the tree: editable once its text arrives. */
function editing(content = "one\n") {
  const saves = spyOn(transport, "saveFile").mockImplementation(async () => {});
  act(() => setOpenFile({ worktree, path: "a.ts" }, true));
  render(<TerminalArea />);
  act(() => answer(content));
  return saves;
}

test("the line menu asks about the buffer's lines, never a removed one (27.5)", () => {
  editing();
  const shown = view() as EditorView;
  const gutter = shown.dom.querySelector(".cm-gutters") as Element;
  const at = spyOn(shown, "lineBlockAtHeight");
  const block = (type: BlockType) =>
    ({ from: 0, to: 0, top: 0, bottom: 14, height: 14, type }) as ReturnType<typeof at>;
  at.mockReturnValue(block(BlockType.WidgetBefore));
  fireEvent.contextMenu(gutter);
  expect(useHive.getState().lineMenu).toBeNull();
  at.mockReturnValue(block(BlockType.Text));
  fireEvent.contextMenu(gutter);
  expect(useHive.getState().lineMenu).toMatchObject({ path: "a.ts", line: 1, side: "worktree" });
});

test("an unchanged file is edited and saved with the version it was read at", () => {
  const saves = editing();
  expect(view()?.state.facet(EditorState.readOnly)).toBe(false);
  expect(screen.queryByText("No changes in this file.")).toBeNull();
  expect(button("Save").disabled).toBe(true);
  expect(dirty()).toBeNull();

  type("two\n");
  expect(dirty()).not.toBeNull();
  fireEvent.click(button("Save"));
  expect(saves.mock.calls).toEqual([[worktree, "a.ts", "two\n", "v:one\n"]]);
  expect(button("Save").disabled).toBe(true); // Until the service answers.
  saveOpenFile(); // Nothing more to send meanwhile.
  expect(saves).toHaveBeenCalledTimes(1);
  act(() => apply({ type: "file_saved", worktree, path: "a.ts", version: "v:two\n" }));
  expect(dirty()).toBeNull();

  // A failure is shown under the header.
  type("three\n");
  fireEvent.click(button("Save"));
  const failure = { type: "save_failed", worktree, path: "a.ts", error: "io" } as const;
  act(() => apply({ ...failure, message: "No space left on device" }));
  expect(screen.getByText("No space left on device")).toBeDefined();
  expect(button("Save").disabled).toBe(false);
});

test("a save the app cannot send fails at once instead of waiting forever", async () => {
  const saves = editing();
  saves.mockImplementation(() => Promise.reject("not connected to the hive service"));
  type("two\n");
  fireEvent.click(button("Save"));
  await waitFor(() => expect(screen.getByText("not connected to the hive service")).toBeDefined());
  expect(button("Save").disabled).toBe(false);

  // A late rejection leaves another open file's buffer alone.
  let reject: (reason: string) => void = () => {};
  saves.mockImplementation(() => new Promise((_, no) => (reject = no)));
  fireEvent.click(button("Save"));
  act(() => {
    setOpenFile({ worktree, path: "b.ts" }, true);
    answer("b\n", { path: "b.ts" });
  });
  await act(async () => reject("late"));
  expect(useHive.getState().edit?.path).toBe("b.ts");
  expect(useHive.getState().edit?.error).toBeNull();
});

test("a clean buffer follows the disk; a dirty one shows the conflict banner", () => {
  editing();
  const editor = view();
  act(() => answer("agent\n"));
  expect(view()).toBe(editor); // Reloaded in place.
  expect(view()?.state.doc.toString()).toBe("agent\n");
  expect(banner()).toBeNull();

  type("mine\n");
  act(() => answer("agent 2\n"));
  expect(banner()?.textContent).toContain("Changed on disk.");
  expect(view()?.state.doc.toString()).toBe("mine\n");
  fireEvent.click(button("View diff"));
  expect(view()?.dom.classList.contains("cm-merge-b")).toBe(true);
  expect(view()?.state.facet(EditorState.readOnly)).toBe(true);
  fireEvent.click(button("View diff"));
  expect(view()?.dom.classList.contains("cm-merge-b")).toBe(false);

  fireEvent.click(button("View diff"));
  fireEvent.click(button("Reload"));
  expect(banner()).toBeNull();
  expect(view()?.state.doc.toString()).toBe("agent 2\n");
  expect(view()?.dom.classList.contains("cm-merge-b")).toBe(false);
  expect(dirty()).toBeNull();

  type("mine again\n");
  act(() => answer(null));
  expect(banner()?.textContent).toContain("Deleted on disk.");
  fireEvent.click(button("Keep mine"));
  expect(banner()).toBeNull();
  expect(view()?.state.doc.toString()).toBe("mine again\n");
  expect(dirty()).not.toBeNull();
});

test("only a text on disk looked at with View diff counts as shown after Keep mine (37.12)", () => {
  editing();
  const shown = () => useHive.getState().edit?.shown;
  type("mine\n");
  act(() => answer("agent\n"));
  fireEvent.click(button("Keep mine"));
  expect(shown()).toBe("v:one\n");
  act(() => answer("agent 2\n"));
  fireEvent.click(button("View diff"));
  fireEvent.click(button("Keep mine"));
  expect(shown()).toBeUndefined();
});

test("a changed file switches between its diff and editable text", () => {
  spyOn(transport, "saveFile").mockImplementation(async () => {});
  apply({
    type: "changes",
    path: worktree,
    base: "head",
    branch: null,
    base_error: null,
    files: [
      { path: "a.ts", status: "modified", old_path: null, added: 1, removed: 1, staged: null },
    ],
    added: 1,
    removed: 1,
    error: null,
  });
  act(() => setOpenFile({ worktree, path: "a.ts" }));
  render(<TerminalArea />);
  expect(button("Edit").disabled).toBe(true); // No text yet.
  act(() => answer("one\n"));
  expect(view()?.state.facet(EditorState.readOnly)).toBe(true);
  fireEvent.click(button("Edit"));
  expect(view()?.state.facet(EditorState.readOnly)).toBe(false);
  expect(button("Diff").disabled).toBe(false);
  type("two\n");
  expect(button("Diff").disabled).toBe(true);
  expect(button("Diff").title).toBe("Save or reload the file first");
  type("one\n");
  fireEvent.click(button("Diff"));
  expect(view()?.dom.classList.contains("cm-merge-b")).toBe(true);
  expect(button("Edit").disabled).toBe(false);
});

test("the header shows no badge for a working agent and opens the file elsewhere (24.11)", () => {
  const opened = spyOn(transport, "openInEditor").mockImplementation(async () => {});
  editing();
  expect(screen.queryByText("Agent working here")).toBeNull();
  act(() => {
    apply({ type: "agent_detected", channel: 1, id: "s", project: "/p", worktree, cwd: worktree });
    apply({
      type: "agent_state",
      id: "s",
      state: "working",
      urgency: 2,
      pending: false,
      interrupted: false,
      alert: null,
      notify: false,
      subagents: [],
      activity: null,
      since_ms: 0,
    });
  });
  expect(useHive.getState().agentStates.s?.state).toBe("working");
  expect(screen.queryByText("Agent working here")).toBeNull();

  fireEvent.click(button("Open in external editor"));
  expect(opened.mock.calls).toEqual([[worktree, "a.ts", false]]);
  act(() => useHive.setState({ editorNotice: "Only the Hive app opens an external editor" }));
  expect(screen.getByText("Only the Hive app opens an external editor")).toBeDefined();
  // The notice is put away by its × (35.1).
  fireEvent.click(button("Dismiss"));
  expect(useHive.getState().editorNotice).toBeNull();
  expect(screen.queryByText("Only the Hive app opens an external editor")).toBeNull();
});

test("F12 and Shift+F12 ask of a repository's file, never of a folder project's (30.3)", () => {
  const defs = spyOn(transport, "findDefinition").mockImplementation(async () => {});
  const refs = spyOn(transport, "findReferences").mockImplementation(async () => {});
  editing("word\n");
  // One selection only: ⌘-click took no add-cursor away (the ledger's 30.3 row).
  expect(view()?.state.facet(EditorState.allowMultipleSelections)).toBe(false);
  atCursor("definition");
  expect(defs).toHaveBeenCalledTimes(1);
  cleanup();
  useHive.setState({ projects: { [worktree]: { folder: true, worktrees: [] } as never } });
  editing("word\n");
  atCursor("definition");
  atCursor("references");
  expect([defs.mock.calls.length, refs.mock.calls.length]).toEqual([1, 0]);
});

test("a definition's file outside the worktree shows read-only, even when asked to edit (Q5)", () => {
  const lib = "/usr/lib/lib.d.ts";
  act(() => setOpenFile({ worktree, path: lib }, true));
  render(<TerminalArea />);
  act(() =>
    apply({
      type: "file",
      worktree,
      path: lib,
      content: "interface X {}\n",
      base: null,
      version: null,
      binary: false,
      too_large: false,
      error: null,
      external: true,
    }),
  );
  expect(useHive.getState().edit).toBeNull();
  expect(screen.getByText("Read-only: outside the worktree.")).toBeDefined();
  expect(view()?.state.facet(EditorState.readOnly)).toBe(true);
  for (const name of ["Save", "Edit", "Open in external editor", "Comment"])
    expect(screen.queryByRole("button", { name })).toBeNull();
});

test("the file view's tooltips name each platform's keys and default app", () => {
  editing();
  expect(button("Save").title).toBe("Save (Ctrl+S)");
  expect(button("Open in external editor").title).toBe(
    "Open in external editor (the Windows default app for the file)",
  );
  cleanup();
  asMac();
  editing();
  expect(button("Save").title).toBe("Save (⌘S)");
  expect(button("Open in external editor").title).toBe(
    "Open in external editor (the default app for the file)",
  );
});

test("unsaved edits are dropped only when the user agrees, in a Hive dialog", () => {
  const native = spyOn(window, "confirm");
  const asked = () => screen.queryByRole("dialog", { name: "Discard changes?" });
  editing();
  render(<ConfirmDialog />);
  fireEvent.click(button("Close file a.ts"));
  expect(asked()).toBeNull(); // Clean: closes at once.
  expect(useHive.getState().openFile).toBeNull();

  cleanup();
  editing();
  render(<ConfirmDialog />);
  type("mine\n");
  fireEvent.click(button("Close file a.ts (unsaved changes)"));
  expect(asked()?.textContent).toContain("Your unsaved changes to a.ts will be lost.");
  fireEvent.click(button("Cancel"));
  expect(useHive.getState().openFile).not.toBeNull();
  expect(dirty()).not.toBeNull();
  fireEvent.click(button("Close file a.ts (unsaved changes)"));
  fireEvent.click(button("Discard"));
  expect(useHive.getState().openFile).toBeNull();
  expect(screen.queryByRole("region", { name: "a.ts" })).toBeNull();
  expect(native).not.toHaveBeenCalled();
});

test("a remote space's file has no external editor here (26.18)", () => {
  editing();
  act(() => useHive.setState({ host: "gpu-box" }));
  expect(screen.queryByRole("button", { name: "Open in external editor" })).toBeNull();
});

test("the buffer reaches its language server: opened, edited, opened anew on a reload, closed", async () => {
  const opens = spyOn(transport, "codeOpen").mockImplementation(async () => {});
  const edits = spyOn(transport, "codeEdit").mockImplementation(async () => {});
  const closes = spyOn(transport, "codeClose").mockImplementation(async () => {});
  editing();
  expect(opens.mock.calls).toEqual([[worktree, "a.ts", "one\n", null]]);
  type("two\n");
  const replaced = [{ from: 0, to: 4, text: "two\n" }];
  await waitFor(() => expect(edits.mock.calls).toEqual([[worktree, "a.ts", 1, replaced, null]]));
  // Saved: the server has the buffer already.
  fireEvent.click(button("Save"));
  act(() => apply({ type: "file_saved", worktree, path: "a.ts", version: "v:two\n" }));
  expect(opens).toHaveBeenCalledTimes(1);
  // An agent rewrote the file while the buffer was clean: its server gets the new text.
  act(() => answer("agent\n"));
  expect(opens.mock.calls.at(-1)).toEqual([worktree, "a.ts", "agent\n", null]);
  // Keep mine: the buffer is not the disk's, so nothing opens anew.
  type("mine\n");
  act(() => answer("agent 2\n"));
  fireEvent.click(button("Keep mine"));
  expect(opens).toHaveBeenCalledTimes(2);
  act(() => useHive.setState({ codeFiles: { [codeKey(worktree, "a.ts")]: "typescript" } }));
  cleanup();
  expect(closes.mock.calls).toEqual([[worktree, "a.ts", null]]);
  // Its language is forgotten with it.
  expect(useHive.getState().codeFiles).toEqual({});
});

test("a link back opens the file again with the buffer as it is", () => {
  const opens = spyOn(transport, "codeOpen").mockImplementation(async () => {});
  spyOn(transport, "codeEdit").mockImplementation(async () => {});
  act(() => useHive.setState({ connection: { status: "connected", version: "1", distro: null } }));
  editing();
  type("typed\n");
  // The service restarted (or the link dropped) and forgot it.
  act(() => useHive.setState({ connection: { status: "connecting" } }));
  expect(opens).toHaveBeenCalledTimes(1);
  act(() => useHive.setState({ connection: { status: "connected", version: "1", distro: null } }));
  expect(opens.mock.calls.at(-1)).toEqual([worktree, "a.ts", "typed\n", null]);
  // Another host's link coming back is not this file's.
  act(() => useHive.setState({ links: { "gpu-box": { state: "connected", since: 1 } } }));
  expect(opens).toHaveBeenCalledTimes(2);
});

test("a remote space's file opens again when its own host's link is back", () => {
  const opens = spyOn(transport, "codeOpen").mockImplementation(async () => {});
  act(() => setOpenFile({ worktree, path: "a.ts" }, true));
  act(() => answer("one\n"));
  useHive.setState({ host: "gpu-box", links: { "gpu-box": { state: "connected", since: 1 } } });
  render(<TerminalArea />);
  expect(opens.mock.calls).toEqual([[worktree, "a.ts", "one\n", "gpu-box"]]);
  const reason = { state: "reconnecting", reason: "lost", retry_secs: 1, since: 2 } as const;
  act(() => useHive.setState({ links: { "gpu-box": reason } }));
  act(() => useHive.setState({ links: { "gpu-box": { state: "connected", since: 3 } } }));
  expect(opens.mock.calls.at(-1)).toEqual([worktree, "a.ts", "one\n", "gpu-box"]);
  expect(opens).toHaveBeenCalledTimes(2);
});

test("a file's close goes to the host it was opened on, whichever is shown by then", () => {
  const opens = spyOn(transport, "codeOpen").mockImplementation(async () => {});
  const closes = spyOn(transport, "codeClose").mockImplementation(async () => {});
  editing();
  expect(opens.mock.calls).toEqual([[worktree, "a.ts", "one\n", null]]);
  act(() => useHive.setState({ host: "gpu-box" }));
  cleanup();
  expect(closes.mock.calls).toEqual([[worktree, "a.ts", null]]);
});

test("the file's diagnostics show when they are about the text the service has, and go with it", async () => {
  spyOn(transport, "codeOpen").mockImplementation(async () => {});
  const edits = spyOn(transport, "codeEdit").mockImplementation(async () => {});
  spyOn(transport, "codeClose").mockImplementation(async () => {});
  const diagnose = (seq: number, path = "a.ts", n = 1) =>
    act(() => {
      const items = Array.from({ length: n }, () => ({
        from: 0,
        to: 3,
        severity: "error" as const,
        message: "m",
        code: null,
      }));
      apply({ type: "code_diagnostics", worktree, path, seq, items });
    });
  const underlined = () => document.querySelectorAll(".cm-content .cm-diagnostic").length;
  const kept = () => Object.keys(useHive.getState().codeDiagnostics);
  // A file the editor has not sent to its server: dropped.
  diagnose(0);
  expect(kept()).toEqual([]);
  editing();
  diagnose(0);
  expect(underlined()).toBe(1);
  // Typed, not yet sent: those about seq 0 are another text's; none left is none, whatever.
  act(() => view()?.dispatch({ changes: { from: 4, insert: "x" } }));
  diagnose(0, "a.ts", 2);
  expect(underlined()).toBe(1);
  diagnose(0, "a.ts", 0);
  expect(underlined()).toBe(0);
  await waitFor(() => expect(edits).toHaveBeenCalledTimes(1));
  // The ones about seq 1 show; another file's (never sent) are dropped.
  diagnose(1);
  expect(underlined()).toBe(1);
  diagnose(1, "b.ts");
  expect(kept()).toEqual([codeKey(worktree, "a.ts")]);
  cleanup();
  // Forgotten with the file, and a late one is not kept.
  expect(kept()).toEqual([]);
  diagnose(1);
  expect(kept()).toEqual([]);
});

test("the symbol under the cursor is asked of the file's host and its occurrences painted (30.2b)", async () => {
  spyOn(transport, "codeOpen").mockImplementation(async () => {});
  const edits = spyOn(transport, "codeEdit").mockImplementation(async () => {});
  const finds = spyOn(transport, "findOccurrences").mockImplementation(async () => {});
  const cancels = spyOn(transport, "cancelQuery").mockImplementation(async () => {});
  editing("one two one\n");
  const at = (pos: number) => act(() => view()?.dispatch({ selection: { anchor: pos } }));
  at(9);
  await waitFor(() => expect(finds).toHaveBeenCalledTimes(1));
  const [id, ...asked] = finds.mock.calls[0] as Parameters<typeof transport.findOccurrences>;
  expect(asked).toEqual([worktree, "a.ts", 0, 9, null]);
  const ranges = [
    { from: 0, to: 3 },
    { from: 8, to: 11 },
  ];
  act(() => apply({ type: "occurrences", id, ranges, source: "server" }));
  expect(document.querySelectorAll(".cm-occurrence")).toHaveLength(2);
  await waitFor(() =>
    expect(document.querySelector(".cm-occurrence-count")?.textContent).toBe("2 occurrences"),
  );
  // Typed, then rested at once: the edit goes before the query, which asks about its seq.
  act(() => view()?.dispatch({ changes: { from: 12, insert: "one" } }));
  at(13);
  await waitFor(() => expect(finds).toHaveBeenCalledTimes(2));
  expect(edits).toHaveBeenCalledTimes(1);
  expect(finds.mock.calls[1]?.slice(1)).toEqual([worktree, "a.ts", 1, 13, null]);
  // Moved on before the answer: cancelled at the file's host.
  at(5);
  expect(cancels.mock.calls).toEqual([[finds.mock.calls[1]?.[0], null]]);
});

test("a query the app cannot send leaves the text matches (30.2b)", async () => {
  spyOn(transport, "codeOpen").mockImplementation(async () => {});
  spyOn(transport, "findOccurrences").mockImplementation(async () => {
    throw new Error("not connected");
  });
  editing("ab ab\n");
  act(() => view()?.dispatch({ selection: { anchor: 0 } }));
  await waitFor(() => expect(document.querySelectorAll(".cm-occurrence")).toHaveLength(2));
  cleanup();
  // Gone with the file: a late answer reaches no editor.
  act(() => apply({ type: "occurrences", id: 1, ranges: [], source: "text" }));
  expect(document.querySelector(".cm-occurrence")).toBeNull();
  expect(useHive.getState().occurrences).toEqual({ id: 1, ranges: [], source: "text", host: null });
});

test("completions are asked of the file's host about the buffer as it is, their docs too (31.5)", async () => {
  spyOn(transport, "codeOpen").mockImplementation(async () => {});
  const edits = spyOn(transport, "codeEdit").mockImplementation(async () => {});
  const completes = spyOn(transport, "complete").mockImplementation(async () => {});
  const resolves = spyOn(transport, "resolveCompletion").mockImplementation(async () => {});
  editing("x\n");
  act(() =>
    view()?.dispatch({
      changes: { from: 1, insert: "co" },
      selection: { anchor: 3 },
      userEvent: "input.type",
    }),
  );
  await waitFor(() => expect(completes).toHaveBeenCalledTimes(1));
  // The edit went first: the query is about its seq.
  expect(edits).toHaveBeenCalledTimes(1);
  const [id, ...asked] = completes.mock.calls[0] as Parameters<typeof transport.complete>;
  expect(asked).toEqual([worktree, "a.ts", 1, 3, false, null]);
  const item = { label: "xco", detail: null, edit: { from: 0, to: 3, text: "xco" }, edits: [] };
  act(() => onMessage({ type: "completions", id, from: 0, items: [item], incomplete: false }));
  await waitFor(() => expect(resolves).toHaveBeenCalledTimes(1));
  expect(resolves.mock.calls[0]?.slice(1)).toEqual([worktree, "a.ts", 1, id, 0, null]);
});

test("a teammate's editor asks for no completions (31.5)", async () => {
  spyOn(transport, "codeOpen").mockImplementation(async () => {});
  const completes = spyOn(transport, "complete").mockImplementation(async () => {});
  const host = "alice@gpu";
  const you = { name: "bob", display: "Bob", role: "collaborator" } as const;
  act(() => setOpenFile({ worktree, path: "a.ts" }, true));
  act(() => answer("x\n"));
  useHive.setState({
    host,
    links: { [host]: { state: "connected", since: 0, owner: "alice", you } },
  });
  render(<TerminalArea />);
  act(() =>
    view()?.dispatch({
      changes: { from: 1, insert: "co" },
      selection: { anchor: 3 },
      userEvent: "input.type",
    }),
  );
  await new Promise((resolve) => setTimeout(resolve, 250));
  expect(completes).not.toHaveBeenCalled();
});

test("a teammate's file is never handed to the owner's servers (38.21d)", async () => {
  const sent = (["codeOpen", "codeEdit", "codeClose"] as const).map((name) =>
    spyOn(transport, name).mockImplementation(async () => {}),
  );
  const host = "alice@gpu";
  const you = { name: "bob", display: "Bob", role: "collaborator" } as const;
  act(() => setOpenFile({ worktree, path: "a.ts" }, true));
  act(() => answer("x\n"));
  useHive.setState({
    host,
    links: { [host]: { state: "connected", since: 0, owner: "alice", you } },
  });
  render(<TerminalArea />);
  type("y\n");
  await new Promise((resolve) => setTimeout(resolve, FLUSH_MS * 2));
  cleanup();
  expect(sent.map((ask) => ask.mock.calls)).toEqual([[], [], []]);
});

test("a teammate's editor finds text matches itself, never asking the owner's servers (30.2b)", async () => {
  spyOn(transport, "codeOpen").mockImplementation(async () => {});
  const finds = spyOn(transport, "findOccurrences").mockImplementation(async () => {});
  const host = "alice@gpu";
  const you = { name: "bob", display: "Bob", role: "collaborator" } as const;
  act(() => setOpenFile({ worktree, path: "a.ts" }, true));
  act(() => answer("ab ab\n"));
  useHive.setState({
    host,
    links: { [host]: { state: "connected", since: 0, owner: "alice", you } },
  });
  render(<TerminalArea />);
  act(() => view()?.dispatch({ selection: { anchor: 0 } }));
  await waitFor(() => expect(document.querySelectorAll(".cm-occurrence")).toHaveLength(2));
  await waitFor(() =>
    expect(document.querySelector(".cm-occurrence-count")?.textContent).toBe("2 text matches"),
  );
  expect(finds).not.toHaveBeenCalled();
  expect(useHive.getState().notices).toEqual([]);
});

import { afterEach, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { holdPart } from "../test/latePart";
import { editorPart, markdownPart } from "./parts";
import { apply } from "./reduce";
import { OutputDialog } from "./shell/CommandOutput";
import { PromptPane } from "./shell/PromptView";
import { RightPanel } from "./shell/RightPanel";
import { TerminalArea } from "./shell/TerminalArea";
import {
  initialState,
  openModal,
  select,
  setEdit,
  setOpenFile,
  setRendered,
  setTableShown,
  useHive,
} from "./store";
import { transport } from "./transport";
import { MOCK_REPOS } from "./transport/mock";
import { type EditBuffer, toText } from "./viewer/buffer";

// 38.26: the views whose code loads after the first paint, shown before it came or when it does
// not come: a buffer is still saved and its notes still show, and the focus goes where the user
// left it.

const [, api] = MOCK_REPOS;
const { id, path: worktree } = api.worktrees[1];
let save = spyOn(transport, "saveFile");

beforeEach(() => {
  save = spyOn(transport, "saveFile").mockResolvedValue();
  useHive.setState(initialState, true);
});
afterEach(() => {
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

/** `path` open to be edited. */
function show(path: string) {
  spyOn(transport, "listChanges").mockImplementation(async () => {});
  apply({ type: "projects", projects: MOCK_REPOS });
  render(
    <>
      <RightPanel />
      <TerminalArea />
    </>,
  );
  act(() => {
    select(id);
    setOpenFile({ worktree, path }, true);
    const text = { content: "old", base: "old", version: "v", error: null };
    apply({ type: "file", worktree, path, ...text, binary: false, too_large: false });
  });
}
const type = (text: string) => act(() => setEdit({ ...edit(), doc: toText(text) }));
const edit = () => useHive.getState().edit as EditBuffer;
const view = () => document.querySelector(".file-view") as HTMLElement;
const again = () => screen.getByRole("button", { name: "Try again" });
const ctrlS = () => fireEvent.keyDown(document.body, { key: "s", ctrlKey: true });

test("a file without its editor is saved by ⌘S, and says it changed on disk and why a save failed", async () => {
  const { come, fail } = holdPart(editorPart);
  show("src/a.ts");
  type("new");
  expect(view().textContent).toContain("Loading…");
  ctrlS();
  expect(save.mock.calls).toEqual([[worktree, "src/a.ts", "new", "v"]]);
  await fail();
  act(() =>
    setEdit({
      ...edit(),
      saving: null,
      error: "disk full",
      conflict: { content: "x", version: "w" },
    }),
  );
  expect(view().textContent).toContain("disk full");
  expect(view().textContent).toContain("Changed on disk.");
  fireEvent.click(screen.getByRole("button", { name: "Keep mine" }));
  ctrlS();
  expect(save.mock.calls[1]).toEqual([worktree, "src/a.ts", "new", "w"]);
  // With its editor, the notes are the editor's: once.
  act(() => setEdit({ ...edit(), saving: null, error: "disk full" }));
  fireEvent.click(again());
  await come();
  expect(view().querySelectorAll(".files-error").length).toBe(1);
  expect(document.activeElement).toBe(view().querySelector(".cm-content"));
});

test("a preview without its Markdown is saved by ⌘S, which shows the text; its failure is not the editor's", async () => {
  const { fail } = holdPart(markdownPart);
  show("README.md");
  type("# new");
  act(() => setRendered(true));
  await fail();
  fireEvent.click(again());
  await fail();
  expect(screen.getByRole("alert").textContent).toStartWith("Hive still could not load the Mark");
  const editor = holdPart(editorPart);
  ctrlS();
  expect(save.mock.calls).toEqual([[worktree, "README.md", "# new", "v"]]);
  await editor.fail();
  // The editor's own first failure: the Markdown view's tries are not counted.
  expect(screen.getByRole("alert").textContent).toStartWith("Hive could not load the editor.");
});

test("a table that came at a second try has the focus in its file", async () => {
  const { come, fail } = holdPart(editorPart);
  show("data/orders.csv");
  act(() => {
    setTableShown(true);
    const sheets = [{ name: "", rows: [["id"], ["1"]], total: 2, partial: false }];
    apply({ type: "table", worktree, path: "data/orders.csv", sheets, error: null });
  });
  await fail();
  type("id\n2\n");
  ctrlS();
  expect(save).toHaveBeenCalledTimes(1);
  fireEvent.click(again());
  await come();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(document.activeElement).toBe(view());
});

/** The prompt's tab; a terminal has the keyboard as it opens. */
function prompt(): HTMLInputElement {
  render(
    <>
      <input aria-label="terminal" />
      <PromptPane />
    </>,
  );
  const terminal = screen.getByLabelText("terminal") as HTMLInputElement;
  terminal.focus();
  act(() => {
    apply({ type: "projects", projects: MOCK_REPOS });
    useHive.setState({ tabs: [{ id: 7, cwd: worktree }], selection: worktree, activeTab: 7 });
    apply({ type: "terminal_opened", channel: 7, worktree, account: "Default" });
    apply({ type: "prompt_opened", channel: 7, prompt: "1", content: "Fix" });
  });
  return terminal;
}

test("a prompt's editor that came late takes the keyboard, unless the user took it elsewhere", async () => {
  let editor = holdPart(editorPart);
  prompt();
  expect(document.activeElement?.textContent).toBe("Loading…");
  await editor.come();
  expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Prompt" }));

  cleanup();
  useHive.setState(initialState, true);
  mock.restore();
  editor = holdPart(editorPart);
  const terminal = prompt();
  terminal.focus();
  await editor.come();
  expect(screen.getByRole("textbox", { name: "Prompt" })).toBeTruthy();
  expect(document.activeElement).toBe(terminal);
});

test("an output's text that came late leaves the focus on the dialog's button the user went to", async () => {
  const { come } = holdPart(editorPart);
  const output = { command: "ls", exit: 0, text: "a\nb", missing: null };
  act(() => {
    openModal("command-output");
    useHive.setState({ commandOutput: { worktree, output } });
  });
  render(<OutputDialog />);
  const copy = screen.getByRole("button", { name: "Copy" });
  copy.focus();
  await come();
  expect(screen.getByRole("textbox", { name: "Output" })).toBeTruthy();
  expect(document.activeElement).toBe(copy);
});

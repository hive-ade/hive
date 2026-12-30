import { afterEach, expect, spyOn, test } from "bun:test";
import { EditorView } from "@codemirror/view";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { App } from "../App";
import { apply } from "../reduce";
import { initialState, useHive } from "../store";
import { transport } from "../transport";
import { MOCK_REPOS } from "../transport/mock";

const [shop] = MOCK_REPOS;
const login = shop.worktrees[1];

const typed = spyOn(transport, "setPrompt");
const closed = spyOn(transport, "closePrompt");

afterEach(() => {
  cleanup();
  typed.mockReset();
  closed.mockReset();
  useHive.setState(initialState, true);
});

/** The app with a prompt of terminal 7's agent, in `fix-login`; `tab`: with the terminal's tab. */
function show(tab = true) {
  typed.mockResolvedValue();
  closed.mockResolvedValue();
  render(<App />);
  act(() => {
    apply({ type: "projects", projects: [shop] });
    useHive.setState({
      tabs: tab ? [{ id: 7, cwd: login.path }] : [],
      selection: login.path,
      activeTab: 7,
    });
    apply({ type: "terminal_opened", channel: 7, worktree: login.path, account: "Default" });
    apply({ type: "prompt_opened", channel: 7, prompt: "1", content: "first\nline" });
  });
}
const tabNamed = (name: RegExp) => screen.queryByRole("tab", { name });
const pane = () => screen.getByRole("region", { name: /^Prompt to/ });
const view = () =>
  EditorView.findFromDOM(within(pane()).getByRole("textbox", { name: "Prompt" })) as EditorView;

test("the prompt opens focused, its cursor at the end, and says what closing it does", () => {
  show();
  expect(tabNamed(/^Prompt: fix-login/)?.getAttribute("aria-selected")).toBe("true");
  expect(view().state.doc.toString()).toBe("first\nline");
  expect(view().state.selection.main.head).toBe(10);
  expect(document.activeElement).toBe(view().contentDOM);
  expect(pane().textContent).toMatch(/Close this tab.* to give the text back to fix-login/);
  // Named by its agent's session once it has a title.
  act(() => {
    const placed = { project: shop.id, worktree: login.path, cwd: login.path };
    apply({ type: "agent_detected", channel: 7, id: "s", ...placed });
    apply({ type: "agent_title", channel: 7, id: "s", title: "Fix the login" });
  });
  expect(tabNamed(/^Prompt: Fix the login/)).toBeTruthy();
});

test("typing reaches the store, Save sends it at once, and Done gives it to Claude", () => {
  show();
  // happy-dom tells a selection changed at once, a browser later: not while the view updates.
  view().contentDOM.blur();
  act(() => view().dispatch({ changes: { from: 0, insert: "the " }, selection: { anchor: 4 } }));
  fireEvent.keyDown(view().contentDOM, { key: "s", ctrlKey: true });
  expect(typed.mock.calls).toEqual([["1", "the first\nline", null]]);
  fireEvent.click(within(pane()).getByRole("button", { name: "Done" }));
  expect(closed.mock.calls).toEqual([["1", "the first\nline", null]]);
  act(() => apply({ type: "prompt_closed", prompt: "1" }));
  expect(tabNamed(/^Prompt/)).toBeNull();
});

test("Discard changes gives them up; the tab's × closes with the text", () => {
  show();
  fireEvent.click(within(pane()).getByRole("button", { name: "Discard changes" }));
  fireEvent.click(screen.getByRole("button", { name: "Close prompt to fix-login" }));
  expect(closed.mock.calls).toEqual([
    ["1", null, null],
    ["1", "first\nline", null],
  ]);
});

test("the terminal's tab and the prompt's show in turn", () => {
  show();
  fireEvent.click(tabNamed(/^fix-login/) as HTMLElement);
  expect(screen.queryByRole("region", { name: /^Prompt to/ })).toBeNull();
  fireEvent.click(tabNamed(/^Prompt/) as HTMLElement);
  expect(view().state.doc.toString()).toBe("first\nline");
});

test("a prompt whose service cannot be reached says so in its own words, and stays", () => {
  show();
  act(() => {
    useHive.setState((s) => ({ prompts: s.prompts.map((p) => ({ ...p, away: true })) }));
  });
  expect(tabNamed(/^Prompt/)?.textContent).toContain("not reachable");
  expect(within(pane()).getByRole("alert").textContent).toContain(
    "Hive's service cannot be reached. Your text is kept here and sent once it is back.",
  );
  expect(within(pane()).getByRole("button", { name: "Copy text" })).toBeTruthy();
  expect(within(pane()).getByRole("button", { name: "Done" })).toBeTruthy();
});

test("a prompt no longer waited for says so, and its text can be copied", async () => {
  const write = spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  show(false);
  act(() => {
    apply({ type: "prompt_failed", prompt: "1", message: "Cannot save the prompt: no" });
    apply({ type: "prompt_ended", prompt: "1" });
  });
  // Its terminal's tab is gone, its own is not.
  fireEvent.click(tabNamed(/^Prompt: fix-login/) as HTMLElement);
  expect(tabNamed(/^Prompt/)?.textContent).toContain("not waiting");
  const said = within(pane()).getAllByRole("alert");
  expect(said.map((x) => x.textContent)).toEqual([
    expect.stringContaining("Claude is not waiting for this prompt"),
    "Cannot save the prompt: no",
  ]);
  expect(within(pane()).queryByRole("button", { name: "Done" })).toBeNull();
  fireEvent.click(within(pane()).getByRole("button", { name: "Copy text" }));
  await waitFor(() => expect(write.mock.calls).toEqual([["first\nline"]]));
  write.mockRestore();
});

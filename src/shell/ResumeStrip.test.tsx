import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { Terminal } from "@xterm/xterm";
import { App } from "../App";
import type { AgentState, HostMessage, ResumeTurn } from "../protocol";
import { apply } from "../reduce";
import { toggleCard } from "../resumeCard";
import { initialState, useHive } from "../store";
import { closeTerminal, openTerminal, terminal } from "../terminals";
import { transport } from "../transport";
import { MOCK_REPOS } from "../transport/mock";
import { NOTE_MOST } from "./ResumeStrip";

const [shop] = MOCK_REPOS;
const [, fixLogin] = shop.worktrees;

afterEach(() => {
  for (const tab of useHive.getState().tabs) closeTerminal(tab.id);
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

const TURN: ResumeTurn = {
  prompt: "fix the login\nand test it",
  answer: "Fixed.",
  files: { paths: ["a.ts", "b.ts"], total: 2 },
};

/** The app with the agent `s` in a terminal in fix-login (`worktree`), shown. */
async function shown(worktree: string | null = fixLogin.path) {
  spyOn(transport, "getResumeCard").mockResolvedValue();
  render(<App />);
  act(() => apply({ type: "projects", projects: [shop] }));
  const id = await act(() => openTerminal(fixLogin.path));
  await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
  const place = { project: shop.id, worktree, cwd: fixLogin.path };
  act(() => apply({ type: "agent_detected", channel: id, id: "s", ...place }));
  return { id, term: terminal(id) as Terminal };
}

/** The card folded, as an absence opens it, with `turn` read. */
const back = (turn: ResumeTurn | null = TURN) =>
  act(() => useHive.setState({ resumeCards: { s: { expanded: false, asked: false, turn } } }));
const answer = (turn: ResumeTurn) => act(() => apply({ type: "resume_card", id: "s", ...turn }));
const notes = (session: string | null, worktree: string | null = null) =>
  act(() =>
    apply({
      type: "notes",
      items: [
        ...(session ? [{ target: { kind: "session" as const, id: "s" }, text: session }] : []),
        ...(worktree
          ? [{ target: { kind: "worktree" as const, path: fixLogin.path }, text: worktree }]
          : []),
      ],
    }),
  );
const state = (state: AgentState) =>
  act(() =>
    apply({
      type: "agent_state",
      id: "s",
      state,
      activity: null,
      subagents: [],
      since_ms: 0,
    } as unknown as HostMessage),
  );

const strip = () => screen.queryByRole("region", { name: "Resume card" });
const toggle = () => within(strip() as HTMLElement).getAllByRole("button")[0] as HTMLButtonElement;
const field = () =>
  screen.getByRole("textbox", { name: "Note on this session" }) as HTMLInputElement;
const line = () => (document.querySelector(".resume-line") as HTMLElement).textContent;
const parts = () =>
  [...document.querySelectorAll(".resume-details dl > div")].map((d) => [
    d.querySelector("dt")?.textContent,
    d.querySelector("dd")?.textContent,
  ]);

test("folded, it is one line over the pane that leaves the terminal its keyboard", async () => {
  const { term } = await shown();
  act(() => term.focus());
  const focused = document.activeElement;
  back(null);
  // Nothing read yet, nothing to say.
  expect(strip()).toBeNull();
  answer(TURN);
  expect((strip() as HTMLElement).parentElement).toBe(term.element?.parentElement as HTMLElement);
  expect(line()).toBe("You asked: fix the login\nand test it");
  expect(toggle().getAttribute("aria-expanded")).toBe("false");
  expect(document.activeElement).toBe(focused);
  notes(null, "for the demo");
  expect(line()).toStartWith("Note: for the demoYou asked:");
  // The session's own note comes first.
  notes("test the login", "for the demo");
  expect(line()).toStartWith("Note: test the loginYou asked:");
  notes(null);
  answer({ ...TURN, prompt: null });
  expect(line()).toBe("It answered: Fixed.");
  expect(document.activeElement).toBe(focused);
});

test("opened by itself, it never shows with nothing to say", async () => {
  await shown();
  back({ prompt: null, answer: null, files: null });
  expect(strip()).toBeNull();
  answer({ prompt: null, answer: null, files: { paths: [], total: 0 } });
  expect(strip()).toBeNull();
  notes("x");
  expect(line()).toBe("Note: x");
  notes(null);
  answer({ prompt: null, answer: null, files: { paths: ["a"], total: 1 } });
  expect(line()).toBe("Files of the last turn: 1");
});

test("unfolded, it shows the whole turn and the notes", async () => {
  await shown();
  notes("test the login", "for the demo");
  back();
  act(() => fireEvent.click(toggle()));
  expect(toggle().getAttribute("aria-expanded")).toBe("true");
  expect(document.getElementById(toggle().getAttribute("aria-controls") as string)).toBeTruthy();
  expect(parts()).toEqual([
    ["You asked", "fix the login\nand test it"],
    ["It answered", "Fixed."],
    ["Files of the last turn (2)", "a.tsb.ts"],
    ["Note on the worktree", "for the demo"],
  ]);
  expect(field().value).toBe("test the login");
  // Of many files, the first 50, whatever a remote sends.
  const paths = Array.from({ length: 60 }, (_, i) => `f${i}`);
  answer({ prompt: null, answer: null, files: { paths, total: 73 } });
  const items = [...document.querySelectorAll(".resume-details li")].map((li) => li.textContent);
  expect(items).toHaveLength(51);
  expect(items[49]).toBe("f49");
  expect(items[50]).toBe("and 23 more");
  act(() => fireEvent.click(toggle()));
  expect(document.querySelector(".resume-details")).toBeNull();
});

test("Esc and its button close it and give the terminal the keyboard back", async () => {
  const { term } = await shown();
  back();
  act(() => toggle().focus());
  act(() => fireEvent.keyDown(toggle(), { key: "a" }));
  act(() => fireEvent.keyDown(toggle(), { key: "Escape", isComposing: true }));
  expect(strip()).not.toBeNull();
  act(() => fireEvent.keyDown(toggle(), { key: "Escape" }));
  expect(strip()).toBeNull();
  expect(document.activeElement).toBe(term.textarea as HTMLTextAreaElement);
  back();
  act(() => fireEvent.click(screen.getByRole("button", { name: "Close the resume card" })));
  expect(strip()).toBeNull();
  expect(useHive.getState().resumeCards).toEqual({});
  expect(document.activeElement).toBe(term.textarea as HTMLTextAreaElement);
});

test("typing or pasting in its terminal puts it away; other keys do not", async () => {
  const { term } = await shown();
  const typed = term.textarea as HTMLTextAreaElement;
  back();
  for (const key of ["Shift", "Control", "Alt", "Meta", "CapsLock", "Fn"]) {
    act(() => fireEvent.keyDown(typed, { key }));
  }
  act(() => fireEvent.keyDown(typed, { key: "c", metaKey: true }));
  // An app shortcut: the palette's.
  act(() => fireEvent.keyDown(typed, { key: "P", ctrlKey: true, shiftKey: true }));
  expect(strip()).not.toBeNull();
  act(() => useHive.setState({ modal: null }));
  // Keys and pastes in the strip are its own.
  act(() => fireEvent.click(toggle()));
  act(() => fireEvent.keyDown(field(), { key: "x" }));
  act(() => fireEvent.paste(field()));
  expect(strip()).not.toBeNull();
  act(() => fireEvent.keyDown(typed, { key: "x" }));
  expect(strip()).toBeNull();
  back();
  act(() => fireEvent.paste(typed));
  expect(strip()).toBeNull();
});

test("the agent's dialog closes it at once, unless a note is being typed", async () => {
  await shown();
  back();
  state("waiting_permission");
  expect(strip()).toBeNull();
  expect(useHive.getState().resumeCards).toEqual({});
  // The keyboard elsewhere in it does not keep it.
  state("working");
  back();
  act(() => fireEvent.click(toggle()));
  act(() => toggle().focus());
  state("waiting_plan");
  expect(strip()).toBeNull();
  // A note being typed never lands in the dialog; leaving its field lets the dialog show.
  for (const leave of [() => toggle().focus(), () => field().blur()]) {
    state("working");
    back();
    act(() => fireEvent.click(toggle()));
    act(() => field().focus());
    state("waiting_answer");
    expect(document.activeElement).toBe(field());
    act(leave);
    expect(strip()).toBeNull();
    expect(useHive.getState().resumeCards).toEqual({});
  }
});

test("a click on its buttons takes the keyboard from nothing; folding away what has it moves it to the line", async () => {
  const { term } = await shown();
  act(() => term.focus());
  back();
  const close = () => screen.getByRole("button", { name: "Close the resume card" });
  // Not prevented, WebKit would leave the keyboard nowhere.
  expect(fireEvent.mouseDown(toggle())).toBe(false);
  expect(fireEvent.mouseDown(close())).toBe(false);
  act(() => fireEvent.click(toggle()));
  expect(document.activeElement).toBe(term.textarea as HTMLTextAreaElement);
  // Esc is the strip's only while the keyboard is in it.
  expect(close().title).toBe("Close");
  act(() => field().focus());
  expect(close().title).toBe("Close (Esc)");
  act(() => fireEvent.click(toggle()));
  expect(toggle().getAttribute("aria-expanded")).toBe("false");
  expect(document.activeElement).toBe(toggle());
  act(() => toggle().blur());
  expect(close().title).toBe("Close");
  // A click on its text leaves the keyboard in it, for Esc.
  act(() => (strip() as HTMLElement).focus());
  act(() => fireEvent.keyDown(strip() as HTMLElement, { key: "Escape" }));
  expect(strip()).toBeNull();
});

test("while the turn cannot be read (its host's link is down) the notes show", async () => {
  await shown();
  back(null);
  notes("test the login");
  expect(line()).toBe("Note: test the login");
  act(() => fireEvent.click(toggle()));
  expect(parts()).toEqual([]);
  expect(field().value).toBe("test the login");
  answer(TURN);
  expect(line()).toStartWith("Note: test the loginYou asked:");
});

test("the search bar of the same terminal hides it", async () => {
  const { id } = await shown();
  back();
  act(() => useHive.setState({ terminalSearch: id }));
  expect(strip()).toBeNull();
  act(() => useHive.setState({ terminalSearch: null }));
  expect(strip()).not.toBeNull();
});

test("a note is saved on Enter and when the field is left, when it changed", async () => {
  const set = spyOn(transport, "setNote").mockResolvedValue();
  await shown();
  notes("old");
  back();
  act(() => fireEvent.click(toggle()));
  expect(field().maxLength).toBe(NOTE_MOST);
  act(() => field().focus());
  act(() => fireEvent.keyDown(field(), { key: "Enter" }));
  act(() => field().blur());
  expect(set).not.toHaveBeenCalled();
  const type = (value: string) => act(() => fireEvent.change(field(), { target: { value } }));
  type("test the login ");
  act(() => fireEvent.keyDown(field(), { key: "Enter", isComposing: true }));
  act(() => fireEvent.keyDown(field(), { key: "a" }));
  expect(set).not.toHaveBeenCalled();
  act(() => fireEvent.keyDown(field(), { key: "Enter" }));
  const target = { kind: "session", id: "s" } as const;
  expect(set.mock.calls).toEqual([[target, "test the login ", null]]);
  // Saved: what the service kept shows.
  notes("test the login");
  expect(field().value).toBe("test the login");
  type("");
  act(() => field().focus());
  act(() => field().blur());
  expect(set.mock.calls.at(-1)).toEqual([target, "", null]);
});

test("a note being typed is saved, once, when Esc closes the card", async () => {
  const set = spyOn(transport, "setNote").mockResolvedValue();
  await shown();
  back();
  act(() => fireEvent.click(toggle()));
  act(() => field().focus());
  act(() => fireEvent.change(field(), { target: { value: "ask Ana" } }));
  act(() => fireEvent.keyDown(field(), { key: "Escape" }));
  expect(strip()).toBeNull();
  expect(set.mock.calls).toEqual([[{ kind: "session", id: "s" }, "ask Ana", null]]);
});

test("a note being typed is saved whatever takes the card away, never dropped for an older one", async () => {
  const set = spyOn(transport, "setNote").mockResolvedValue();
  const type = (value: string) => act(() => fireEvent.change(field(), { target: { value } }));
  const texts = () => set.mock.calls.map(([, text]) => text);
  const { id } = await shown();
  back();
  act(() => fireEvent.click(toggle()));
  // The search, without a blur.
  type("one");
  act(() => useHive.setState({ terminalSearch: id }));
  expect(texts()).toEqual(["one"]);
  act(() => useHive.setState({ terminalSearch: null }));
  notes("one");
  // Folded; another tab; the agent ended.
  type("two");
  act(() => fireEvent.click(toggle()));
  expect(texts()).toEqual(["one", "two"]);
  notes("two");
  act(() => fireEvent.click(toggle()));
  type("three");
  act(() => useHive.setState({ activeTab: null }));
  expect(texts()).toEqual(["one", "two", "three"]);
  act(() => useHive.setState({ activeTab: id }));
  notes("three");
  // Sent with Enter, then typed on: the answer to the first is older than what is typed.
  type("four");
  act(() => fireEvent.keyDown(field(), { key: "Enter" }));
  type("four and five");
  notes("four");
  expect(field().value).toBe("four and five");
  // Nor does another app's note replace it.
  notes("elsewhere");
  expect(field().value).toBe("four and five");
  act(() => apply({ type: "agent_removed", channel: id, id: "s" }));
  expect(strip()).toBeNull();
  expect(texts()).toEqual(["one", "two", "three", "four", "four and five"]);
});

test("what was sent, or never typed, is not sent again as the card goes", async () => {
  const set = spyOn(transport, "setNote").mockResolvedValue();
  await shown();
  back();
  act(() => fireEvent.click(toggle()));
  act(() => fireEvent.change(field(), { target: { value: "once" } }));
  act(() => fireEvent.keyDown(field(), { key: "Enter" }));
  act(() => useHive.setState({ resumeCards: {} }));
  expect(set).toHaveBeenCalledTimes(1);
  back();
  act(() => fireEvent.click(toggle()));
  act(() => useHive.setState({ resumeCards: {} }));
  expect(set).toHaveBeenCalledTimes(1);
});

test("a session outside the followed projects takes no note", async () => {
  await shown(null);
  back();
  act(() => fireEvent.click(toggle()));
  expect(screen.queryByRole("textbox", { name: "Note on this session" })).toBeNull();
});

test("asked for, the whole card shows with the keyboard in it, whatever it says", async () => {
  await shown();
  act(() => void toggleCard());
  expect(line()).toBe("Reading the session…");
  expect(document.activeElement).toBe(toggle());
  answer({ prompt: null, answer: null, files: null });
  expect(line()).toBe("Nothing to resume yet");
  expect(document.activeElement).toBe(toggle());
  expect(toggle().getAttribute("aria-expanded")).toBe("true");
});

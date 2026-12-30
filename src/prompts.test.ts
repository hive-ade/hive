import { afterEach, beforeEach, expect, type Mock, spyOn, test } from "bun:test";
import { onMessage } from "./connect";
import { followJumps, goBack } from "./jumps";
import {
  closePrompt,
  PROMPT_LIMIT,
  promptText,
  promptTyped,
  SEND_MS,
  sendAll,
  sendNow,
  showPrompt,
} from "./prompts";
import type { HostMessage } from "./protocol";
import { closeActiveTab } from "./shortcuts";
import { type HiveState, initialState, select, terminalShown, useHive } from "./store";
import { placePrompts, promptKey, shownPane, shownPrompt } from "./tabs";
import { transport } from "./transport";
import { MOCK_REPOS } from "./transport/mock";
import { toText } from "./viewer/buffer";

// 38.11: Claude's prompts open in Hive, as the store and the service see them.

const [shop] = MOCK_REPOS;
const main = shop.worktrees[0].path;
const login = shop.worktrees[1].path;

const s = () => useHive.getState();
const set = (patch: Partial<HiveState>) => useHive.setState(patch);
const tell = (m: HostMessage) => onMessage(m);
const open = (content = "first", prompt = "1", channel = 7) =>
  tell({ type: "prompt_opened", channel, prompt, content });
const one = { prompt: "1", host: null };
const text = (i = 0) => promptText(s().prompts[i] as HiveState["prompts"][number]);
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

let typed: Mock<typeof transport.setPrompt>;
let closed: Mock<typeof transport.closePrompt>;

beforeEach(() => {
  typed = spyOn(transport, "setPrompt").mockResolvedValue();
  closed = spyOn(transport, "closePrompt").mockResolvedValue();
  tell({ type: "projects", projects: [shop] });
  set({
    tabs: [
      { id: 7, cwd: login },
      { id: 8, cwd: main },
    ],
    selection: login,
    activeTab: 7,
  });
  tell({ type: "terminal_opened", channel: 7, worktree: login, account: "Default" });
  tell({ type: "terminal_opened", channel: 8, worktree: main, account: "Default" });
});

afterEach(() => {
  sendAll();
  typed.mockRestore();
  closed.mockRestore();
  useHive.setState(initialState, true);
});

test("a prompt shows over the terminal it was asked in, and that terminal again once closed", () => {
  open();
  expect(shownPrompt(s())).toMatchObject({ ...one, terminal: 7, worktree: login });
  expect(shownPane(s())).toBe(promptKey(one));
  expect(terminalShown(s())).toBe(false);
  // ⌘W closes the prompt, not the terminal.
  closeActiveTab();
  expect(closed.mock.calls).toEqual([["1", "first", null]]);
  // Its tab stays until the service says it is saved.
  expect(s().prompts).toHaveLength(1);
  tell({ type: "prompt_closed", prompt: "1" });
  expect(s().prompts).toEqual([]);
  expect(shownPane(s())).toBe(7);
  expect(s().tabs).toHaveLength(2);
  // Said to every app: one without it changes nothing.
  const before = s();
  tell({ type: "prompt_closed", prompt: "1" });
  expect(s().tabs).toBe(before.tabs);
});

test("a prompt of a terminal not shown waits in its worktree's bar, and closes there", () => {
  open("other", "2", 8);
  expect(shownPane(s())).toBe(7);
  expect(placePrompts(s())).toEqual([]);
  tell({ type: "prompt_closed", prompt: "2" });
  expect(shownPane(s())).toBe(7);
  open("other", "2", 8);
  select(main);
  expect(placePrompts(s())).toHaveLength(1);
  showPrompt({ prompt: "2", host: null });
  expect(shownPrompt(s())?.prompt).toBe("2");
  // In another worktree the bar's own tab shows.
  select(login);
  expect(shownPrompt(s())).toBeNull();
});

test("what is typed is sent once the keys rest, or at once when asked", async () => {
  open();
  promptTyped(one, toText("a"));
  promptTyped(one, toText("ab"));
  expect(typed).not.toHaveBeenCalled();
  await wait(SEND_MS + 50);
  expect(typed.mock.calls).toEqual([["1", "ab", null]]);
  // Nothing new: nothing sent.
  sendNow(one);
  expect(typed).toHaveBeenCalledTimes(1);
  promptTyped(one, toText("abc"));
  window.dispatchEvent(new Event("pagehide"));
  expect(typed.mock.calls.at(-1)).toEqual(["1", "abc", null]);
  // Closed with a send still to come: the close alone carries the text.
  promptTyped(one, toText("abcd"));
  closePrompt(one);
  expect(closed.mock.calls).toEqual([["1", "abcd", null]]);
  await wait(SEND_MS + 50);
  expect(typed).toHaveBeenCalledTimes(2);
});

test("changes given up are the service's to undo", () => {
  open();
  promptTyped(one, toText("typed"));
  closePrompt(one, true);
  expect(closed.mock.calls).toEqual([["1", null, null]]);
});

test("a prompt Claude no longer waits for keeps its text until closed", () => {
  open();
  promptTyped(one, toText("typed"));
  tell({ type: "prompt_ended", prompt: "1" });
  expect(s().prompts[0]?.ended).toBe(true);
  sendAll();
  expect(typed).not.toHaveBeenCalled();
  // Its terminal's tab closed: it stays in the worktree it was in.
  set({ tabs: s().tabs.filter((t) => t.id !== 7), activeTab: null });
  expect(shownPrompt(s())?.prompt).toBe("1");
  expect(text()).toBe("typed");
  closePrompt(one);
  expect(closed).not.toHaveBeenCalled();
  expect(s()).toMatchObject({ prompts: [], openView: null, activeTab: null });
  closePrompt(one);
  expect(closed).not.toHaveBeenCalled();
});

test("one not saved says why, until it is typed in again", () => {
  open();
  tell({ type: "prompt_failed", prompt: "1", message: "Cannot save the prompt: no" });
  expect(s().prompts[0]?.error).toBe("Cannot save the prompt: no");
  promptTyped(one, toText("typed"));
  expect(s().prompts[0]?.error).toBeNull();
});

test("one too long is not sent nor closed, but can be given up", () => {
  open();
  promptTyped(one, toText("x".repeat(PROMPT_LIMIT + 1)));
  sendNow(one);
  expect(typed).not.toHaveBeenCalled();
  expect(s().prompts[0]?.error).toContain("over 512 KiB");
  closePrompt(one);
  expect(closed).not.toHaveBeenCalled();
  closePrompt(one, true);
  expect(closed).toHaveBeenCalledTimes(1);
});

test("a lost service leaves the text here, and takes it again once it is back", async () => {
  open();
  typed.mockRejectedValue("not connected");
  promptTyped(one, toText("typed"));
  sendNow(one);
  await wait(0);
  expect(s().prompts[0]?.ended).toBe(true);
  typed.mockResolvedValue();
  // The service has what came before the link dropped.
  open("first");
  expect(s().prompts).toHaveLength(1);
  expect(s().prompts[0]?.ended).toBe(false);
  expect(text()).toBe("typed");
  sendAll();
  expect(typed.mock.calls.at(-1)).toEqual(["1", "typed", null]);
  // The same text: nothing to send.
  typed.mockClear();
  open("typed");
  sendAll();
  expect(typed).not.toHaveBeenCalled();
  closed.mockRejectedValue("not connected");
  closePrompt(one);
  await wait(0);
  expect(s().prompts[0]?.ended).toBe(true);
});

test("two prompts are apart, and so are two hosts' of the same id", () => {
  open("a", "1");
  open("b", "2");
  tell({ type: "prompt_opened", channel: 7, prompt: "1", content: "r", host: "gpu" });
  expect(s().prompts.map(promptText)).toEqual(["a", "b", "r"]);
  promptTyped(one, toText("aa"));
  expect(s().prompts.map(promptText)).toEqual(["aa", "b", "r"]);
  closePrompt({ prompt: "1", host: "gpu" });
  expect(closed.mock.calls).toEqual([["1", "r", "gpu"]]);
  tell({ type: "prompt_closed", prompt: "1", host: "gpu" });
  expect(s().prompts.map(promptText)).toEqual(["aa", "b"]);
  // A host removed goes with its prompts.
  tell({ type: "prompt_opened", channel: 9, prompt: "3", content: "r", host: "gpu" });
  expect(s().prompts.at(-1)).toMatchObject({ host: "gpu", worktree: "" });
  tell({ type: "host_link", host: "gpu", state: "removed" });
  expect(s().prompts.map(promptText)).toEqual(["aa", "b"]);
});

test("past the most kept, the oldest nobody waits for goes", () => {
  for (let i = 0; i < 32; i++) open(`${i}`, `${i}`);
  tell({ type: "prompt_ended", prompt: "4" });
  open("last", "last");
  expect(s().prompts).toHaveLength(32);
  expect(s().prompts.some((p) => p.prompt === "4")).toBe(false);
  // Never one that is waited for.
  open("more", "more");
  expect(s().prompts).toHaveLength(33);
});

test("going back from a jump shows the prompt again", () => {
  open();
  const pane = shownPane(s()) as string;
  const from = {
    host: null,
    space: null,
    selection: login,
    place: login,
    project: shop.id,
    pane,
    focus: null,
  };
  set({ jumps: { from, visited: {} } as HiveState["jumps"], selection: main, openView: null });
  followJumps(s(), s());
  goBack();
  expect(shownPane(s())).toBe(pane);
});

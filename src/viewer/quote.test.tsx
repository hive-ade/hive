import { afterEach, beforeAll, expect, jest, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent } from "@testing-library/react";
import { notice } from "../../test/notice";
import { detachAfterAll } from "../../test/transport";
import { apply } from "../reduce";
import { initialState, useHive } from "../store";
import { closeTerminal, mountTerminals, openTerminal, terminal } from "../terminals";
import { transport } from "../transport";
import { type Quote, quoteAnswered, quoteShown, quoteText, sendQuote } from "./quote";

detachAfterAll();

beforeAll(async () => {
  await transport.connect(apply);
  await new Promise((resolve) => setTimeout(resolve, 0));
});

afterEach(() => {
  for (const tab of useHive.getState().tabs) closeTerminal(tab.id);
  cleanup();
  useHive.setState(initialState, true);
});

const wt = "/home/u/shop";
const run = { workflow: "CI", run: 1, branch: "b", event: "push", url: "" };
const quote: Quote = { kind: "job_log", job: "test", ...run, log: "x" };
const agent = (id: string, terminal: number) => ({
  id,
  terminal,
  project: wt,
  worktree: wt,
  cwd: wt,
});
const parsed = (id: number, data: string) =>
  new Promise<void>((resolve) => terminal(id)?.write(data, resolve));

/** Two agents of the worktree in terminals shown, the first active. */
async function agents() {
  const host = document.body.appendChild(document.createElement("div"));
  const unmount = mountTerminals(host);
  const one = await act(() => openTerminal(wt));
  const two = await act(() => openTerminal(wt));
  await act(() => new Promise((resolve) => setTimeout(resolve, 10)));
  useHive.setState({ agents: { a: agent("a", one), b: agent("b", two) }, activeTab: one });
  const done = () => {
    unmount();
    host.remove();
  };
  return { one, two, done };
}

test("the service's text is pasted into the agent picked, once, without Enter", async () => {
  const ask = spyOn(transport, "quoteForAgent").mockResolvedValue();
  const { two, done } = await agents();
  await parsed(two, "\x1b[?2004h");
  const write = spyOn(transport, "writeTerminal");
  let pasted = 0;
  sendQuote(wt, quote, two);
  sendQuote(wt, quote, two, () => pasted++);
  const [[first], [id, sent, to]] = ask.mock.calls as [[number], [number, Quote, number]];
  expect([sent, to]).toEqual([quote, two]);
  const answer = { type: "quoted", id, paste: "> x\n> y\n", error: null } as const;
  // A held Enter's repeats ask nothing more.
  fireEvent.keyDown(document.body, { key: "Enter", repeat: true });
  sendQuote(wt, quote, two);
  fireEvent.keyUp(document.body, { key: "Enter" });
  expect(ask.mock.calls).toHaveLength(2);
  // Of the click before the last, or from a host that was not asked: nothing.
  quoteAnswered({ ...answer, id: first });
  quoteAnswered({ ...answer, host: "gpu-box" });
  expect(write).not.toHaveBeenCalled();
  quoteAnswered(answer);
  quoteAnswered(answer);
  expect(write.mock.calls).toEqual([[two, "\x1b[200~> x\r> y\r\x1b[201~"]]);
  expect(pasted).toBe(1);
  expect(useHive.getState().activeTab).toBe(two);
  expect(document.activeElement).toBe(terminal(two)?.textarea as Element);
  expect(notice()).toBeNull();
  write.mockRestore();
  ask.mockRestore();
  done();
});

test("a text can be shown before it is sent, and is then pasted nowhere (38.14)", async () => {
  const ask = spyOn(transport, "showQuote").mockResolvedValue();
  const write = spyOn(transport, "writeTerminal");
  const shown: string[] = [];
  const answer = (text: string, host?: string) =>
    quoteShown({ type: "quote_shown", id: ask.mock.lastCall?.[0] ?? 0, text, host });
  quoteText(quote, (text) => shown.push(text));
  answer("of another host", "gpu-box");
  answer("> x\n");
  answer("again");
  expect(shown).toEqual(["> x\n"]);
  // No longer wanted, or not sent.
  quoteText(quote, (text) => shown.push(text))();
  answer("late");
  ask.mockRejectedValueOnce("not connected");
  const first = quoteText(quote, (text) => shown.push(text));
  quoteText(quote, (text) => shown.push(text));
  first();
  answer("newer");
  expect(shown).toEqual(["> x\n", "newer"]);
  await Promise.resolve();
  expect(write).not.toHaveBeenCalled();
  write.mockRestore();
  ask.mockRestore();
});

test("a text that cannot be pasted safely says why", async () => {
  const ask = spyOn(transport, "quoteForAgent").mockResolvedValue();
  const { one, two, done } = await agents();
  const write = spyOn(transport, "writeTerminal");
  const answered = (between = () => {}) => {
    sendQuote(wt, quote, one);
    between();
    quoteAnswered({ type: "quoted", id: ask.mock.lastCall?.[0] ?? 0, paste: "> x\n", error: null });
    return useHive.getState().notices.at(-1)?.text;
  };
  // Its program takes no bracketed paste: a line would be an Enter.
  expect(answered()).toBe(
    "Cannot paste into the agent: Hive has not seen the program in its terminal ask for pasted text, so that program could run each line on its own",
  );
  // Outside text of one line too: only the user's own words are let through (38.15).
  sendQuote(wt, quote, one);
  const line = ask.mock.lastCall?.[0] ?? 0;
  quoteAnswered({ type: "quoted", id: line, paste: "> x", error: null });
  expect(useHive.getState().notices.at(-1)?.text).toContain("Hive has not seen the program");
  // Another host is shown by now: its agents were not the ones asked for, same folder or not.
  sendQuote(wt, quote, one);
  const asked = {
    type: "quoted",
    id: ask.mock.lastCall?.[0] ?? 0,
    paste: "> x\n",
    error: null,
  } as const;
  useHive.setState({ host: "gpu-box" });
  quoteAnswered(asked);
  expect(useHive.getState().notices.at(-1)?.text).toBe(
    "Cannot paste into the agent: another host is shown now",
  );
  useHive.setState({ host: null });
  // No `claude` runs in it any more, which the service saw: its shell would run the text, though
  // the terminal still takes bracketed pastes and shows the agent.
  await parsed(one, "\x1b[?2004h");
  sendQuote(wt, quote, one);
  const id = ask.mock.lastCall?.[0] ?? 0;
  quoteAnswered({ type: "quoted", id, paste: "", error: "Claude Code is not running" });
  expect(useHive.getState().notices.at(-1)?.text).toBe(
    "Cannot paste into the agent: Claude Code is not running",
  );
  // The agent ended meanwhile.
  const ends = () => useHive.setState({ agents: { b: agent("b", two) } });
  expect(answered(ends)).toBe("Cannot paste into the agent: That agent has ended");
  // Before the click: nothing is asked, and it says so at once.
  const before = ask.mock.calls.length;
  useHive.setState({ notices: [] });
  sendQuote(wt, quote, one);
  expect(notice()).toBe("Cannot paste into the agent: That agent has ended");
  expect(ask.mock.calls).toHaveLength(before);
  expect(write.mock.calls).toEqual([]);
  write.mockRestore();
  ask.mockRestore();
  done();
});

test("a click never ends in silence, and says why once", async () => {
  const ask = spyOn(transport, "quoteForAgent").mockResolvedValue();
  const { one, done } = await agents();
  await parsed(one, "\x1b[?2004h");
  const write = spyOn(transport, "writeTerminal");
  const texts = () => useHive.getState().notices.map((n) => n.text);
  const LATE = "Cannot paste into the agent: the service took too long to answer";
  jest.useFakeTimers();
  try {
    // A second click takes the first one's place: one wait, from it.
    sendQuote(wt, quote, one);
    jest.advanceTimersByTime(4000);
    sendQuote(wt, quote, one);
    jest.advanceTimersByTime(4999);
    expect(texts()).toEqual([]);
    jest.advanceTimersByTime(1);
    expect(texts()).toEqual([LATE]);
    // Its answer, too late: the user is on something else by now.
    quoteAnswered({ type: "quoted", id: ask.mock.lastCall?.[0] ?? 0, paste: "> x\n", error: null });
    expect(write.mock.calls).toEqual([]);
    // Answered in time: nothing more is said.
    sendQuote(wt, quote, one);
    quoteAnswered({ type: "quoted", id: ask.mock.lastCall?.[0] ?? 0, paste: "> x\n", error: null });
    jest.advanceTimersByTime(5000);
    expect(write.mock.calls).toHaveLength(1);
    expect(texts()).toEqual([LATE]);
    // Not sent at all: the transport said so, and the wait ends with it.
    ask.mockRejectedValueOnce("not connected");
    sendQuote(wt, quote);
    await Promise.resolve();
    await Promise.resolve();
    jest.advanceTimersByTime(5000);
    expect(texts()).toEqual([LATE]);
  } finally {
    jest.useRealTimers();
  }
  write.mockRestore();
  ask.mockRestore();
  done();
});

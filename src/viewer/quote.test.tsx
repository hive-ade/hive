import { afterEach, beforeAll, expect, spyOn, test } from "bun:test";
import { act, cleanup } from "@testing-library/react";
import { notice } from "../../test/notice";
import { detachAfterAll } from "../../test/transport";
import { apply } from "../reduce";
import { initialState, useHive } from "../store";
import { closeTerminal, mountTerminals, openTerminal, terminal } from "../terminals";
import { transport } from "../transport";
import { type Quote, quoteAnswered, quoteText, sendQuote } from "./quote";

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
const quote: Quote = { kind: "job_log", job: "test", workflow: "CI", run: 1, url: "", log: "x" };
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
  const [[first], [id, sent]] = ask.mock.calls as [[number], [number, Quote]];
  expect(sent).toEqual(quote);
  const answer = { type: "quoted", id, paste: "> x\n> y\n" } as const;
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
  const ask = spyOn(transport, "quoteForAgent").mockResolvedValue();
  const write = spyOn(transport, "writeTerminal");
  const shown: string[] = [];
  const answer = (paste: string, host?: string) =>
    quoteAnswered({ type: "quoted", id: ask.mock.lastCall?.[0] ?? 0, paste, host });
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
    quoteAnswered({ type: "quoted", id: ask.mock.lastCall?.[0] ?? 0, paste: "> x\n" });
    return useHive.getState().notices.at(-1)?.text;
  };
  // Its program takes no bracketed paste: a line would be an Enter.
  expect(answered()).toBe(
    "Cannot send to the agent: its terminal is not at a prompt that takes pasted text",
  );
  // Too late: the user is on something else by now.
  const now = spyOn(performance, "now");
  const at = performance.now();
  now.mockReturnValueOnce(at).mockReturnValue(at + 5001);
  expect(answered()).toBe("Cannot send to the agent: the service took too long to answer");
  now.mockRestore();
  // Another host is shown by now: its agents were not the ones asked for, same folder or not.
  sendQuote(wt, quote, one);
  const asked = { type: "quoted", id: ask.mock.lastCall?.[0] ?? 0, paste: "> x\n" } as const;
  useHive.setState({ host: "gpu-box" });
  quoteAnswered(asked);
  expect(useHive.getState().notices.at(-1)?.text).toBe(
    "Cannot send to the agent: another host is shown now",
  );
  useHive.setState({ host: null });
  // The agent ended meanwhile.
  const ends = () => useHive.setState({ agents: { b: agent("b", two) } });
  expect(answered(ends)).toBe("Cannot send to the agent: That agent has ended");
  expect(write.mock.calls).toEqual([]);
  // Not sent at all (the transport says so): no unhandled failure here.
  ask.mockRejectedValueOnce("not connected");
  sendQuote(wt, quote);
  await Promise.resolve();
  write.mockRestore();
  ask.mockRestore();
  done();
});

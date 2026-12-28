import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { UsageHistory, UsageProject, UsageTokens } from "../protocol";
import { apply } from "../reduce";
import { initialState, useHive } from "../store";
import { transport } from "../transport";
import { dayOf, midnights, weekday } from "../usageDays";
import { UsageDialog } from "./UsageDialog";

const used = (input: number, output = 0, cache_read = 0, cache_written = 0): UsageTokens => ({
  input,
  output,
  cache_read,
  cache_written,
});

const shop: UsageProject = {
  id: "/shop",
  name: "shop",
  tokens: used(1000, 200_000, 3_000_000, 0),
  models: [
    { model: "claude-opus-5-5", tokens: used(1000, 200_000) },
    { model: null, tokens: used(7) },
  ],
  worktrees: [
    {
      path: "/shop",
      name: "main",
      removed: false,
      tokens: used(990),
      models: [{ model: "claude-opus-5-5", tokens: used(990) }],
    },
    {
      path: "/shop/.claude/worktrees/old",
      name: "old",
      removed: true,
      tokens: used(10),
      models: [],
    },
  ],
  others: { count: 1200, tokens: used(5) },
};

/** The answer for the last `count` days: 100 tokens in on the first, 7 out today. */
const answer = (count: number, more: Partial<UsageHistory> = {}): UsageHistory => {
  const days = midnights(count, new Date()).slice(0, -1);
  return {
    days: days.map((from_ms, i) => ({
      from_ms,
      tokens: i === 0 ? used(100) : i === count - 1 ? used(0, 7) : used(0),
    })),
    all_accounts: false,
    account: "Work",
    accounts: 1,
    projects: [shop],
    since_ms: 0,
    missing_ms: null,
    counting: null,
    error: null,
    ...more,
  };
};

const says = (usage: UsageHistory) => act(() => apply({ type: "usage_history", ...usage }));
let ask: ReturnType<typeof spyOn<typeof transport, "getUsageHistory">>;

beforeEach(() => {
  ask = spyOn(transport, "getUsageHistory").mockResolvedValue();
});
afterEach(() => {
  cleanup();
  ask.mockRestore();
  useHive.setState(initialState, true);
});

test("opened, it asks the last 30 days of the space's account and says it counts", () => {
  render(<UsageDialog />);
  expect(screen.getByRole("dialog", { name: "Usage history" })).toBeTruthy();
  expect(ask.mock.calls).toEqual([[midnights(30, new Date()), false]]);
  expect(screen.getByText("Counting…")).toBeTruthy();
  // Said by the same live region as its end.
  const status = screen.getByRole("status");
  expect(status.textContent).toBe("Counting…");
  // One account: no choice of it.
  says(answer(30));
  expect(screen.getByRole("status")).toBe(status);
  expect(status.textContent).toBe("Counted");
  expect(status.parentElement?.className).toBe("sr-only");
  expect(screen.queryByText("All accounts")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  expect(useHive.getState().modal).toBeNull();
});

test("the figures say what was used and choose what the bars draw, today's first", () => {
  render(<UsageDialog />);
  says(answer(30));
  const figures = within(screen.getByRole("group", { name: "Shown by day" }));
  const total = figures.getByRole("button", { name: /^Total/ });
  expect(total.getAttribute("aria-pressed")).toBe("true");
  expect(total.textContent).toBe("Total107107");
  const today = midnights(1, new Date())[0] ?? 0;
  const bars = screen.getByRole("slider", { name: "Total by day" });
  expect(bars.getAttribute("aria-valuetext")).toBe(`${weekday(today)}: 7 tokens`);
  expect(bars.children).toHaveLength(30);
  const heights = [...bars.querySelectorAll("i")].map((i) => i.style.height);
  expect([heights[0], heights[1], heights[29]]).toEqual(["100%", "0%", "7.000000000000001%"]);
  expect(bars.querySelectorAll("[data-none]")).toHaveLength(28);
  fireEvent.click(figures.getByRole("button", { name: /^Input/ }));
  const input = screen.getByRole("slider", { name: "Input by day" });
  expect(input.getAttribute("aria-valuetext")).toBe(`${weekday(today)}: 0 tokens`);
  expect(screen.getByText("Highest 100")).toBeTruthy();
  fireEvent.click(figures.getByRole("button", { name: /^Cache written/ }));
  expect(screen.getByText("Highest 0")).toBeTruthy();
});

test("what the numbers are of is said, and a day before anything was known is not one of none", () => {
  render(<UsageDialog />);
  const days = midnights(30, new Date());
  const scope = (whose: string, end: string) =>
    `${whose}, in every space, in the projects Hive follows: what the session logs still there ` +
    `at Hive's first count said, and all since. Claude Code deletes old logs${end}.`;
  says(answer(30));
  expect(screen.getByText(scope("Work account", ""))).toBeTruthy();
  const unknown = () => screen.getByRole("slider").querySelectorAll("[data-unknown]");
  expect(unknown()).toHaveLength(0);
  says(answer(30, { since_ms: (days[2] ?? 0) + 1 }));
  expect(
    screen.getByText(scope("Work account", ", so the hatched days are not known")),
  ).toBeTruthy();
  expect(unknown()).toHaveLength(2);
  const bars = screen.getByRole("slider");
  const text = () => bars.getAttribute("aria-valuetext");
  fireEvent.keyDown(bars, { key: "Home" });
  fireEvent.keyDown(bars, { key: "ArrowRight" });
  expect(text()).toBe(`${weekday(days[1] ?? 0)}: Not known`);
  fireEvent.keyDown(bars, { key: "ArrowRight" });
  expect(text()).toBe(`${weekday(days[2] ?? 0)}: 0 tokens`);
});

test("numbers that may be partial say until when", () => {
  render(<UsageDialog />);
  says(answer(30));
  expect(screen.queryByText(/partial/)).toBeNull();
  const days = midnights(30, new Date());
  const missing = (day: number) =>
    screen.getByText(`Some usage up to ${dayOf(day)} may be missing: these numbers are partial.`);
  says(answer(30, { missing_ms: days[3] ?? 0 }));
  expect(missing(days[3] ?? 0)).toBeTruthy();
  // A date no clock has is today's.
  says(answer(30, { missing_ms: 2 ** 63 }));
  expect(missing(days[29] ?? 0)).toBeTruthy();
});

test("an answer of other days, or to another opening, is not shown", () => {
  render(<UsageDialog />);
  const old = answer(30);
  const other = answer(30);
  other.days = other.days.map((d, i) => (i === 4 ? { ...d, from_ms: 2 ** 63 } : d));
  says(other);
  expect(screen.queryByRole("slider")).toBeNull();
  says(old);
  expect(screen.getByRole("slider")).toBeTruthy();
  cleanup();
  // Opened again, in another space maybe.
  render(<UsageDialog />);
  expect(screen.queryByRole("slider")).toBeNull();
  expect(screen.getByRole("status").textContent).toBe("Counting…");
  says(answer(30));
  expect(screen.getByRole("slider")).toBeTruthy();
});

test("the arrow keys and the pointer choose the day, within the range", () => {
  render(<UsageDialog />);
  says(answer(30));
  const bars = screen.getByRole("slider");
  const at = () => Number(bars.getAttribute("aria-valuenow"));
  const press = (key: string) => {
    const untouched = fireEvent.keyDown(bars, { key });
    return [at(), untouched];
  };
  expect(at()).toBe(29);
  expect(press("ArrowRight")).toEqual([29, false]);
  expect(press("ArrowLeft")).toEqual([28, false]);
  expect(press("ArrowDown")).toEqual([27, false]);
  expect(press("ArrowUp")).toEqual([28, false]);
  expect(press("Home")).toEqual([0, false]);
  expect(press("ArrowLeft")).toEqual([0, false]);
  expect(press("ArrowRight")).toEqual([1, false]);
  expect(press("a")).toEqual([1, true]);
  expect(press("End")).toEqual([29, false]);
  bars.getBoundingClientRect = () => ({ left: 100, width: 300 }) as DOMRect;
  fireEvent.pointerMove(bars, { clientX: 155 });
  expect(at()).toBe(5);
  expect(bars.children[5]?.getAttribute("data-chosen")).toBe("true");
  fireEvent.pointerDown(bars, { clientX: 400 });
  expect(at()).toBe(29);
  fireEvent.pointerMove(bars, { clientX: 90 });
  expect(at()).toBe(0);
});

test("another range is asked and shown once it is answered, from today again", () => {
  render(<UsageDialog />);
  says(answer(30));
  fireEvent.keyDown(screen.getByRole("slider"), { key: "Home" });
  fireEvent.click(screen.getByRole("button", { name: "7 days" }));
  expect(ask.mock.calls.at(-1)).toEqual([midnights(7, new Date()), false]);
  // The answer to the other question is not this one's.
  expect(screen.queryByRole("slider")).toBeNull();
  expect(screen.getByText("Counting…")).toBeTruthy();
  says(answer(7));
  expect(screen.getByRole("slider").getAttribute("aria-valuenow")).toBe("6");
});

test("with more accounts, all of them can be shown", () => {
  render(<UsageDialog />);
  says(answer(30, { accounts: 2 }));
  const accounts = within(screen.getByRole("group", { name: "Claude account" }));
  const work = accounts.getByRole("button", { name: "Work" });
  expect(work.getAttribute("aria-pressed")).toBe("true");
  fireEvent.click(accounts.getByRole("button", { name: "All accounts" }));
  expect(ask.mock.calls.at(-1)?.[1]).toBe(true);
  expect(screen.queryByRole("table")).toBeNull();
  says(answer(30, { accounts: 2, all_accounts: true }));
  expect(screen.getByText(/^All accounts, in every space, /)).toBeTruthy();
  expect(screen.getByRole("table")).toBeTruthy();
  fireEvent.click(accounts.getByRole("button", { name: "Work" }));
  expect(ask.mock.calls.at(-1)?.[1]).toBe(false);
});

test("a project unfolds to its models and worktrees, the removed ones said", () => {
  render(<UsageDialog />);
  says(answer(30));
  const table = screen.getByRole("table");
  const rows = () =>
    [...table.querySelectorAll("tbody tr")].map((row) =>
      [...row.querySelectorAll("th, td")].map((cell) => cell.textContent),
    );
  const cell = (short: string, whole: string) => `${short}${whole}`;
  const closed = [
    "shop",
    cell("3.2M", "3,201,000"),
    cell("1k", "1,000"),
    cell("200k", "200,000"),
    cell("3.0M", "3,000,000"),
    cell("0", "0"),
  ];
  expect(rows()).toEqual([closed]);
  expect(table.querySelector("td > span")?.getAttribute("title")).toBe("3,201,000");
  const project = screen.getByRole("button", { name: "shop" });
  expect(project.getAttribute("aria-expanded")).toBe("false");
  fireEvent.click(project);
  expect(project.getAttribute("aria-expanded")).toBe("true");
  const only = (n: string) => [cell(n, n), cell(n, n), "00", "00", "00"];
  expect(rows()).toEqual([
    closed,
    ["claude-opus-5-5 201k201,000other models 77"],
    ["main", ...only("990")],
    ["claude-opus-5-5 990990"],
    ["oldremoved", ...only("10")],
    [""],
    ["1,200 more worktrees", ...only("5")],
  ]);
  expect(screen.getByText("old").getAttribute("title")).toBe("/shop/.claude/worktrees/old");
  fireEvent.click(project);
  expect(rows()).toEqual([closed]);
});

test("while logs are counted it says how far, and nothing found yet is not 'none'", () => {
  render(<UsageDialog />);
  const counting = { done: 40, total: 100 };
  says(answer(30, { counting, projects: [] }));
  const bar = screen.getByRole("progressbar", { name: /^Counting the session logs/ });
  expect([bar.getAttribute("value"), bar.getAttribute("max")]).toEqual(["40", "100"]);
  expect(screen.queryByText(/^No tokens/)).toBeNull();
  says(answer(30, { counting }));
  expect(screen.getByRole("table")).toBeTruthy();
  says(answer(30, { projects: [] }));
  expect(screen.queryByRole("progressbar")).toBeNull();
  const none = "No tokens in the last 30 days in the projects Hive follows";
  expect(screen.getByText(`${none}.`)).toBeTruthy();
  says(answer(30, { projects: [], accounts: 2 }));
  expect(screen.getByText(`${none} as Work.`)).toBeTruthy();
});

test("why logs were not counted, or the question not asked, is said", async () => {
  render(<UsageDialog />);
  says(answer(30, { error: "Cannot read /x: denied" }));
  expect(screen.getByRole("alert").textContent).toBe("Cannot read /x: denied");
  expect(screen.getByRole("table")).toBeTruthy();
  ask.mockRejectedValue("not connected");
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "90 days" })));
  expect(screen.getByRole("alert").textContent).toBe("not connected");
  expect(screen.queryByText("Counting…")).toBeNull();
  ask.mockResolvedValue();
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "7 days" })));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a question left behind says nothing, whichever way it ends", async () => {
  const { promise, reject } = Promise.withResolvers<void>();
  const first = Promise.withResolvers<void>();
  ask.mockReturnValueOnce(first.promise);
  render(<UsageDialog />);
  ask.mockReturnValueOnce(promise);
  fireEvent.click(screen.getByRole("button", { name: "7 days" }));
  ask.mockRejectedValueOnce("not connected");
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "90 days" })));
  await act(async () => {
    first.resolve();
    reject("late");
  });
  expect(screen.getByRole("alert").textContent).toBe("not connected");
});

test("a remote host is named, and asked again once its link is back", () => {
  const link = (state: "connected" | "reconnecting") => ({
    links: { gpu: { state, since: 0 } as never },
  });
  act(() => useHive.setState({ host: "gpu", ...link("connected") }));
  render(<UsageDialog />);
  expect(document.querySelector(".dialog-subject")?.textContent).toBe("gpu");
  expect(ask).toHaveBeenCalledTimes(1);
  act(() => useHive.setState(link("reconnecting")));
  act(() => useHive.setState(link("connected")));
  expect(ask).toHaveBeenCalledTimes(3);
  // Another host's answer is not this one's.
  says(answer(30));
  expect(screen.queryByRole("table")).toBeNull();
});

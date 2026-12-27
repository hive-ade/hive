import { afterEach, beforeEach, expect, type Mock, setSystemTime, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { App } from "../App";
import type { Bar, HostMessage, Lane, Timeline, TurnLanes } from "../protocol";
import { apply } from "../reduce";
import { initialState, openModal, openTimeline, useHive } from "../store";
import { transport } from "../transport";

const AT = new Date(2026, 11, 26, 14, 40, 0).getTime();
const S = 1000;
const MIN = 60 * S;
const START = AT - 8 * MIN;

let watch: Mock<typeof transport.watchTimeline>;
let unwatch: Mock<typeof transport.unwatchTimeline>;

beforeEach(() => {
  setSystemTime(AT);
  useHive.setState(initialState);
  watch = spyOn(transport, "watchTimeline").mockResolvedValue();
  unwatch = spyOn(transport, "unwatchTimeline").mockResolvedValue();
});

afterEach(() => {
  cleanup();
  setSystemTime();
  watch.mockRestore();
  unwatch.mockRestore();
});

let made = 0;
const bar = (start: number, end: number | null, how: Bar["how"] = "ok"): Bar => ({
  n: ++made,
  start,
  end,
  how,
});
const lane = (of: Partial<Lane> & { bars: Bar[] }): Lane => ({
  kind: "tool",
  name: "Bash",
  total: { ms: 14 * MIN, running: false, unsure: false },
  calls: 0,
  ...of,
});
const bash = lane({
  total: { ms: 3 * MIN, running: true, unsure: false },
  calls: 2,
  bars: [bar(0, MIN, "failed"), bar(6 * MIN, null, "running")],
});
const permission = lane({
  kind: "permission",
  name: null,
  total: { ms: 9 * S, running: false, unsure: false },
  bars: [bar(5 * MIN, 5 * MIN + 9 * S)],
});
const running: TurnLanes = {
  n: 7,
  ms: 8 * MIN,
  partial: false,
  waited: { ms: 9 * S, running: false, unsure: false },
  lanes: [bash, permission],
};
const turn = (n: number, of: Partial<Timeline["turns"][number]> = {}) => ({
  n,
  start_ms: START,
  ms: 8 * MIN,
  how: "ok" as const,
  prompted: true,
  calls: 2,
  ...of,
});
const now7 = turn(7, { how: "running" });

/** The service's answer about agent `id`. */
const send = (of: Partial<Timeline>, id = "s1", host?: string) =>
  act(() => {
    const timeline = { at_ms: AT, turns: [now7, turn(3)], earlier: false, shown: running, ...of };
    apply({ type: "timeline", id, timeline, ...(host && { host }) } as HostMessage);
  });
const open = (agent = "s1") => {
  render(<App />);
  act(() => {
    useHive.setState({ blocked: null } as object);
    openTimeline(agent);
  });
};
const dialog = () => screen.getByRole("dialog", { name: "Timeline" });
const text = () => dialog().textContent ?? "";
const line = () => dialog().querySelector(".timeline-line")?.textContent;
const slider = () => within(dialog()).getByRole("slider");

test("it asks for the newest turn, shows its lanes and their totals, and keeps nothing once closed", () => {
  open();
  expect(watch.mock.calls).toEqual([["s1", null, null]]);
  expect(text()).toContain("Reading the agent's turns…");
  // One about another agent is not its.
  send({}, "s2");
  expect(text()).toContain("Reading");
  send({});
  const lanes = within(within(dialog()).getByRole("list", { name: "Totals" })).getAllByRole(
    "listitem",
  );
  expect(lanes.map((li) => li.textContent)).toEqual(["Bash3 min2 calls", "Waiting: permission9 s"]);
  expect(text()).toContain("Took 8 min, going on");
  expect(text()).toContain("Waited for you 9 s");
  expect(text()).not.toContain("no longer kept");
  const legend = within(dialog()).getByRole("list", { name: "What the bars mean" });
  expect(within(legend).getAllByRole("listitem")).toHaveLength(3);
  fireEvent.click(within(dialog()).getByRole("button", { name: "Close" }));
  expect(useHive.getState().timeline).toBeNull();
  expect(unwatch.mock.calls).toEqual([[null]]);
  send({});
  expect(useHive.getState().timeline).toBeNull();
});

test("what goes on grows by the second; the bars themselves are not drawn again", async () => {
  open();
  send({});
  const chart = dialog().querySelector(".timeline-scroll") as HTMLElement;
  const drawn = [...dialog().querySelectorAll(".timeline-plot .timeline-track > i")];
  expect(chart.style.getPropertyValue("--axis")).toBe(String(8 * MIN));
  setSystemTime(AT + 5 * S);
  await act(() => Bun.sleep(1100));
  expect(chart.style.getPropertyValue("--axis")).toBe(String(8 * MIN + 5 * S));
  expect(chart.style.getPropertyValue("--now")).toBe(String(8 * MIN + 5 * S));
  expect(text()).toContain("Took 8 min 5 s");
  expect(text()).toContain("Bash3 min 5 s");
  expect(text()).toContain("Waiting: permission9 s");
  expect([...dialog().querySelectorAll(".timeline-plot .timeline-track > i")]).toEqual(drawn);
  // Its agent ended: it stays as it was, and is asked for no more.
  setSystemTime(AT + 6 * S);
  act(() => apply({ type: "agent_removed", channel: 1, id: "s2" }));
  expect(text()).not.toContain("The agent ended");
  act(() => apply({ type: "agent_removed", channel: 1, id: "s1" }));
  expect(text()).toContain("The agent ended");
  expect(text()).toContain("Took 8 min 6 s, until the agent ended");
  expect(text()).not.toContain("going on");
  expect(text()).not.toContain("running");
  act(() => slider().focus());
  fireEvent.keyDown(slider(), { key: "End" });
  expect(line()).toBe("Bash · since 14:38:00 · 2 min 6 s · until the agent ended");
  setSystemTime(AT + 60 * S);
  await act(() => Bun.sleep(1100));
  send({ turns: [], shown: null });
  expect(text()).toContain("Took 8 min 6 s");
  expect(watch).toHaveBeenCalledTimes(1);
});

test("an axis is a minute at least while its turn goes on, and its turn's own length once over", () => {
  open();
  const short = { ...running, ms: 5 * S, lanes: [lane({ bars: [bar(0, 5 * S)] })] };
  const chart = () => dialog().querySelector(".timeline-scroll") as HTMLElement;
  send({ turns: [turn(7, { how: "running", ms: 5 * S })], shown: short });
  expect(chart().style.getPropertyValue("--axis")).toBe(String(MIN));
  send({ turns: [turn(7, { ms: 5 * S })], shown: short });
  expect(chart().style.getPropertyValue("--axis")).toBe(String(5 * S));
  // One of no time at all still has an axis.
  send({ turns: [turn(7, { ms: 0 })], shown: { ...short, ms: 0, lanes: [] } });
  expect(chart().style.getPropertyValue("--axis")).toBe("1");
  expect(text()).toContain("No tool, no subagent, no question.");
  expect(slider().getAttribute("aria-valuetext")).toBe("Nothing");
  expect(within(dialog()).queryByRole("list", { name: "What the bars mean" })).toBeNull();
});

test("the arrow keys go from bar to bar, each said in full", () => {
  open();
  send({});
  expect(line()).toContain("Point at a bar");
  act(() => slider().focus());
  const failed = "Bash · 14:32:00 – 14:33:00 · 1 min · failed";
  expect(line()).toBe(failed);
  expect(slider().getAttribute("aria-valuetext")).toBe(failed);
  expect([slider().getAttribute("aria-valuenow"), slider().getAttribute("aria-valuemax")]).toEqual([
    "1",
    "2",
  ]);
  fireEvent.keyDown(slider(), { key: "ArrowRight" });
  expect(line()).toBe("Bash · since 14:38:00 · 2 min · running");
  expect(slider().getAttribute("aria-valuenow")).toBe("2");
  // What goes on is said once, not again each second as it grows.
  expect(slider().getAttribute("aria-valuetext")).toBe("Bash · since 14:38:00 · running");
  fireEvent.keyDown(slider(), { key: "ArrowDown" });
  expect(line()).toBe("Waiting: permission · 14:37:00 – 14:37:09 · 9 s · answered");
  const cursor = dialog().querySelector(".timeline-cursor") as HTMLElement;
  expect(cursor.style.getPropertyValue("--lane")).toBe("1");
  // A key that is not the chart's is left alone.
  expect(fireEvent.keyDown(slider(), { key: "Tab" })).toBe(true);
  expect(fireEvent.keyDown(slider(), { key: "Home" })).toBe(false);
  // Left and come back to, it is where it was; another turn begins at its first bar.
  act(() => slider().blur());
  act(() => slider().focus());
  expect(line()).toContain("Waiting: permission");
  const other = [bar(0, MIN, "failed"), bar(6 * MIN, null, "running")];
  send({ turns: [turn(8), now7], shown: { ...running, n: 8, lanes: [{ ...bash, bars: other }] } });
  expect(line()).toContain("Point at a bar");
  fireEvent.keyDown(slider(), { key: "End" });
  expect(line()).toContain("since 14:38:00");
});

test("the keyboard stays on its bar when others come before it or go", () => {
  open();
  send({});
  act(() => slider().focus());
  fireEvent.keyDown(slider(), { key: "ArrowRight" });
  const on = "Bash · since 14:38:00 · 2 min · running";
  expect(line()).toBe(on);
  // An approved call sorts before it, in a lane before its own.
  const [failed, last] = bash.bars as [Bar, Bar];
  const more = { ...bash, bars: [failed, bar(3 * MIN, 4 * MIN), last] };
  send({ shown: { ...running, lanes: [permission, more] } });
  expect(line()).toBe(on);
  expect(slider().getAttribute("aria-valuenow")).toBe("3");
  // The oldest is no longer kept.
  send({ shown: { ...running, lanes: [{ ...bash, bars: [last] }] } });
  expect(line()).toBe(on);
  expect(slider().getAttribute("aria-valuenow")).toBe("1");
  // Nor is its own: it starts over at the first.
  send({ shown: { ...running, lanes: [{ ...bash, bars: [failed] }] } });
  expect(slider().getAttribute("aria-valuetext")).toBe("Nothing");
  fireEvent.keyDown(slider(), { key: "Home" });
  expect(line()).toContain("failed");
});

test("the pointer says the bar under it, or the nearest within reach, and a press stays on it", () => {
  open();
  send({});
  const plot = slider();
  plot.getBoundingClientRect = () => ({ left: 100, top: 50, width: 483, height: 56 }) as DOMRect;
  // 1 px is 1 s, less the 3 px a bar has at least: 5 min 9 s, in the second lane.
  const point = (type: "pointerMove" | "pointerDown", x: number, y: number) =>
    fireEvent[type](plot, { clientX: 100 + x, clientY: 50 + y });
  point("pointerMove", 316, 30);
  expect(line()).toContain("Waiting: permission");
  point("pointerMove", 318, 30);
  expect(line()).toContain("Point at a bar");
  point("pointerMove", 30, 10);
  expect(line()).toContain("failed");
  // Under the last lane there is none.
  point("pointerMove", 30, 56);
  expect(line()).toContain("Point at a bar");
  point("pointerDown", 200, 10);
  expect(line()).toContain("Point at a bar");
  point("pointerMove", 304, 30);
  point("pointerDown", 304, 30);
  point("pointerMove", 30, 10);
  expect(line()).toContain("failed");
  fireEvent.pointerLeave(plot);
  expect(line()).toContain("Waiting: permission");
});

test("another turn is asked for, and what is no longer kept is said", () => {
  open();
  send({});
  const pick = (n: number) => {
    const trigger = within(dialog()).getByRole("combobox", { name: "Turn" });
    fireEvent.mouseDown(trigger);
    fireEvent.click(within(dialog()).getAllByRole("option")[n] as HTMLElement);
  };
  pick(1);
  expect(watch.mock.calls.at(-1)).toEqual(["s1", 3, null]);
  expect(unwatch).not.toHaveBeenCalled();
  const partial = { ...running, n: 3, ms: 9 * MIN, partial: true, lanes: [permission] };
  const third = turn(3, { prompted: false, how: "failed" });
  send({ turns: [now7, third], shown: partial, earlier: true });
  expect(text()).toContain("Took 8 min, stopped by an error");
  expect(text()).toContain("Hive saw no prompt begin this turn.");
  expect(text()).toContain("A subagent went on after the turn ended");
  expect(text()).toContain("The first things in this turn are no longer kept");
  expect(text()).toContain("Earlier turns are no longer kept");
  // Gone while it was shown.
  send({ turns: [now7], shown: null, earlier: true });
  expect(text()).toContain("This turn is no longer kept. Choose another one.");
  expect(text()).toContain("A turn that is no longer kept");
  // The newest again, whichever that will be.
  pick(0);
  expect(watch.mock.calls.at(-1)).toEqual(["s1", null, null]);
});

test("a turn that asked nothing says nothing about waiting; a dialog still open does", () => {
  open();
  send({ shown: { ...running, waited: { ms: 0, running: false, unsure: false } } });
  expect(text()).not.toContain("Waited for you");
  send({ shown: { ...running, waited: { ms: 0, running: true, unsure: false } } });
  expect(text()).toContain("Waited for you 0 ms");
  expect(text()).not.toContain("Nothing tells Hive");
});

test("a wait that may be a command's run by now is never said as known", () => {
  open();
  const guess = { ms: MIN, running: true, unsure: true };
  const waiting = lane({
    kind: "permission",
    name: null,
    total: guess,
    bars: [{ ...bar(7 * MIN, null, "running"), unsure: true }],
  });
  const asking = lane({ name: "Write", calls: 1, bars: [bar(7 * MIN, 7 * MIN, "asking")] });
  send({ shown: { ...running, waited: guess, lanes: [asking, waiting] } });
  expect(text()).toContain("Waited for you up to 1 min");
  expect(text()).toContain("Nothing tells Hive when you allow a command");
  const lanes = within(dialog()).getByRole("list", { name: "Totals" });
  expect(lanes.textContent).toBe("Write—1 callWaiting: permissionup to 1 min");
  const legend = within(dialog()).getByRole("list", { name: "What the bars mean" });
  expect(legend.textContent).toContain("waiting for you, or running");
  act(() => slider().focus());
  fireEvent.keyDown(slider(), { key: "ArrowDown" });
  expect(line()).toBe("Waiting: permission · since 14:39:00 · up to 1 min · no answer known yet");
});

test("a wait nobody knows the end of is said, with no length", () => {
  open();
  const lost = lane({
    kind: "permission",
    name: null,
    total: { ms: 0, running: false, unsure: false },
    bars: [bar(7 * MIN, null, "unfinished")],
  });
  const none = { ms: 0, running: false, unsure: false };
  send({ shown: { ...running, waited: none, lanes: [bash, lost] } });
  expect(text()).toContain("Waited for you a time not known");
  expect(text()).toContain("Nothing tells Hive when you allow a command");
  const lanes = within(dialog()).getByRole("list", { name: "Totals" });
  expect(lanes.textContent).toContain("Waiting: permission—");
  const legend = within(dialog()).getByRole("list", { name: "What the bars mean" });
  expect(legend.textContent).toContain("not known when you answered, in no total");
  expect(legend.textContent).not.toContain("waiting for you");
  act(() => slider().focus());
  fireEvent.keyDown(slider(), { key: "ArrowDown" });
  expect(line()).toBe("Waiting: permission · since 14:39:00 · — · not known when it was answered");
  const more = { ...lost, bars: [...permission.bars, ...lost.bars] };
  send({ shown: { ...running, waited: { ...none, ms: 9 * S }, lanes: [bash, more] } });
  expect(text()).toContain("Waited for you 9 s, and a time not known");
  // Open when the agent ended.
  const cut = { ...lost, bars: [bar(7 * MIN, 8 * MIN, "interrupted")] };
  const over = turn(7, { how: "unfinished" });
  send({ turns: [over], shown: { ...running, waited: { ...none, ms: MIN }, lanes: [cut] } });
  act(() => apply({ type: "agent_removed", channel: 1, id: "s1" }));
  expect(text()).toContain("Took 8 min, until the agent ended");
  fireEvent.click(within(dialog()).getByRole("button", { name: "Table" }));
  expect(within(dialog()).getByRole("table").textContent).toContain("until the agent ended");
});

test("a turn that went silent long before its agent ended is not said to end with it", () => {
  open();
  const silent = turn(7, { how: "unfinished", start_ms: AT - 60 * MIN, ms: MIN });
  send({ turns: [silent], shown: { ...running, ms: MIN, lanes: [permission] } });
  act(() => apply({ type: "agent_removed", channel: 1, id: "s1" }));
  expect(text()).toContain("The agent ended");
  expect(text()).toContain("Took 1 min, its end was not reported");
  expect(text()).not.toContain("until the agent ended");
});

test("a lane whose ends nobody told has no total, and a subagent says it is one", () => {
  open();
  const lanes = [
    lane({ name: "Edit", calls: 1, bars: [bar(0, S, "unfinished")] }),
    lane({ kind: "subagent", name: "Explore", calls: 0, bars: [bar(0, S, "interrupted")] }),
    lane({ kind: "subagent", name: null, bars: [bar(2, S)] }),
  ];
  send({ shown: { ...running, lanes } });
  const all = within(dialog()).getByRole("list", { name: "Totals" });
  expect(
    within(all)
      .getAllByRole("listitem")
      .map((li) => li.textContent),
  ).toEqual(["Edit—1 call", "Explore subagent14 min", "Subagent14 min"]);
  expect(text()).toContain("end not reported, in no total");
});

test("the table has a row for each bar", () => {
  open();
  send({});
  fireEvent.click(within(dialog()).getByRole("button", { name: "Table" }));
  expect(within(dialog()).queryByRole("slider")).toBeNull();
  const rows = within(within(dialog()).getByRole("table")).getAllByRole("row").slice(1);
  expect(rows.map((row) => [...row.children].map((cell) => cell.textContent))).toEqual([
    ["14:32:00 – 14:33:00", "Bash", "1 min", "failed"],
    ["14:37:00 – 14:37:09", "Waiting: permission", "9 s", "answered"],
    ["since 14:38:00", "Bash", "2 min", "running"],
  ]);
});

test("an agent with no turn, and one whose turns are gone, say so", () => {
  open();
  send({ turns: [], shown: null });
  expect(text()).toContain("No turn yet: it begins with the next prompt.");
  send({ turns: [], shown: null, earlier: true });
  expect(text()).toContain("Its turns are no longer kept.");
});

test("a remote's agent is asked of its host, again once the link is back; a refusal is said", async () => {
  const link = (state: "connected" | "connecting") =>
    act(() => useHive.setState({ links: { gpu: { state, since: 0 } } } as object));
  render(<App />);
  link("connected");
  act(() => {
    useHive.setState({ agentTitles: {} });
    openTimeline("gpu s1");
  });
  expect(watch.mock.calls).toEqual([["s1", null, "gpu"]]);
  expect(text()).toContain("Claude on gpu");
  send({}, "s1");
  expect(text()).toContain("Reading");
  send({}, "gpu s1", "gpu");
  expect(text()).toContain("Took 8 min");
  link("connecting");
  expect(text()).toContain("Not connected to gpu. This shows again once it is.");
  watch.mockRejectedValue("not connected to gpu");
  link("connected");
  expect(watch).toHaveBeenCalledTimes(2);
  await act(() => Bun.sleep(0));
  expect(within(dialog()).getByRole("alert").textContent).toBe(
    "Cannot read the agent's turns: not connected to gpu",
  );
  // The link gone, it has nobody to tell.
  unwatch.mockRejectedValue("not connected to gpu");
  act(() => openModal(null));
  expect(unwatch.mock.calls).toEqual([["gpu"]]);
  await act(() => Bun.sleep(0));
});

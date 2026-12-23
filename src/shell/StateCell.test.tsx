import { afterEach, expect, test } from "bun:test";
import { cleanup, render, screen, within } from "@testing-library/react";
import type { AgentState } from "../protocol";
import { STATE_LABEL, StateCell, StateLegend } from "./StateCell";

afterEach(cleanup);

const STATES = Object.keys(STATE_LABEL) as AgentState[];

/** What a cell draws, still: each element's tag and class, in order. */
const parts = (cell: Element) =>
  [...(cell.querySelector(":scope > svg")?.children ?? [])].map(
    (el) => `${el.tagName.toLowerCase()}.${el.getAttribute("class")}`,
  );

/** The cores that breathe over it (33.23): each its own box, with the core's drawing and centre. */
const breath = (cell: Element) =>
  [...cell.querySelectorAll(":scope > .cell-breath")].map((box) => [
    (box as HTMLElement).style.transformOrigin,
    [...(box.querySelector("svg")?.children ?? [])].map(
      (el) => `${el.tagName.toLowerCase()}.${el.getAttribute("class")}`,
    ),
  ]);

// The frozen family (identity.md §5.1): mass is the variable, one drawing per state.
const DRAWN: Record<AgentState, string[]> = {
  idle: ["path.cell-walls cell-thin"],
  working: ["path.cell-walls"],
  with_subagents: ["path.cell-walls"],
  waiting_you: ["path.cell-fill", "path.cell-walls"],
  waiting_permission: ["path.cell-solid", "rect.cell-ink"],
  waiting_plan: ["path.cell-solid", "rect.cell-ink", "rect.cell-ink"],
  waiting_answer: ["path.cell-solid", "path.cell-ink-line", "circle.cell-ink"],
  error: ["path.cell-shard", "path.cell-shard", "path.cell-shard", "path.cell-shard"],
  ended: ["path.cell-dash"],
};

// Only work breathes: working's one core, running subagents' three, each about its centre.
const BREATHING: Partial<Record<AgentState, [string, string[]][]>> = {
  working: [["50% 50%", ["path.cell-core"]]],
  with_subagents: [
    ["50% 35.6%", ["path.cell-core"]],
    ["62.5% 57.2%", ["path.cell-core"]],
    ["37.5% 57.2%", ["path.cell-core"]],
  ],
};

for (const state of STATES) {
  test(`${state}: its own cell, named as the state, at the icon's size`, () => {
    render(<StateCell state={state} />);
    const cell = screen.getByRole("img", { name: STATE_LABEL[state] });
    expect(cell.tagName).toBe("SPAN");
    expect(cell.getAttribute("class")).toBe("state-icon");
    expect(cell.getAttribute("data-state")).toBe(state);
    expect(cell.getAttribute("title")).toBe(STATE_LABEL[state]);
    expect(cell.hasAttribute("data-muted")).toBe(false);
    expect(cell.hasAttribute("data-arrive")).toBe(false);
    const svgs = [...cell.querySelectorAll("svg")];
    expect(svgs.length).toBeGreaterThan(0);
    for (const svg of svgs) {
      expect(svg.getAttribute("viewBox")).toBe("0 0 16 16");
      expect(svg.getAttribute("aria-hidden")).toBe("true");
    }
    expect(parts(cell)).toEqual(DRAWN[state]);
    expect(breath(cell)).toEqual(BREATHING[state] ?? []);
  });
}

test("the nine drawings are nine different shapes", () => {
  const shapes = STATES.map((state) => {
    const { container, unmount } = render(<StateCell state={state} />);
    const drawn = [...container.querySelectorAll("svg > *")].map((el) => el.outerHTML).join("");
    unmount();
    return drawn;
  });
  expect(new Set(shapes).size).toBe(9);
});

test("a waiting for you already seen is named so and drawn muted", () => {
  render(<StateCell state="waiting_you" muted />);
  const cell = screen.getByRole("img", { name: "waiting for you, seen" });
  expect(cell.getAttribute("data-muted")).toBe("true");
  expect(cell.getAttribute("title")).toBe("waiting for you, seen");
});

test("a call's cell is marked to arrive", () => {
  render(<StateCell state="waiting_permission" arrive />);
  const cell = screen.getByRole("img", { name: "waiting for permission" });
  expect(cell.getAttribute("data-arrive")).toBe("true");
});

test("a state the app does not know is the idle cell, named as unknown, with no motion", () => {
  // The service names the states (#37); one from a newer or broken service is never blank.
  for (const state of ["paused", "toString", "__proto__"]) {
    const { unmount } = render(<StateCell state={state as AgentState} />);
    const cell = screen.getByRole("img", { name: "Unknown state" });
    expect(cell.getAttribute("data-state")).toBe("unknown");
    expect(cell.getAttribute("title")).toBe("Unknown state");
    expect(parts(cell)).toEqual(DRAWN.idle);
    expect(breath(cell)).toEqual([]);
    unmount();
  }
  render(<StateCell state={"paused" as AgentState} muted />);
  expect(screen.getByRole("img", { name: "Unknown state, seen" })).toBeTruthy();
});

test("the legend lists the nine states in their groups, each cell beside its name", () => {
  render(<StateLegend />);
  const legend = screen.getByRole("region", { name: "Agent states" });
  const groups = within(legend).getAllByRole("list");
  expect(
    groups.map((group) =>
      within(group)
        .getAllByRole("listitem")
        .map((row) => [
          row.querySelector(".state-icon")?.getAttribute("data-state"),
          row.querySelector(".state-legend-name")?.textContent,
          row.querySelector(".state-legend-meaning")?.textContent,
        ]),
    ),
  ).toEqual([
    [
      ["waiting_permission", "waiting for permission", "asks before it uses a tool"],
      ["waiting_plan", "waiting for plan approval", "has a plan for you to approve"],
      ["waiting_answer", "waiting for your answer", "asked you a question"],
      ["waiting_you", "waiting for you", "finished its turn"],
    ],
    [["error", "error", "stopped on a failure"]],
    [
      ["working", "working", "in the middle of a turn"],
      ["with_subagents", "running subagents", "its subagents are at work"],
    ],
    [["idle", "idle", "session open, nothing asked yet"]],
    [["ended", "ended", "session closed"]],
  ]);
  // The name beside each cell says it: the cells are hidden from screen readers.
  expect(within(legend).queryAllByRole("img")).toHaveLength(0);
  for (const cell of legend.querySelectorAll(".state-legend-cell")) {
    expect(cell.getAttribute("aria-hidden")).toBe("true");
  }
});

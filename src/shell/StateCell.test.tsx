import { afterEach, expect, test } from "bun:test";
import { cleanup, render, screen, within } from "@testing-library/react";
import type { AgentState } from "../protocol";
import { STATE_LABEL, StateCell, StateLegend } from "./StateCell";

afterEach(cleanup);

const STATES = Object.keys(STATE_LABEL) as AgentState[];

/** What a cell draws: each element's tag and class, in order (the title left out). */
const parts = (cell: Element) =>
  [...cell.children]
    .filter((el) => el.tagName.toLowerCase() !== "title")
    .map((el) => `${el.tagName.toLowerCase()}.${el.getAttribute("class")}`);

// The frozen family (identity.md §5.1): mass is the variable, one drawing per state.
const DRAWN: Record<AgentState, string[]> = {
  idle: ["path.cell-walls cell-thin"],
  working: ["path.cell-walls", "path.cell-core"],
  with_subagents: ["path.cell-walls", "path.cell-core", "path.cell-core", "path.cell-core"],
  waiting_you: ["path.cell-fill", "path.cell-walls"],
  waiting_permission: ["path.cell-solid", "rect.cell-ink"],
  waiting_plan: ["path.cell-solid", "rect.cell-ink", "rect.cell-ink"],
  waiting_answer: ["path.cell-solid", "path.cell-ink-line", "circle.cell-ink"],
  error: ["path.cell-shard", "path.cell-shard", "path.cell-shard", "path.cell-shard"],
  ended: ["path.cell-dash"],
};

for (const state of STATES) {
  test(`${state}: its own cell, named as the state, at the icon's size`, () => {
    render(<StateCell state={state} />);
    const cell = screen.getByRole("img", { name: STATE_LABEL[state] });
    expect(cell.getAttribute("class")).toBe("state-icon");
    expect(cell.getAttribute("data-state")).toBe(state);
    expect(cell.getAttribute("viewBox")).toBe("0 0 16 16");
    expect([cell.getAttribute("width"), cell.getAttribute("height")]).toEqual(["14", "14"]);
    expect(cell.querySelector("title")?.textContent).toBe(STATE_LABEL[state]);
    expect(cell.hasAttribute("data-muted")).toBe(false);
    expect(parts(cell)).toEqual(DRAWN[state]);
  });
}

test("the nine drawings are nine different shapes", () => {
  const shapes = STATES.map((state) => {
    const { container, unmount } = render(<StateCell state={state} />);
    const svg = container.querySelector("svg") as SVGElement;
    const drawn = [...svg.children]
      .filter((el) => el.tagName.toLowerCase() !== "title")
      .map((el) => el.outerHTML)
      .join("");
    unmount();
    return drawn;
  });
  expect(new Set(shapes).size).toBe(9);
});

test("a waiting for you already seen is named so and drawn muted", () => {
  render(<StateCell state="waiting_you" muted />);
  const cell = screen.getByRole("img", { name: "waiting for you, seen" });
  expect(cell.getAttribute("data-muted")).toBe("true");
  expect(cell.querySelector("title")?.textContent).toBe("waiting for you, seen");
});

test("a state the app does not know is the idle cell, named as unknown, with no motion", () => {
  // The service names the states (#37); one from a newer or broken service is never blank.
  for (const state of ["paused", "toString", "__proto__"]) {
    const { unmount } = render(<StateCell state={state as AgentState} />);
    const cell = screen.getByRole("img", { name: "Unknown state" });
    expect(cell.getAttribute("data-state")).toBe("unknown");
    expect(cell.querySelector("title")?.textContent).toBe("Unknown state");
    expect(parts(cell)).toEqual(DRAWN.idle);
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

test("a cell that arrives says so for its one-shot animation; others do not", () => {
  render(<StateCell state="waiting_plan" arrive />);
  render(<StateCell state="working" />);
  const [called, still] = screen.getAllByRole("img");
  expect(called?.getAttribute("data-arrive")).toBe("true");
  expect(still?.hasAttribute("data-arrive")).toBe(false);
});

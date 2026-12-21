import { afterEach, expect, test } from "bun:test";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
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

test("a cell calls once when its agent starts to wait for you, not when it is first drawn", () => {
  const { rerender } = render(<StateCell state="waiting_permission" />);
  const cell = () => screen.getByRole("img");
  // Drawn already waiting (the app opening, a row shown again): no call.
  expect(cell().hasAttribute("data-call")).toBe(false);
  rerender(<StateCell state="working" />);
  expect(cell().hasAttribute("data-call")).toBe(false);
  // Working → waiting for permission: it calls until the call has played.
  rerender(<StateCell state="waiting_permission" />);
  expect(cell().getAttribute("data-call")).toBe("true");
  // From one request to another it is already calling: nothing starts again.
  rerender(<StateCell state="waiting_plan" />);
  expect(cell().getAttribute("data-call")).toBe("true");
  // A child's animation (the working core's breath) does not end the call; its own does.
  fireEvent.animationEnd(cell().querySelector("rect") as Element);
  expect(cell().getAttribute("data-call")).toBe("true");
  fireEvent.animationEnd(cell());
  expect(cell().hasAttribute("data-call")).toBe(false);
  // It stays quiet while the agent keeps waiting.
  rerender(<StateCell state="waiting_answer" />);
  expect(cell().hasAttribute("data-call")).toBe(false);
});

test("leaving the calling states ends a call that has not played yet", () => {
  const { rerender } = render(<StateCell state="error" />);
  const cell = () => screen.getByRole("img");
  // Error is red, not a call (amber is you).
  rerender(<StateCell state="waiting_you" />);
  expect(cell().getAttribute("data-call")).toBe("true");
  rerender(<StateCell state="working" />);
  expect(cell().hasAttribute("data-call")).toBe(false);
  rerender(<StateCell state="error" />);
  expect(cell().hasAttribute("data-call")).toBe(false);
});

test("a waiting for you that is seen does not call, and one seen while calling stops", () => {
  const { rerender } = render(<StateCell state="working" />);
  const cell = () => screen.getByRole("img");
  rerender(<StateCell state="waiting_you" muted />);
  expect(cell().hasAttribute("data-call")).toBe(false);
  rerender(<StateCell state="working" />);
  rerender(<StateCell state="waiting_you" />);
  expect(cell().getAttribute("data-call")).toBe("true");
  rerender(<StateCell state="waiting_you" muted />);
  expect(cell().hasAttribute("data-call")).toBe(false);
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

import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { PastTurn, SavedFiles } from "../protocol";
import { apply } from "../reduce";
import { openTurnHistory } from "../restore";
import { initialState, useHive } from "../store";
import { transport } from "../transport";
import { TurnHistory } from "./TurnHistory";

afterEach(() => {
  cleanup();
  mock.restore();
  useHive.setState(initialState, true);
});

const turn = (n: number, prompt: string | null, over: Partial<PastTurn> = {}): PastTurn => ({
  session: "s",
  n,
  title: "claude-3",
  prompt,
  started_ms: 1_700_000_000_000 - n,
  late: false,
  files: { paths: ["a.ts"], total: 1 },
  ...over,
});
const TURNS = [
  turn(3, "Fix the login"),
  turn(2, null, { title: "tests", files: null, late: true }),
  turn(1, "Add a button", { files: { paths: ["b.ts"], total: 1 } }),
];
const SAVES: SavedFiles[] = [
  { id: 7, made_ms: 1_700_000_000_000, undo: false, files: { paths: ["c.ts"], total: 1 } },
];

function open() {
  const asked = spyOn(transport, "listTurns").mockResolvedValue();
  useHive.setState({ modal: "turn-history", modalWorktree: "/w" });
  render(<TurnHistory />);
  return asked;
}
const listed = (turns = TURNS, saves = SAVES, error: string | null = null) =>
  act(() => apply({ type: "turns", path: "/w", turns, saves, error }));
const field = () => screen.getByRole("combobox", { name: "Filter turns" });
const filter = (value: string) => fireEvent.change(field(), { target: { value } });
const texts = (selector: string) =>
  [...document.querySelectorAll(selector)].map((e) => e.textContent);

test("lists each turn with its prompt, agent and files, then what restores replaced", () => {
  const asked = open();
  expect(asked).toHaveBeenCalledWith("/w");
  expect(screen.getByRole("status").textContent).toBe("Loading turns…");
  listed();
  expect(texts(".picker-heading")).toEqual(["Turns", "Before a restore"]);
  expect(texts(".turn-row .picker-name")).toEqual([
    "Fix the login",
    "No prompt told",
    "Add a button",
    "What a restore replaced",
  ]);
  expect(texts(".turn-row .picker-path")).toEqual([
    "claude-3 · 1 file: a.ts",
    "tests · files not known · may miss its first edit",
    "claude-3 · 1 file: b.ts",
    "1 file: c.ts",
  ]);
});

test("what an undo replaced is told apart from what a restore did", () => {
  open();
  const undo = { id: 8, made_ms: 1_700_000_100_000, undo: true, files: { paths: [], total: 0 } };
  listed([], [undo, ...SAVES]);
  const names = ["What an undo replaced", "What a restore replaced"];
  expect(texts(".turn-row .picker-name")).toEqual(names);
});

test("the filter takes the prompt, the agent and the files; none and an error are said", () => {
  open();
  listed([], []);
  expect(screen.getByRole("status").textContent).toStartWith("No turns yet");
  listed();
  filter("TESTS");
  expect(texts(".turn-row .picker-name")).toEqual(["No prompt told"]);
  filter("b.ts");
  expect(texts(".turn-row .picker-name")).toEqual(["Add a button"]);
  filter("c.ts");
  expect(texts(".picker-heading")).toEqual(["Before a restore"]);
  filter("nothing like it");
  expect(screen.getByRole("status").textContent).toBe("No turn found");
  listed([], [], "not a git repository");
  expect(screen.getByRole("status").textContent).toBe("not a git repository");
});

test("Enter compares with a turn, or asks to restore what a restore replaced", () => {
  spyOn(transport, "listChanges").mockResolvedValue();
  open();
  listed();
  expect(document.querySelector("footer")?.textContent).toContain("compare");
  fireEvent.keyDown(field(), { key: "Enter" });
  expect(useHive.getState().modal).toBeNull();
  expect(useHive.getState().diffBases).toEqual({ "/w": { past_turn: { session: "s", n: 3 } } });
  act(() => openTurnHistory("/w"));
  for (let i = 0; i < 3; i += 1) fireEvent.keyDown(field(), { key: "ArrowDown" });
  expect(document.querySelector("footer")?.textContent).toContain("restore…");
  fireEvent.keyDown(field(), { key: "Enter" });
  expect(useHive.getState().modal).toBe("restore");
  expect(useHive.getState().restoreAsked?.from).toEqual({ save: { id: 7 } });
});

test("nothing is picked in an empty list; a click outside closes", () => {
  open();
  fireEvent.keyDown(field(), { key: "Enter" });
  expect(useHive.getState().modal).toBe("turn-history");
  fireEvent.click(screen.getByRole("dialog"));
  expect(useHive.getState().modal).toBeNull();
});

import { afterEach, expect, test } from "bun:test";
import { cleanup, render, screen } from "@testing-library/react";
import { MOCK_SHARED_TERMINALS, type SharedTerminal } from "../transport/mockShared";
import { NAME_LIMIT, WatchedTerminal, watchLabel, watchScale } from "./WatchedTerminal";

// 29.14, D29.7: a watched terminal at its driver's size, scaled down to fit, never up.

afterEach(cleanup);

const CELL = { width: 8, height: 16 };

test("a screen larger than the pane is scaled down by its tighter side, never above 100 %", () => {
  const screen = { width: 960, height: 640 };
  // Larger in both directions, or exactly the size: as it is.
  expect(watchScale({ width: 2000, height: 2000 }, screen)).toBe(1);
  expect(watchScale({ width: 960, height: 640 }, screen)).toBe(1);
  // Narrower, or shorter: that side decides.
  expect(watchScale({ width: 480, height: 2000 }, screen)).toBe(0.5);
  expect(watchScale({ width: 2000, height: 160 }, screen)).toBe(0.25);
  expect(watchScale({ width: 480, height: 160 }, screen)).toBe(0.25);
  // Nothing to fit yet: 1; a pane with no room: 0.
  expect(watchScale({ width: 100, height: 100 }, { width: 0, height: 0 })).toBe(1);
  expect(watchScale({ width: 0, height: 0 }, { width: 0, height: 0 })).toBe(1);
  expect(watchScale({ width: 0, height: 100 }, screen)).toBe(0);
});

test('the label is "120×40 · alice", a long name cut to the limit', () => {
  expect(watchLabel(120, 40, "alice")).toBe("120×40 · alice");
  const limit = "a".repeat(NAME_LIMIT);
  expect(watchLabel(80, 24, limit)).toBe(`80×24 · ${limit}`);
  // Cut by characters, not UTF-16 units: an emoji is never split.
  const long = "🐝".repeat(NAME_LIMIT + 1);
  expect(watchLabel(80, 24, long)).toBe(`80×24 · ${"🐝".repeat(NAME_LIMIT - 1)}…`);
  expect(NAME_LIMIT).toBe(40);
});

test("the frame draws the driver's screen scaled to the pane, with its size and driver", () => {
  const { cols, rows, driver } = MOCK_SHARED_TERMINALS[0] as SharedTerminal;
  const view = (pane: { width: number; height: number }) =>
    render(
      <WatchedTerminal cols={cols} rows={rows} driver={driver} cell={CELL} pane={pane}>
        <div data-testid="xterm" />
      </WatchedTerminal>,
    );
  // 120×40 cells of 8×16 px: 960×640, in a pane half as wide.
  const { unmount } = view({ width: 480, height: 640 });
  const frame = screen.getByRole("region", { name: "alice's terminal, read-only" });
  const drawn = screen.getByTestId("xterm").parentElement as HTMLElement;
  expect(frame.contains(drawn)).toBe(true);
  expect([drawn.style.width, drawn.style.height, drawn.style.transform]).toEqual([
    "960px",
    "640px",
    "scale(0.5)",
  ]);
  const label = screen.getByText("120×40 · alice");
  expect(label.getAttribute("title")).toBe("120 columns, 40 rows · alice is driving");
  unmount();
  // A pane larger than the screen: never above 100 %.
  view({ width: 4000, height: 4000 });
  expect(screen.getByTestId("xterm").parentElement?.style.transform).toBe("scale(1)");
});

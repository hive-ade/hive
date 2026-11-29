import { expect, test } from "bun:test";
import { COLS, NAME_LIMIT, ROWS, watchLabel, watchScale, watchSize } from "./watched";

// 29.14a, D29.7: a watched terminal at its driver's size, scaled down to fit, never up.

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

test("a size a shared service sends is kept within 2–1000 columns and 1–500 rows", () => {
  expect(watchSize(120, 40)).toEqual([120, 40]);
  expect(watchSize(65535, 65535)).toEqual([COLS.most, ROWS.most]);
  expect(watchSize(0, -4)).toEqual([2, 1]);
  expect(watchSize(Number.NaN, Number.POSITIVE_INFINITY)).toEqual([2, 1]);
  expect(watchSize(80.7, 24.2)).toEqual([80, 24]);
  expect([COLS, ROWS]).toEqual([
    { least: 2, most: 1000 },
    { least: 1, most: 500 },
  ]);
});

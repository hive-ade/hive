import { expect, test } from "bun:test";
import {
  areOf,
  dayOf,
  exact,
  measured,
  midnights,
  totalOf,
  unknownDays,
  weekday,
} from "./usageDays";

const used = { input: 1, output: 20, cache_read: 300, cache_written: 4000 };

test("a measure is one of the counts, or all of them", () => {
  expect(measured(used, "total")).toBe(4321);
  expect(measured(used, "cache_read")).toBe(300);
  expect(totalOf([{ tokens: used }, { tokens: used }], "output")).toBe(40);
  expect(totalOf([], "total")).toBe(0);
});

test("the days asked are this computer's, today the last", () => {
  const now = new Date(2026, 0, 2, 23, 59);
  const at = midnights(3, now);
  expect(at).toEqual([
    new Date(2025, 11, 31).getTime(),
    new Date(2026, 0, 1).getTime(),
    new Date(2026, 0, 2).getTime(),
    new Date(2026, 0, 3).getTime(),
  ]);
  expect(at.map(dayOf)).toEqual(["31 Dec", "1 Jan", "2 Jan", "3 Jan"]);
  expect(weekday(at[0] ?? 0)).toBe("Wed 31 Dec");
  // A year of days, each after the one before, whatever the clock's changes.
  const year = midnights(90, new Date(2026, 3, 30));
  expect(year).toHaveLength(91);
  expect(year.every((ms, i) => i === 0 || ms > (year[i - 1] ?? 0))).toBe(true);
});

test("days answered are the ones asked only when each is", () => {
  const days = [{ from_ms: 1 }, { from_ms: 2 }];
  expect(areOf(days, [1, 2, 3])).toBe(true);
  for (const other of [[1, 2], [1, 2, 3, 4], [1, 9, 3], []]) expect(areOf(days, other)).toBe(false);
});

test("a day is known from the one the first count was on", () => {
  const days = [10, 20, 30].map((from_ms) => ({ from_ms }));
  const known = [0, 19, 20, 29, 30, 99].map((since) => unknownDays(days, since));
  // Today is always known.
  expect(known).toEqual([0, 0, 1, 1, 2, 2]);
  expect(unknownDays([], 5)).toBe(0);
});

test("a count is written whole", () => {
  expect(exact(1234567)).toBe("1,234,567");
});

import { expect, test } from "bun:test";
import {
  cacheMinutes,
  cacheNote,
  clock,
  dayClock,
  runsWith,
  usageAlertText,
  usageLines,
} from "./usage";

/** Unix seconds of a local date (2026-09-28 is a Monday). */
const at = (day: number, hour: number, minute = 0) =>
  new Date(2026, 8, day, hour, minute).getTime() / 1000;

test("times read in local time, the week's with its day", () => {
  expect(clock(new Date(2026, 8, 28, 9, 5))).toBe("09:05");
  expect(dayClock(at(28, 14, 30))).toBe("Mon 14:30");
  expect(dayClock(at(4, 23, 59))).toBe("Fri 23:59");
});

test("what an agent runs with, either alone, nothing when not known (36.18)", () => {
  const model = "claude-opus-5-5";
  expect(runsWith({ model, effort: "high" })).toBe("Model: claude-opus-5-5 · Effort: high");
  expect(runsWith({ model })).toBe("Model: claude-opus-5-5");
  expect(runsWith({ effort: "xhigh" })).toBe("Effort: xhigh");
  expect(runsWith({})).toBeNull();
  expect(runsWith(undefined)).toBeNull();
});

test("the tooltip adds each window's pace only when the service forecasts a limit (17.23)", () => {
  const usage = { used_percentage: 42, resets_at: at(28, 14, 30) };
  const week = { used_percentage: 41, resets_at: at(28, 9) };
  const none = { session: null, week: null };
  // Lasting until their resets: as before.
  expect(usageLines(usage, null, none)).toEqual(["Session 42% · resets 14:30"]);
  expect(usageLines(usage, week, none)).toEqual([
    "Session 42% · resets 14:30",
    "Week 41% · resets Mon 09:00",
  ]);
  // A limit before the reset: under its window's line.
  expect(usageLines(usage, week, { session: at(28, 13, 50), week: at(27, 18) })).toEqual([
    "Session 42% · resets 14:30",
    "At this pace: limit at 13:50",
    "Week 41% · resets Mon 09:00",
    "At this pace: limit Sun 18:00",
  ]);
  expect(usageLines(usage, week, { session: null, week: at(27, 18) })).toEqual([
    "Session 42% · resets 14:30",
    "Week 41% · resets Mon 09:00",
    "At this pace: limit Sun 18:00",
  ]);
  // Either window alone (28.1): only its lines.
  expect(usageLines(null, week, { session: null, week: at(27, 18) })).toEqual([
    "Week 41% · resets Mon 09:00",
    "At this pace: limit Sun 18:00",
  ]);
  expect(usageLines(null, null, none)).toEqual([]);
  // No week, no week pace.
  expect(usageLines(usage, null, { session: at(28, 13, 50), week: at(27, 18) })).toEqual([
    "Session 42% · resets 14:30",
    "At this pace: limit at 13:50",
  ]);
});

test("a usage alert names its window and threshold, and when it resets (17.23)", () => {
  const session = { type: "usage_alert", window: "session", threshold: 80 } as const;
  expect(usageAlertText({ ...session, resets_at: at(28, 14, 30) })).toEqual({
    title: "Session usage at 80%",
    body: "Resets 14:30",
  });
  const week = { type: "usage_alert", window: "week", threshold: 95 } as const;
  expect(usageAlertText({ ...week, resets_at: at(28, 9) })).toEqual({
    title: "Weekly usage at 95%",
    body: "Resets Mon 09:00",
  });
});

test("a prompt cache counts whole minutes down to its expiry, then is cold (36.17)", () => {
  const now = 1_738_429_200_000;
  const cache = (left: number) => ({ expires_at: now / 1000 + left, recache_tokens: null });
  const lefts = [3600, 540, 539, 60, 59, 1, 0, -5];
  expect(lefts.map((left) => cacheMinutes(cache(left), now))).toEqual([
    ...[60, 9, 8, 1, 0, 0, null, null],
  ]);
  expect(cacheMinutes({ expires_at: null, recache_tokens: 5 }, now)).toBeNull();
});

test("a prompt cache says its minutes, and once cold only a large one does (36.17)", () => {
  const cache = (recache_tokens: number | null) => ({ expires_at: 1, recache_tokens });
  expect(cacheNote(cache(84_400), 8)).toEqual({
    text: "cache 8 min",
    title: "The prompt cache goes cold in 8 min: a prompt after that reads 84k tokens again",
  });
  expect(cacheNote(cache(84_400), 1)?.text).toBe("cache 1 min");
  expect(cacheNote(cache(null), 0)).toEqual({
    text: "cache <1 min",
    title: "The prompt cache goes cold in <1 min: a prompt after that reads its context again",
  });
  expect(cacheNote(cache(99_999), null)).toBeNull();
  expect(cacheNote(cache(100_000), null)).toEqual({
    text: "cache cold",
    title: "The prompt cache went cold: the next prompt reads 100k tokens again",
  });
  // Not known (just compacted): nothing.
  expect(cacheNote(cache(null), null)).toBeNull();
});

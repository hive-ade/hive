import { expect, test } from "bun:test";
import type { ServiceMessage, Timeline } from "../protocol";
import { MORE_MS, mockTimeline, RUNNING_MS } from "./mockTimeline";

type Sent = Extract<ServiceMessage, { type: "timeline" }>;

test("a fake agent's newest turn goes on, with a call more after a while, until it is let go", async () => {
  const got: Sent[] = [];
  let now = 1_000_000_000;
  const { watchTimeline, unwatchTimeline } = mockTimeline(
    (m) => got.push(m as Sent),
    () => now,
  );
  await watchTimeline("s", null);
  const first = got[0]?.timeline as Timeline;
  expect(got[0]?.id).toBe("s");
  expect(first.turns.map((t) => [t.n, t.how])).toEqual([
    [3, "running"],
    [2, "interrupted"],
    [1, "ok"],
  ]);
  expect([first.at_ms, first.shown?.n, first.shown?.ms]).toEqual([now, 3, RUNNING_MS]);
  // A command asked for a permission: it may run by now, and nothing says so.
  const asked = first.shown?.lanes.slice(2).map((l) => [l.name, l.total.unsure, l.bars[0]?.how]);
  expect(asked).toEqual([
    ["Write", false, "asking"],
    [null, true, "running"],
  ]);
  expect(first.shown?.waited).toEqual(first.shown?.lanes[3]?.total as never);
  const numbers = (of: Timeline | undefined) =>
    of?.shown?.lanes.flatMap((l) => l.bars.map((b) => b.n)) ?? [];
  expect(new Set(numbers(first)).size).toBe(numbers(first).length);
  now += MORE_MS;
  await Bun.sleep(MORE_MS + 100);
  expect(got).toHaveLength(2);
  const calls = (of: Timeline | undefined) => of?.shown?.lanes[0]?.calls;
  expect([calls(first), calls(got[1]?.timeline)]).toEqual([6, 7]);
  // The agent did something else: when the permission was given is not known any more.
  expect(got[1]?.timeline.shown?.lanes[3]?.bars[0]).toMatchObject({ how: "unfinished", end: null });
  expect(got[1]?.timeline.shown?.waited).toEqual(got[1]?.timeline.shown?.lanes[3]?.total as never);
  // Those it had keep their numbers.
  expect(numbers(got[1]?.timeline)).toEqual(expect.arrayContaining(numbers(first)));
  // It began when it did, whenever it is asked for.
  expect(got[1]?.timeline.shown?.ms).toBe(RUNNING_MS + MORE_MS);
  await watchTimeline("s", 2);
  await unwatchTimeline();
  await Bun.sleep(MORE_MS + 100);
  expect(got).toHaveLength(3);
  expect(got[2]?.timeline.shown?.lanes.map((lane) => lane.kind)).toContain("compaction");
  // One it does not have.
  await watchTimeline("s", 9);
  await unwatchTimeline();
  expect(got[3]?.timeline.shown).toBeNull();
});

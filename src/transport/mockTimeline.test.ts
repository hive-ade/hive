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
  now += MORE_MS;
  await Bun.sleep(MORE_MS + 100);
  expect(got).toHaveLength(2);
  const calls = (of: Timeline | undefined) => of?.shown?.lanes[0]?.calls;
  expect([calls(first), calls(got[1]?.timeline)]).toEqual([6, 7]);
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

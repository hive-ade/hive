import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import type { ServiceMessage } from "../protocol";
import {
  COUNTDOWN,
  DOWNLOAD_STEP_MS,
  MOCK_RELEASE,
  MOCK_TICK_MS,
  midTurn,
  mockUpdates,
} from "./mockUpdate";

beforeEach(() => jest.useFakeTimers());
afterEach(() => {
  jest.useRealTimers();
  sessionStorage.clear();
});

/** A fake app side's updates with `mid` agents mid-turn, its messages and its restarts. */
function updates(offer = true, mid = { n: 0 }) {
  const sent: ServiceMessage[] = [];
  const restarts = { n: 0 };
  const it = mockUpdates(
    offer,
    (m) => sent.push(m),
    () => mid.n,
    {
      restart: () => {
        restarts.n += 1;
      },
    },
  );
  return { it, sent, restarts, mid };
}

const waiting = (agents: number, seconds: number | null, unsaved = 0): ServiceMessage => ({
  type: "update_waiting",
  version: MOCK_RELEASE,
  agents,
  unsaved,
  seconds,
});
const ready: ServiceMessage = { type: "update_ready", version: MOCK_RELEASE };

/** Downloads the release to the button. */
function offered(u: ReturnType<typeof updates>) {
  u.it.check(false);
  jest.advanceTimersByTime(3 * DOWNLOAD_STEP_MS);
  expect(u.sent.at(-1)).toEqual(ready);
  u.sent.length = 0;
}

test("a check downloads the release in steps, then offers it; looking again shows it again", () => {
  const u = updates();
  expect(u.it.version).toBe("mock");
  u.it.check(false);
  // A check while it downloads waits for it.
  u.it.check(true);
  jest.advanceTimersByTime(3 * DOWNLOAD_STEP_MS);
  expect(u.sent).toEqual([
    { type: "update_downloading", version: MOCK_RELEASE, percent: null },
    { type: "update_downloading", version: MOCK_RELEASE, percent: 42 },
    { type: "update_downloading", version: MOCK_RELEASE, percent: 100 },
    ready,
  ]);
  u.it.check(true);
  expect(u.sent.at(-1)).toEqual(ready);
});

test("without a release, only the menu's check answers, and nothing installs", () => {
  const u = updates(false);
  u.it.check(false);
  expect(u.sent).toEqual([]);
  u.it.check(true);
  u.it.install(false);
  u.it.cancel();
  expect(u.sent).toEqual([
    { type: "update_checked", error: null },
    { type: "update_failed", error: "no update to install" },
  ]);
  expect(u.restarts.n).toBe(0);
});

test("update now restarts at once", () => {
  const u = updates();
  offered(u);
  u.it.install(false);
  expect(u.restarts.n).toBe(1);
  expect(u.sent).toEqual([]);
});

test("update when they finish waits for the agents mid-turn, counts down, then restarts", () => {
  const u = updates(true, { n: 2 });
  offered(u);
  u.it.install(true);
  expect(u.sent).toEqual([waiting(2, null)]);
  // Still two: nothing new.
  u.it.changed();
  expect(u.sent).toHaveLength(1);
  u.mid.n = 1;
  u.it.changed();
  expect(u.sent.at(-1)).toEqual(waiting(1, null));
  u.mid.n = 0;
  u.it.changed();
  expect(u.sent.at(-1)).toEqual(waiting(0, COUNTDOWN));
  // A look during the countdown does not start another.
  u.it.changed();
  jest.advanceTimersByTime(3 * MOCK_TICK_MS);
  expect(u.sent.at(-1)).toEqual(waiting(0, COUNTDOWN - 3));
  // An agent starting a turn: waiting for it again; done, the countdown starts over.
  u.mid.n = 1;
  u.it.changed();
  expect(u.sent.at(-1)).toEqual(waiting(1, null));
  jest.advanceTimersByTime(5 * MOCK_TICK_MS);
  expect(u.sent.at(-1)).toEqual(waiting(1, null));
  u.mid.n = 0;
  u.it.changed();
  jest.advanceTimersByTime(COUNTDOWN * MOCK_TICK_MS);
  expect(u.sent.at(-1)).toEqual(waiting(0, 0));
  expect(u.restarts.n).toBe(1);
  // Restarted: nothing waits, a look says nothing.
  u.it.changed();
  u.it.cancel();
  expect(u.sent.at(-1)).toEqual(waiting(0, 0));
});

test("unsaved edits hold the wait and cut the countdown short until they are saved (33.18)", () => {
  const u = updates();
  offered(u);
  u.it.unsaved(2);
  u.it.install(true);
  expect(u.sent).toEqual([waiting(0, null, 2)]);
  // The same count: nothing new.
  u.it.unsaved(2);
  expect(u.sent).toHaveLength(1);
  u.it.unsaved(0);
  expect(u.sent.at(-1)).toEqual(waiting(0, COUNTDOWN));
  jest.advanceTimersByTime(3 * MOCK_TICK_MS);
  u.it.unsaved(1);
  expect(u.sent.at(-1)).toEqual(waiting(0, null, 1));
  jest.advanceTimersByTime(2 * COUNTDOWN * MOCK_TICK_MS);
  expect(u.restarts.n).toBe(0);
  u.it.unsaved(0);
  jest.advanceTimersByTime(COUNTDOWN * MOCK_TICK_MS);
  expect(u.sent.at(-1)).toEqual(waiting(0, 0));
  expect(u.restarts.n).toBe(1);
});

test("not now stops the countdown and offers the update again; update now ends a wait", () => {
  const u = updates();
  offered(u);
  u.it.install(true);
  expect(u.sent).toEqual([waiting(0, COUNTDOWN)]);
  u.it.cancel();
  expect(u.sent.at(-1)).toEqual(ready);
  jest.advanceTimersByTime(2 * COUNTDOWN * MOCK_TICK_MS);
  expect(u.sent.at(-1)).toEqual(ready);
  expect(u.restarts.n).toBe(0);
  u.it.install(true);
  u.it.install(false);
  jest.advanceTimersByTime(2 * COUNTDOWN * MOCK_TICK_MS);
  expect(u.restarts.n).toBe(1);
});

test("after its restart the page is the updated version, and nothing more is offered", () => {
  sessionStorage.setItem("hive.mock.updated", MOCK_RELEASE);
  sessionStorage.setItem("hive.mock.updated.told", "1");
  const u = updates();
  expect(u.it.version).toBe(MOCK_RELEASE);
  // Its first connection is told it updated; a reconnection is not.
  u.it.connected();
  u.it.connected();
  u.it.check(false);
  u.it.check(true);
  expect(u.sent).toEqual([
    { type: "update_installed", version: MOCK_RELEASE },
    { type: "update_checked", error: null },
  ]);
  expect(sessionStorage.getItem("hive.mock.updated.told")).toBeNull();
});

test("the default restart marks the page updated and reloads it", () => {
  const reload = jest.fn();
  const location = Object.getOwnPropertyDescriptor(window, "location");
  Object.defineProperty(window, "location", { value: { reload }, configurable: true });
  try {
    const it = mockUpdates(
      true,
      () => {},
      () => 0,
    );
    it.check(false);
    jest.advanceTimersByTime(3 * DOWNLOAD_STEP_MS);
    it.install(false);
  } finally {
    if (location) Object.defineProperty(window, "location", location);
  }
  expect(reload).toHaveBeenCalledTimes(1);
  expect(sessionStorage.getItem("hive.mock.updated")).toBe(MOCK_RELEASE);
  expect(sessionStorage.getItem("hive.mock.updated.told")).toBe("1");
});

test("the agents mid-turn are those working or waiting on a dialog", () => {
  expect(midTurn(["working", "with_subagents", "waiting_permission"])).toBe(3);
  expect(midTurn(["waiting_plan", "waiting_answer"])).toBe(2);
  expect(midTurn(["idle", "waiting_you", "error", "ended"])).toBe(0);
});

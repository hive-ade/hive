import { expect, test } from "bun:test";
import { act, renderHook } from "@testing-library/react";
import type { Stop, StopReason } from "./protocol";
import { stopRows, stopText, useHeldOrder } from "./stops";

const stop = (group: number, extra: Partial<Stop> = {}): Stop => ({
  reason: "rate_limit",
  group,
  ...extra,
});

test("a group says how many stopped and why, with the account when it is known", () => {
  const says = (reason: StopReason, account?: string) =>
    stopText(12, stop(1, account === undefined ? { reason } : { reason, account }));
  const both = (reason: StopReason) => [says(reason, "Work"), says(reason)];
  expect(both("rate_limit")).toEqual([
    "12 agents stopped: Work's limit",
    "12 agents stopped: usage limit reached",
  ]);
  expect(both("authentication_failed")).toEqual([
    "12 agents stopped: Work's sign-in failed",
    "12 agents stopped: sign-in failed",
  ]);
  expect(both("oauth_org_not_allowed")).toEqual([
    "12 agents stopped: Work's organization is not allowed",
    "12 agents stopped: organization not allowed",
  ]);
  expect(both("account_on_hold")).toEqual([
    "12 agents stopped: Work is on hold",
    "12 agents stopped: account on hold",
  ]);
  expect(both("billing_error")).toEqual([
    "12 agents stopped: Work's billing",
    "12 agents stopped: billing problem",
  ]);
  expect(both("server_error")).toEqual([
    "12 agents stopped: Claude's servers (Work)",
    "12 agents stopped: Claude's servers",
  ]);
  expect(both("cloud_credential_error")).toEqual([
    "12 agents stopped: Work's cloud credentials",
    "12 agents stopped: cloud credentials",
  ]);
});

/** The rows of `items`, each `agent:group` (or an agent of none): an item, or a group's. */
function rows(...items: string[]) {
  const made = stopRows(items, (item) => {
    const [agent = "", group] = item.split(":");
    return group === undefined ? null : { agent, stop: stop(Number(group)) };
  });
  return made.map((row) => ("item" in row ? row.item : [row.agents, ...row.items]));
}

test("the agents of a group are one row, in the first one's place; one alone is a plain row", () => {
  expect(rows("a", "b:1", "c", "d:1", "e:2", "f:1")).toEqual([
    "a",
    [3, "b:1", "d:1", "f:1"],
    "c",
    "e:2",
  ]);
  expect(rows()).toEqual([]);
  // The same agent twice (the bell's log) is one agent: alone, two plain rows.
  expect(rows("a:1", "a:1")).toEqual(["a:1", "a:1"]);
  expect(rows("a:1", "b:1", "a:1")).toEqual([[2, "a:1", "b:1", "a:1"]]);
});

test("two hosts' groups are never one, whatever their numbers", () => {
  expect(rows("a:1", "gpu-box b:1", "gpu-box c:1")).toEqual([
    "a:1",
    [2, "gpu-box b:1", "gpu-box c:1"],
  ]);
});

test("an open list keeps its order: one gone leaves its place, a new one goes to the end", () => {
  const agents = (ids: string[]) =>
    ids.map((name) => {
      const [id = "", group] = name.split(":");
      return { id, stop: group === undefined ? undefined : stop(Number(group)) };
    });
  const { result, rerender } = renderHook(({ ids }) => useHeldOrder(agents(ids)), {
    initialProps: { ids: ["a", "b", "c"] },
  });
  const shows = (...ids: string[]) => {
    act(() => rerender({ ids }));
    return result.current;
  };
  expect(result.current).toEqual(["a", "b", "c"]);
  expect(shows("c", "a", "b")).toEqual(["a", "b", "c"]);
  expect(shows("d", "c", "a", "b")).toEqual(["a", "b", "c", "d"]);
  expect(shows("d", "c", "b")).toEqual(["b", "c", "d"]);
  // Back after it left: a new one.
  expect(shows("a", "d", "c", "b")).toEqual(["b", "c", "d", "a"]);
  // Opened again: the order it has now, a group's agents together in the first one's place.
  const again = renderHook(({ ids }) => useHeldOrder(agents(ids)), {
    initialProps: { ids: ["a:1", "d", "c:1", "b"] },
  });
  expect(again.result.current).toEqual(["a", "c", "d", "b"]);
  // The group keeps its place without the one that had it, and takes a new one at its end.
  act(() => again.rerender({ ids: ["e:1", "b", "d", "c:1"] }));
  expect(again.result.current).toEqual(["c", "e", "d", "b"]);
});

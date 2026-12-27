import { useState } from "react";
import { agentHost } from "./hosts";
import type { Stop, StopReason } from "./protocol";

// Agents that stop together for one cause (36.11): the service groups them and says which alert is
// quiet; here the rows of one group are put under one row of the bell, which says the cause.

/** What stopped them, by reason: of the account named, or of the only one. */
const CAUSE: Record<StopReason, (account: string | undefined) => string> = {
  rate_limit: (account) => (account ? `${account}'s limit` : "usage limit reached"),
  authentication_failed: (account) => (account ? `${account}'s sign-in failed` : "sign-in failed"),
  oauth_org_not_allowed: (account) =>
    account ? `${account}'s organization is not allowed` : "organization not allowed",
  account_on_hold: (account) => (account ? `${account} is on hold` : "account on hold"),
  billing_error: (account) => (account ? `${account}'s billing` : "billing problem"),
  server_error: (account) => (account ? `Claude's servers (${account})` : "Claude's servers"),
  cloud_credential_error: (account) =>
    account ? `${account}'s cloud credentials` : "cloud credentials",
};

/** "12 agents stopped: Work's limit". */
export const stopText = (agents: number, { reason, account }: Stop): string =>
  `${agents} agents stopped: ${CAUSE[reason](account)}`;

/** What names `agent`'s group in the bell: two hosts' are never one (each numbers its own). */
const stopKey = (agent: string, stop: Stop): string => `${agentHost(agent) ?? ""} ${stop.group}`;

/** A row of the bell: one item, or the items of the agents that stopped together. */
export type StopRow<T> = { item: T } | { key: string; agents: number; stop: Stop; items: T[] };

/**
 * `items` as rows, in their order: those of one group are one row, in the first one's place. A
 * group of one agent is no group.
 */
export function stopRows<T>(
  items: readonly T[],
  of: (item: T) => { agent: string; stop: Stop } | null,
): StopRow<T>[] {
  const groups = new Map<string, { agents: Set<string>; stop: Stop; items: T[] }>();
  for (const item of items) {
    const stopped = of(item);
    if (!stopped) continue;
    const key = stopKey(stopped.agent, stopped.stop);
    const group = groups.get(key) ?? { agents: new Set(), stop: stopped.stop, items: [] };
    group.agents.add(stopped.agent);
    group.items.push(item);
    groups.set(key, group);
  }
  const shown = new Set<string>();
  return items.flatMap((item): StopRow<T>[] => {
    const stopped = of(item);
    const key = stopped ? stopKey(stopped.agent, stopped.stop) : "";
    const group = groups.get(key);
    if (!group || group.agents.size < 2) return [{ item }];
    if (shown.has(key)) return [];
    shown.add(key);
    return [{ key, agents: group.agents.size, stop: group.stop, items: group.items }];
  });
}

/** The rows of an open list: its agents, each with the row it is in, and the rows in order. */
interface Held {
  agents: { id: string; row: string }[];
  rows: string[];
}

/** `held` with the agents pending `now`: none moves but with its row. */
function hold(held: Held, now: Held["agents"]): Held {
  const was = new Map(held.agents.map((a) => [a.id, a.row]));
  const row = new Map(now.map((a) => [a.id, a.row]));
  const kept = held.agents.flatMap(({ id }) => {
    const is = row.get(id);
    return is ? [{ id, row: is }] : [];
  });
  const come = now.filter((a) => !was.has(a.id));
  const rows = [...held.rows];
  // One that left its group, or began one, has its new row where it was: right after the old one,
  // the last first, so several stay in order.
  for (const a of [...kept].reverse()) {
    if (!rows.includes(a.row)) rows.splice(rows.indexOf(was.get(a.id) ?? "") + 1, 0, a.row);
  }
  for (const a of come) if (!rows.includes(a.row)) rows.push(a.row);
  const agents = [...kept, ...come];
  return { agents, rows: rows.filter((r) => agents.some((a) => a.row === r)) };
}

/**
 * The pending agents of an open list (each with its `stop`, if any), in the order they had when it
 * opened: one that is gone leaves its place, a new one goes to the end, and a group keeps its place
 * whoever leaves it. One still pending that leaves its group (its subagent asks) or begins one stays
 * where it was. So no row moves under the pointer because the agents' order changed.
 */
export function useHeldOrder(agents: { id: string; stop: Stop | undefined }[]): string[] {
  const now = agents.map(({ id, stop }) => ({ id, row: stop ? stopKey(id, stop) : id }));
  const [held, setHeld] = useState<Held>({ agents: [], rows: [] });
  const next = hold(held, now);
  if (JSON.stringify(next) !== JSON.stringify(held)) setHeld(next);
  return next.rows.flatMap((row) => next.agents.filter((a) => a.row === row).map((a) => a.id));
}

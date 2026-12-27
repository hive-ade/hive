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

/** `ids` in the order held since they were first shown: a new one goes to the end. */
function useHeld(ids: string[]): string[] {
  const [held, setHeld] = useState(ids);
  const next = [
    ...held.filter((id) => ids.includes(id)),
    ...ids.filter((id) => !held.includes(id)),
  ];
  if (next.length !== held.length || next.some((id, i) => id !== held[i])) setHeld(next);
  return next;
}

/**
 * The pending agents of an open list (each with its `stop`, if any), in the order they had when it
 * opened: one that is gone leaves its place, a new one goes to the end, and a group keeps its place
 * whoever leaves it. So no row moves under the pointer because the agents' order changed.
 */
export function useHeldOrder(agents: { id: string; stop: Stop | undefined }[]): string[] {
  const place = ({ id, stop }: { id: string; stop: Stop | undefined }) =>
    stop ? stopKey(id, stop) : id;
  const ids = useHeld(agents.map((agent) => agent.id));
  const places = useHeld([...new Set(agents.map(place))]);
  const at = new Map(agents.map((agent) => [agent.id, places.indexOf(place(agent))]));
  return [...ids].sort((a, b) => (at.get(a) ?? 0) - (at.get(b) ?? 0));
}

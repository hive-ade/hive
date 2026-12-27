import type { Agent, AgentStatus } from "./protocol";
import {
  everyHost,
  type HiveState,
  mostUrgent,
  pendingAgents,
  treeAgents,
  unseenPending,
} from "./store";

/**
 * What needs the user, read from the service's `pending` and `urgency` (#37): the one source for
 * the Dock (17.16) and the menu bar icon (17.22). Nothing here decides a state.
 */
export type Attention = {
  /** The pending agents, the most urgent first (`pendingAgents`): the bell's list and F8's. */
  pending: Agent[];
  /** The bell's count (8.5): pending agents not seen since the bell was last opened. */
  unseen: number;
  /**
   * The most urgent status among the pending agents, else among every agent, or null: the icon
   * agrees with the count (a teammate's dialog, or one put off, 36.9, never hides a pending one).
   */
  urgent: AgentStatus | null;
};

export function attention(s: HiveState): Attention {
  // Every host's (26.18), as `pending` and `unseen`.
  const all = everyHost(s);
  const pending = pendingAgents(s);
  return {
    pending,
    unseen: unseenPending(s),
    urgent: mostUrgent(all, pending) ?? mostUrgent(all, treeAgents(all)),
  };
}

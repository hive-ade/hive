import { agentHost } from "./hosts";
import type { AgentMark, AgentState, AgentStatus } from "./protocol";
import { transport } from "./transport";

// Keeping an agent pending, or being reminded of it (36.9). The service keeps both and decides
// when a reminder comes (#37); here is only what the menus offer and how a time reads.

/** 09:00 of the day after `now`, on the user's clock: what "tomorrow" is everywhere. */
export const tomorrow = (now: Date) => dayAfter(now, 9);

/** What the menus offer, in order: the item's name and when it is, from `now`. */
export const REMIND_CHOICES: { label: string; at: (now: Date) => number }[] = [
  { label: "Remind me in 30 min", at: (now) => now.getTime() + 30 * 60_000 },
  { label: "Remind me in 1 h", at: (now) => now.getTime() + 60 * 60_000 },
  { label: "Remind me tomorrow", at: tomorrow },
];

/** The day after `now` at `hour` o'clock on the user's clock (a day may have 23 or 25 hours). */
function dayAfter(now: Date, hour: number): number {
  return new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1, hour).getTime();
}

/** The states the service refuses to mark: the agent is at work, or over. */
const AT_WORK: readonly AgentState[] = ["working", "with_subagents", "ended"];

/** Whether the agent waits, so it may be kept pending or reminded of (`Agent::rests`). */
export const rests = (status: AgentStatus | undefined): status is AgentStatus =>
  !!status && !AT_WORK.includes(status.state);

/** Asks the service of the agent keyed `key` in the store (`agentKey`) for `mark`. */
export function markAgent(key: string, mark: AgentMark): void {
  const host = agentHost(key);
  const id = host === null ? key : key.slice(host.length + 1);
  void transport.markAgent(id, mark, host);
}

/** "14:30", on the user's clock. */
export const clockTime = (at: Date) =>
  at.toLocaleTimeString("en", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });

/** When a reminder is, as said from `now`: "at 14:30", "tomorrow at 09:00", "on Jan 2 at 09:00". */
export function reminderTime(at: number, now = new Date()): string {
  const day = new Date(at);
  const time = clockTime(day);
  if (day.toDateString() === now.toDateString()) return `at ${time}`;
  if (day.toDateString() === new Date(dayAfter(now, 12)).toDateString()) {
    return `tomorrow at ${time}`;
  }
  return `on ${day.toLocaleDateString("en", { month: "short", day: "numeric" })} at ${time}`;
}

/** An agent's reminder in its state's name ("reminder at 14:30"); undefined without one. */
export const reminderNote = (status: AgentStatus | null | undefined): string | undefined =>
  status?.remind_at === undefined ? undefined : `reminder ${reminderTime(status.remind_at)}`;

/** The same as a tooltip's line: "Reminder at 14:30". */
export const reminderLine = (status: AgentStatus | null | undefined): string | undefined =>
  reminderNote(status)?.replace("r", "R");

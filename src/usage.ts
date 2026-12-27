import type { PromptCache, ServiceMessage, SessionWindow } from "./protocol";

// The words for the usage windows the service sends (15.3) and their pace and alerts (17.23):
// the service decides every number and time; this only writes them in local time.

const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

/** "14:30" in local time. */
export function clock(at: Date): string {
  return at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
}

/** "Mon 09:00" in local time, for `at` in Unix seconds. */
export function dayClock(at: number): string {
  const date = new Date(at * 1000);
  return `${WEEKDAYS[date.getDay()]} ${clock(date)}`;
}

/** "14:30" in local time, for `at` in Unix seconds. */
const time = (at: number) => clock(new Date(at * 1000));

/** When each window reaches its limit at its pace, as the store keeps it. */
export type UsageLimits = { session: number | null; week: number | null };

/**
 * The usage ring's tooltip: "Session 42% · resets 14:30", "At this pace: limit at 13:50" when
 * the service forecasts one, then the same for the week ("Week 41% · resets Mon 09:00", "At
 * this pace: limit Sun 18:00"), each only for a window the service sent (either may come alone,
 * 28.1).
 */
export function usageLines(
  usage: SessionWindow | null,
  week: SessionWindow | null,
  limits: UsageLimits,
): string[] {
  const lines: string[] = [];
  if (usage) {
    lines.push(`Session ${usage.used_percentage}% · resets ${time(usage.resets_at)}`);
    if (limits.session !== null) lines.push(`At this pace: limit at ${time(limits.session)}`);
  }
  if (week) {
    lines.push(`Week ${week.used_percentage}% · resets ${dayClock(week.resets_at)}`);
    if (limits.week !== null) lines.push(`At this pace: limit ${dayClock(limits.week)}`);
  }
  return lines;
}

/** A token count, short: "950", "84k", "1.2M". */
export function tokens(n: number): string {
  if (n < 1000) return `${n}`;
  // Below what would round to "1000k".
  if (n < 999_500) return `${Math.round(n / 1000)}k`;
  return `${(n / 1_000_000).toFixed(1)}M`;
}

/** The context from which a cache gone cold is said (36.17): reading it all again costs. */
const LARGE_CONTEXT = 100_000;

/** The whole minutes until `cache` goes cold at `now` (ms); null once it is. */
export function cacheMinutes(cache: PromptCache, now: number): number | null {
  const left = cache.expires_at === null ? 0 : cache.expires_at * 1000 - now;
  return left > 0 ? Math.floor(left / 60_000) : null;
}

/**
 * What an agent waiting for you says of its prompt cache (36.17), `minutes` from going cold
 * (`cacheMinutes`): "cache 8 min", "cache <1 min"; once cold, "cache cold" with a large `context`
 * (tokens), else nothing (null). Its tooltip has the tokens read again, when they are known.
 */
export function cacheNote(
  cache: PromptCache,
  minutes: number | null,
  context: number,
): { text: string; title: string } | null {
  const again =
    cache.recache_tokens === null ? "its context" : `${tokens(cache.recache_tokens)} tokens`;
  if (minutes !== null) {
    const left = minutes < 1 ? "<1 min" : `${minutes} min`;
    return {
      text: `cache ${left}`,
      title: `The prompt cache goes cold in ${left}: a prompt after that reads ${again} again`,
    };
  }
  if (context < LARGE_CONTEXT) return null;
  return {
    text: "cache cold",
    title: `The prompt cache went cold: the next prompt reads ${again} again`,
  };
}

type UsageAlert = Extract<ServiceMessage, { type: "usage_alert" }>;

/** A usage alert's notification: "Session usage at 80%" / "Resets 14:30" (the week's: its day). */
export function usageAlertText(alert: UsageAlert): { title: string; body: string } {
  const session = alert.window === "session";
  const resets = session ? time(alert.resets_at) : dayClock(alert.resets_at);
  return {
    title: `${session ? "Session" : "Weekly"} usage at ${alert.threshold}%`,
    body: `Resets ${resets}`,
  };
}

import type { PromptCache, Running, ServiceMessage, SessionWindow } from "./protocol";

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

/** A token count, short: "950", "84k", "1.2M", "1.2B". */
export function tokens(n: number): string {
  if (n < 1000) return `${n}`;
  // Below what would round to "1000k".
  if (n < 999_500) return `${Math.round(n / 1000)}k`;
  // Below what would round to "1000.0M".
  if (n < 999_950_000) return `${(n / 1_000_000).toFixed(1)}M`;
  return `${(n / 1_000_000_000).toFixed(1)}B`;
}

/**
 * "Model: claude-opus-5-5 · Effort: high": what an agent or subagent runs with (36.18), a line of
 * its tooltip; either alone, and null when neither is known.
 */
export function runsWith(running: Running | undefined): string | null {
  const model = running?.model && `Model: ${running.model}`;
  const effort = running?.effort && `Effort: ${running.effort}`;
  return [model, effort].filter(Boolean).join(" · ") || null;
}

/** The tokens to read again from which a cache gone cold is said (36.17): reading them costs. */
const LARGE_CACHE = 100_000;

/** The whole minutes until `cache` goes cold at `now` (ms); null once it is. */
export function cacheMinutes(cache: PromptCache, now: number): number | null {
  const left = cache.expires_at === null ? 0 : cache.expires_at * 1000 - now;
  return left > 0 ? Math.floor(left / 60_000) : null;
}

/**
 * What an agent waiting for you says of its prompt cache (36.17), `minutes` from going cold
 * (`cacheMinutes`): "cache 8 min", "cache <1 min"; once cold, "cache cold" when many tokens are
 * read again, else nothing (null), as when they are not known (right after a compaction, whose
 * context just shrank). `title` is its tooltip.
 */
export function cacheNote(
  { recache_tokens: again }: PromptCache,
  minutes: number | null,
): { text: string; title: string } | null {
  if (minutes !== null) {
    const left = minutes < 1 ? "<1 min" : `${minutes} min`;
    const what = again === null ? "its context" : `${tokens(again)} tokens`;
    return {
      text: `cache ${left}`,
      title: `The prompt cache goes cold in ${left}: a prompt after that reads ${what} again`,
    };
  }
  if (again === null || again < LARGE_CACHE) return null;
  return {
    text: "cache cold",
    title: `The prompt cache went cold: the next prompt reads ${tokens(again)} tokens again`,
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

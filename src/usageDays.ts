import type { UsageTokens } from "./protocol";

// The usage history dialog's days and words (37.10): the service counts; this only says which days
// are asked (the ones of this computer's clock) and writes them.

/** What a figure, a bar or a column shows: one of the counts, or all of them. */
export type Measure = "total" | keyof UsageTokens;

/** The measures in the dialog's order, as they are named. */
export const MEASURES: { of: Measure; label: string }[] = [
  { of: "total", label: "Total" },
  { of: "input", label: "Input" },
  { of: "output", label: "Output" },
  { of: "cache_read", label: "Cache read" },
  { of: "cache_written", label: "Cache written" },
];

export const measured = (tokens: UsageTokens, of: Measure): number =>
  of === "total"
    ? tokens.input + tokens.output + tokens.cache_read + tokens.cache_written
    : tokens[of];

export const totalOf = (all: { tokens: UsageTokens }[], of: Measure): number =>
  all.reduce((sum, { tokens }) => sum + measured(tokens, of), 0);

/** The midnights (ms) that part the last `count` days, `now`'s the last one, and its end. */
export function midnights(count: number, now: Date): number[] {
  const at = (days: number) =>
    new Date(now.getFullYear(), now.getMonth(), now.getDate() + days).getTime();
  return Array.from({ length: count + 1 }, (_, i) => at(i - count + 1));
}

/** Whether `days`, as answered, are the ones asked with `midnights`. */
export const areOf = (days: { from_ms: number }[], midnights: number[]): boolean =>
  days.length === midnights.length - 1 && days.every((day, i) => day.from_ms === midnights[i]);

/** How many of the first `days` ended before anything was known, at `since`. */
export function unknownDays(days: { from_ms: number }[], since: number): number {
  const known = days.slice(1).findIndex((next) => next.from_ms > since);
  return known < 0 ? Math.max(0, days.length - 1) : known;
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = [
  ["Jan", "Feb", "Mar", "Apr", "May", "Jun"],
  ["Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
].flat();

/** "27 Dec", in local time. */
export function dayOf(ms: number): string {
  const date = new Date(ms);
  return `${date.getDate()} ${MONTHS[date.getMonth()]}`;
}

/** "Sun 27 Dec", in local time. */
export const weekday = (ms: number): string => `${DAYS[new Date(ms).getDay()]} ${dayOf(ms)}`;

/** A count written whole: "1,234,567". */
export const exact = (n: number): string => n.toLocaleString("en-US");

import type { Silence } from "./protocol";
import { clockTime, tomorrow } from "./remind";
import { type HiveState, hostKey, hostView, knownHosts } from "./store";

// A silenced space (36.15). The service keeps the silences and decides what each holds back
// (#37); here is only what the dialog offers and how a silence reads.

/** `keep`: the time the space's silence ends at already. */
export type SilenceFor = "keep" | "hour" | "tomorrow" | "on";

/** When a silence asked for at `now` ends (ms since the epoch); null: when turned on again. */
const ENDS: Record<Exclude<SilenceFor, "keep">, (now: Date) => number | null> = {
  hour: (now) => now.getTime() + 60 * 60_000,
  tomorrow,
  on: () => null,
};

/** The silence the dialog asks for, from `now`; `kept` is the time the one set ends at. */
export const silenceFor = (
  how: SilenceFor,
  except_actions: boolean,
  kept: number | null = null,
  now = new Date(),
): Silence => ({
  until_ms: how === "keep" ? kept : ENDS[how](now),
  except_actions,
});

/**
 * What the dialog offers, each with the time it ends at, as of `now`; first, for a space silenced
 * until a time (`kept`), that time.
 */
export const silenceChoices = (
  kept: number | null = null,
  now = new Date(),
): { value: SilenceFor; label: string }[] => [
  ...(kept === null
    ? []
    : [{ value: "keep" as const, label: `As it is (${silenceUntil(kept, now)})` }]),
  { value: "hour", label: `For 1 hour (${silenceUntil(ENDS.hour(now), now)})` },
  { value: "tomorrow", label: `Until tomorrow at ${clockTime(new Date(tomorrow(now)))}` },
  { value: "on", label: "Until turned on again" },
];

/**
 * When a silence ends, as said from `now`: "until 15:40", "until Sun 09:00" on another day (a
 * weekday, which stays right past midnight), or "until turned on again".
 */
export function silenceUntil(until: number | null, now = new Date()): string {
  if (until === null) return "until turned on again";
  const day = weekday(until, now);
  return `until ${day && `${day} `}${clockTime(new Date(until))}`;
}

/** The same in the switcher's narrow trigger: "15:40", "Sun" on another day, or nothing. */
export const silenceShort = (until: number | null, now = new Date()): string =>
  until === null ? "" : weekday(until, now) || clockTime(new Date(until));

/** The weekday of `at`, empty when that is today. */
function weekday(at: number, now: Date): string {
  const day = new Date(at);
  if (day.toDateString() === now.toDateString()) return "";
  return day.toLocaleDateString("en", { weekday: "short" });
}

/** A space's key among every host's: "<host>\n<id>" (host "" for this Mac), as `spaceChoices`. */
export const silenceKey = (host: string | null, id: string) => `${hostKey(host)}\n${id}`;

/** Every host's silenced spaces, by `silenceKey`: when each ends. */
export const silencedSpaces = (s: HiveState): Record<string, number | null> =>
  Object.fromEntries(
    knownHosts(s).flatMap((host) =>
      Object.entries(hostView(s, host).silences).map(([id, x]) => [
        silenceKey(host, id),
        x.until_ms,
      ]),
    ),
  );

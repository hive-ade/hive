import type { Silence } from "./protocol";
import { clockTime, tomorrow } from "./remind";
import { type HiveState, hostKey, hostView, knownHosts } from "./store";

// A silenced space (36.15). The service keeps the silences and decides what each holds back
// (#37); here is only what the dialog offers and how a silence reads.

export type SilenceFor = "hour" | "tomorrow" | "on";

/** When a silence asked for at `now` ends (ms since the epoch); null: when turned on again. */
const ENDS: Record<SilenceFor, (now: Date) => number | null> = {
  hour: (now) => now.getTime() + 60 * 60_000,
  tomorrow,
  on: () => null,
};

/** The silence the dialog asks for, from `now`. */
export const silenceFor = (
  how: SilenceFor,
  except_actions: boolean,
  now = new Date(),
): Silence => ({
  until_ms: ENDS[how](now),
  except_actions,
});

/** What the dialog offers, each with the time it ends at, as of `now`. */
export const silenceChoices = (now = new Date()): { value: SilenceFor; label: string }[] => [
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
  const at = new Date(until);
  const today = at.toDateString() === now.toDateString();
  const day = today ? "" : `${at.toLocaleDateString("en", { weekday: "short" })} `;
  return `until ${day}${clockTime(at)}`;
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

import { afterEach, expect, test } from "bun:test";
import type { ServiceMessage } from "./protocol";
import { apply } from "./reduce";
import {
  silenceChoices,
  silencedSpaces,
  silenceFor,
  silenceKey,
  silenceShort,
  silenceUntil,
} from "./silence";
import { initialState, showHost, useHive } from "./store";

afterEach(() => useHive.setState(initialState, true));

const now = new Date(2026, 11, 26, 14, 40);

test("a silence lasts an hour, until 09:00 of the next local day, or until turned on again", () => {
  expect(silenceFor("hour", true, null, now)).toEqual({
    until_ms: new Date(2026, 11, 26, 15, 40).getTime(),
    except_actions: true,
  });
  expect(silenceFor("tomorrow", false, 5, now)).toEqual({
    until_ms: new Date(2026, 11, 27, 9, 0).getTime(),
    except_actions: false,
  });
  expect(silenceFor("on", true, 5, now)).toEqual({ until_ms: null, except_actions: true });
  // The one set, its time kept.
  expect(silenceFor("keep", false, 5, now)).toEqual({ until_ms: 5, except_actions: false });
  // The clock is read when it is asked for.
  const before = Date.now();
  expect(silenceFor("hour", true).until_ms).toBeGreaterThanOrEqual(before + 3_600_000);
});

test("the choices say when each ends", () => {
  expect(silenceChoices(null, now).map((c) => c.label)).toEqual([
    "For 1 hour (until 15:40)",
    "Until tomorrow at 09:00",
    "Until turned on again",
  ]);
  const kept = new Date(2026, 11, 27, 9, 0).getTime();
  expect(silenceChoices(kept, now)[0]).toEqual({
    value: "keep",
    label: "As it is (until Sun 09:00)",
  });
  expect(silenceChoices(kept, now)).toHaveLength(4);
  expect(silenceChoices().map((c) => c.value)).toEqual(["hour", "tomorrow", "on"]);
});

test("when it ends is a time, with the weekday on another day", () => {
  const said = (at: Date) => silenceUntil(at.getTime(), now);
  expect(said(new Date(2026, 11, 26, 15, 40))).toBe("until 15:40");
  expect(said(new Date(2026, 11, 27, 9, 0))).toBe("until Sun 09:00");
  // The same day of another month is another day.
  expect(said(new Date(2027, 0, 26, 15, 40))).toBe("until Tue 15:40");
  expect(silenceUntil(null, now)).toBe("until turned on again");
  // The trigger's own.
  const short = (at: Date) => silenceShort(at.getTime(), now);
  expect(short(new Date(2026, 11, 26, 15, 40))).toBe("15:40");
  expect(short(new Date(2026, 11, 27, 9, 0))).toBe("Sun");
  expect(silenceShort(null)).toBe("");
  expect(silenceShort(Date.now())).toMatch(/^\d\d:\d\d$/);
  expect(silenceUntil(Date.now())).toMatch(/^until \d\d:\d\d$/);
});

test("each host's silences are its own; a new link or service starts without any", () => {
  const silence = (until_ms: number | null) => ({ until_ms, except_actions: true });
  const link = (state: string) =>
    apply({ type: "host_link", host: "gpu", state, reason: "gone", retry_secs: 1 } as never);
  link("connected");
  apply({ type: "silences", spaces: { default: silence(null) } });
  apply({ type: "silences", spaces: { default: silence(9) }, host: "gpu" } as ServiceMessage);
  expect(silencedSpaces(useHive.getState())).toEqual({
    [silenceKey(null, "default")]: null,
    [silenceKey("gpu", "default")]: 9,
  });
  // Shown, they are the store's own.
  showHost("gpu");
  expect(useHive.getState().silences).toEqual({ default: silence(9) });
  // Its link lost keeps what was known; back, its service says them anew, when it has some.
  link("reconnecting");
  expect(useHive.getState().silences).toEqual({ default: silence(9) });
  link("connected");
  expect(silencedSpaces(useHive.getState())).toEqual({ [silenceKey(null, "default")]: null });
  showHost(null);
  apply({ type: "welcome", version: "0.1.0", distro: null });
  expect(silencedSpaces(useHive.getState())).toEqual({});
});

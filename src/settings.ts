import type { Settings } from "./protocol";
import { openModal, useHive } from "./store";
import { transport } from "./transport";

// Settings' sections, and the changes made there or anywhere else as they go to the service.

/** How long typing in a text or number field must pause before the settings are saved. */
export const SAVE_DELAY_MS = 400;

export const SECTIONS = [
  "Terminal",
  "Appearance",
  "Notifications",
  "Agents",
  "Accounts",
  "Hosts",
  "Sharing",
  "Worktrees",
  "Projects",
  "Code intelligence",
  "Plugins",
  "Keyboard",
  "About",
] as const;
export type Section = (typeof SECTIONS)[number];

/** Opens Settings on `section` (27.8: the status bar's hosts popover opens Hosts). */
export function openSettings(section: Section): void {
  openModal("settings");
  useHive.setState({ settingsSection: section });
}

/**
 * Changes made while a save waits for its answer, sent together once it arrives, and requests
 * answered by the settings too (22.3), each sent alone in its turn.
 */
const queued: (((next: Settings) => void) | { request: () => Promise<void> })[] = [];

/**
 * Sends the whole settings with `change` made to the ones stored (#37: the service checks). One
 * save at a time (9.24): the next one waits for the answer and builds on it, so a quick second
 * save cannot undo the first.
 */
export function saveSettings(change: (next: Settings) => void): void {
  queued.push(change);
  if (!useHive.getState().settingsPending) send();
}

/**
 * Sends `request`, answered by `settings` or `settings_failed` (22.3: an account made or
 * removed by the service), in turn with the saves: a save after it builds on its answer.
 */
export function requestSettings(request: () => Promise<void>): void {
  queued.push({ request });
  if (!useHive.getState().settingsPending) send();
}

function send(): void {
  useHive.setState({ settingsPending: true });
  const first = queued[0];
  if (typeof first === "object") {
    queued.shift();
    sentLast = null;
    void first.request();
    return;
  }
  put(useHive.getState().settings);
}

/** The settings sent last; null when a request was (what its answer holds is not known). */
let sentLast: Settings | null = null;

/** Sends `base` with the changes that wait made to it, up to a request. */
function put(base: Settings): void {
  const next = structuredClone(base);
  while (typeof queued[0] === "function") (queued.shift() as (next: Settings) => void)(next);
  sentLast = next;
  void transport.setSettings(next);
}

useHive.subscribe((s, before) => {
  if (before.settingsPending && !s.settingsPending && queued.length > 0) send();
});

/** The fields whose text waits for the typing to pause, by id, each with what saves it now. */
export const typing = new Map<string, () => void>();

/**
 * The window is about to close (37.21): sends what was typed and not saved yet, and the saves that
 * wait for an answer, which nobody will hear: built on the settings sent last. After a request
 * (an account being made) they are not sent: they would undo what it makes.
 */
export function saveNow(): void {
  for (const save of [...typing.values()]) save();
  if (sentLast && typeof queued[0] === "function") put(sentLast);
}

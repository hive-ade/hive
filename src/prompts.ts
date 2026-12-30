import type { Text } from "@codemirror/state";
import type { HostMessage } from "./protocol";
import { type HiveState, makeRoom, useHive, withNotice } from "./store";
import { inPromptPlace, type PromptRef, type PromptTab, samePrompt, shownPane } from "./tabs";
import { transport } from "./transport";
import { toText } from "./viewer/buffer";

// Claude's prompts open in Hive (38.11): its Ctrl+G waits, in an agent's terminal, for the tab the
// app shows here to close. The service has Claude's file; what is typed is sent to it as it is
// typed, so the file has it whatever ends first. A prompt is kept only in memory, and nothing here
// ever writes to the terminal.

/** The most characters of a prompt: no more than the service's bytes (`PROMPT_LIMIT`). */
export const PROMPT_LIMIT = 512 * 1024;

/**
 * The most prompts kept of one host (null: this Mac), whose service has at most 16 open. Past it the
 * oldest that Claude no longer waits for goes, never one with text typed here; with none to go, the
 * new one is not shown.
 */
const MOST = 32;

const TOO_LONG = "This prompt is over 512 KiB and is not saved: shorten it.";

/** How long after the last key the text is sent. */
export const SEND_MS = 300;

export type PromptMessage = Extract<
  HostMessage,
  { type: "prompt_opened" | "prompt_closed" | "prompt_ended" | "prompt_failed" }
>;

export const isPromptMessage = (m: HostMessage): m is PromptMessage => m.type.startsWith("prompt_");

const keyOf = (ref: PromptRef) => `${ref.host ?? ""}\n${ref.prompt}`;

/** The prompts discarded while their service could not be reached: given up once it opens them again. */
const givenUp = new Set<string>();

/** The text of `p` as it goes to the service. */
export const promptText = (p: PromptTab) => p.doc.toString();

/** Whether the user typed in `p`: its text is not the one it came with. */
export const typedIn = (p: PromptTab) => !p.doc.eq(p.original);

/**
 * The prompts whose text the app's end loses: this Mac's typed in, as the terminals end with it, and
 * those typed in that no service has. A remote's open one waits there, and the file of one that ended
 * may have its last text.
 */
export const promptsAtStake = (s: HiveState): PromptTab[] =>
  s.prompts.filter((p) => {
    if (!typedIn(p)) return false;
    if (p.ended) return !p.saved?.eq(p.doc);
    return p.host === null || p.away || p.error !== null;
  });

/** `prompts` with `change` made to `ref`'s. */
const patched = (s: HiveState, ref: PromptRef, change: Partial<PromptTab>) => ({
  prompts: s.prompts.map((p) => (samePrompt(p, ref) ? { ...p, ...change } : p)),
});

/** The store after a prompt's message, of any host: a prompt is no host's own data (`tabs`). */
export function prompted(s: HiveState, m: PromptMessage): Partial<HiveState> {
  const ref: PromptRef = { prompt: m.prompt, host: m.host ?? null };
  const known = s.prompts.find((p) => samePrompt(p, ref));
  if (m.type === "prompt_closed") return dropped(s, ref);
  if (m.type === "prompt_failed") return patched(s, ref, { error: m.message, saved: null });
  if (m.type === "prompt_ended") {
    // Said again, it answers a text sent after the end.
    return patched(s, ref, { ended: true, away: false, ...(known?.ended && { saved: null }) });
  }
  // Shown again by its service (a link that came back): what was typed here is the newer.
  const saved = toText(m.content);
  if (known) return patched(s, ref, { ended: false, away: false, error: null, saved });
  if (givenUp.has(keyOf(ref))) return {};
  const kept = s.prompts.filter((p) => p.host === ref.host);
  const old = kept.length < MOST ? undefined : kept.find((p) => p.ended && !typedIn(p));
  if (kept.length >= MOST && !old) return {};
  const terminal = m.channel;
  const cwd = s.tabs.find((t) => t.id === terminal)?.cwd ?? "";
  const worktree = s.terminals[terminal]?.worktree ?? cwd;
  const as = { original: saved, doc: saved, saved, ended: false, away: false, error: null };
  const tab: PromptTab = { ...ref, terminal, worktree, ...as };
  const prompts = [...s.prompts.filter((p) => p !== old), tab];
  // Over its agent's terminal when that is what the user looks at; never over anything else.
  return shownPane(s) === terminal ? { prompts, openView: ref, ...makeRoom(s) } : { prompts };
}

/** The store without `ref`'s tab; its agent's terminal shows again when it was shown. */
function dropped(s: HiveState, ref: PromptRef): Partial<HiveState> {
  const found = s.prompts.find((p) => samePrompt(p, ref));
  if (!found) return {};
  const prompts = s.prompts.filter((p) => p !== found);
  if (!s.openView || !("prompt" in s.openView) || !samePrompt(s.openView, ref)) return { prompts };
  const back = s.tabs.some((t) => t.id === found.terminal) && inPromptPlace(s, found);
  const shown = back ? { activeTab: found.terminal, fileShown: false } : {};
  return { prompts, openView: null, ...shown };
}

/** The prompts once this Mac's service is gone, and every `hive edit` of its with it. */
export const serviceGone = (s: HiveState): PromptTab[] =>
  s.prompts.map((p) => (p.host === null ? { ...p, ended: true, away: false } : p));

/** The prompts once `host`'s link is up, or down: those open there may wait still. */
export const hostReached = (s: HiveState, host: string, up: boolean): PromptTab[] =>
  s.prompts.map((p) =>
    // What was sent last may not have arrived: only the service, opening it again, says what did.
    p.host === host && !p.ended && p.away === up ? { ...p, away: !up, saved: null } : p,
  );

/**
 * The prompts once `host` is removed: gone with it, but for those typed in, which nothing else may
 * have. They stay, no host's, until closed.
 */
export const hostRemoved = (s: HiveState, host: string): PromptTab[] =>
  s.prompts.flatMap((p) => {
    if (p.host !== host) return [p];
    if (!typedIn(p)) return [];
    const prompt = `${host}\n${p.prompt}`;
    return [{ ...p, prompt, host: null, terminal: -1, worktree: "", ended: true, away: false }];
  });

/** Shows the prompt's tab over the bar's own. */
export const showPrompt = ({ prompt, host }: PromptRef) =>
  useHive.setState((s) => ({ openView: { prompt, host }, ...makeRoom(s) }));

const find = (ref: PromptRef) => useHive.getState().prompts.find((p) => samePrompt(p, ref));

/** Each prompt's send still to come, by its host and id. */
const waiting = new Map<string, { ref: PromptRef; timer: ReturnType<typeof setTimeout> }>();

/** Forgets `ref`'s send still to come; whether there was one. */
function unsent(ref: PromptRef): boolean {
  clearTimeout(waiting.get(keyOf(ref))?.timer);
  return waiting.delete(keyOf(ref));
}

/** What cannot be reached while `p` is `away`. */
export const promptService = (p: PromptRef) => p.host ?? "Hive's service";

/** Its service cannot be reached: the text is kept, and sent once it is back (`promptAgain`). */
const lost = (ref: PromptRef) => () => useHive.setState((s) => patched(s, ref, { away: true }));

/** Whether `p` can be saved, saying so in its tab when it is too long. */
function fits(p: PromptTab): boolean {
  if (p.doc.length <= PROMPT_LIMIT) return true;
  useHive.setState((s) => patched(s, p, { error: TOO_LONG }));
  return false;
}

/** Sends the text of `ref` as typed so far. */
function send(ref: PromptRef): void {
  const p = find(ref);
  if (!p || p.ended || !fits(p)) return;
  const { doc } = p;
  const sent = () =>
    useHive.setState((s) => (find(ref)?.saved ? patched(s, ref, { saved: doc }) : {}));
  transport.setPrompt(p.prompt, promptText(p), p.host).then(sent, lost(ref));
}

/** The text of `ref` is now `doc`: sent shortly after the last change. */
export function promptTyped(ref: PromptRef, doc: Text): void {
  useHive.setState((s) => patched(s, ref, { doc, error: null }));
  sendSoon(ref);
}

function sendSoon(ref: PromptRef): void {
  unsent(ref);
  waiting.set(keyOf(ref), { ref, timer: setTimeout(sendNow, SEND_MS, ref) });
}

/** Sends what is typed and not sent yet, at once. */
export function sendNow(ref: PromptRef): void {
  if (unsent(ref)) send(ref);
}

/** Every prompt's: the page goes (a reload, the app quitting). */
export function sendAll(): void {
  for (const { ref } of [...waiting.values()]) sendNow(ref);
}
window.addEventListener("pagehide", sendAll);

/**
 * After message `m`, what is typed goes to a service that is back: a prompt it opened again gets what
 * was typed since, and a host linked again every one open here, which it says when none waits for it.
 * One it opened past the most kept, or that was discarded meanwhile, is given back to Claude as it came: nothing shows it.
 */
export function promptAgain(m: HostMessage): void {
  if (m.type === "host_link" && m.state === "connected") {
    for (const p of useHive.getState().prompts) if (p.host === m.host && !p.ended) sendSoon(p);
  }
  if (m.type !== "prompt_opened") return;
  const host = m.host ?? null;
  const p = find({ prompt: m.prompt, host });
  const gone = () => void givenUp.delete(keyOf({ prompt: m.prompt, host }));
  if (!p) void transport.closePrompt(m.prompt, null, host).then(gone, () => {});
  else if (promptText(p) !== m.content) sendSoon(p);
}

/**
 * Closes the prompt's tab: Claude goes on with its text, or, `discard`, with the one it came with.
 * The tab goes once the service saved it. One that Claude no longer waits for just closes. While its
 * service cannot be reached it stays, saying so: the text is only here; `discard` gives it up.
 */
export function closePrompt(ref: PromptRef, discard = false): void {
  const p = find(ref);
  if (!p) return;
  unsent(ref);
  if (p.away && discard) givenUp.add(keyOf(ref));
  if (p.ended || (p.away && discard)) useHive.setState((s) => dropped(s, ref));
  else if (discard || fits(p))
    transport.closePrompt(p.prompt, discard ? null : promptText(p), p.host).catch(() => {
      lost(ref)();
      const why = `Prompt not closed: ${promptService(p)} cannot be reached. Its text is kept in its tab.`;
      useHive.setState((s) => withNotice(s, "error", why));
    });
}

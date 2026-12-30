import type { Text } from "@codemirror/state";
import type { HostMessage } from "./protocol";
import { type HiveState, makeRoom, useHive } from "./store";
import { inPromptPlace, type PromptRef, type PromptTab, samePrompt, shownPane } from "./tabs";
import { transport } from "./transport";
import { toText } from "./viewer/buffer";

// Claude's prompts open in Hive (38.11): its Ctrl+G waits, in an agent's terminal, for the tab the
// app shows here to close. The service has Claude's file; what is typed is sent to it as it is
// typed, so the file has it whatever ends first. A prompt is kept only in memory, and nothing here
// ever writes to the terminal.

/** The most characters of a prompt: no more than the service's bytes (`PROMPT_LIMIT`). */
export const PROMPT_LIMIT = 512 * 1024;

/** The most prompts kept: past it the oldest that Claude no longer waits for goes. */
const MOST = 32;

const TOO_LONG = "This prompt is over 512 KiB and is not saved: shorten it.";

/** How long after the last key the text is sent. */
export const SEND_MS = 300;

export type PromptMessage = Extract<
  HostMessage,
  { type: "prompt_opened" | "prompt_closed" | "prompt_ended" | "prompt_failed" }
>;

export const isPromptMessage = (m: HostMessage): m is PromptMessage => m.type.startsWith("prompt_");

/** The text of `p` as it goes to the service. */
export const promptText = (p: PromptTab) => p.doc.toString();

/** `prompts` with `change` made to `ref`'s. */
const patched = (s: HiveState, ref: PromptRef, change: Partial<PromptTab>) => ({
  prompts: s.prompts.map((p) => (samePrompt(p, ref) ? { ...p, ...change } : p)),
});

/** The store after a prompt's message, of any host: a prompt is no host's own data (`tabs`). */
export function prompted(s: HiveState, m: PromptMessage): Partial<HiveState> {
  const ref: PromptRef = { prompt: m.prompt, host: m.host ?? null };
  const known = s.prompts.find((p) => samePrompt(p, ref));
  if (m.type === "prompt_closed") return dropped(s, ref);
  if (m.type === "prompt_ended") return patched(s, ref, { ended: true });
  if (m.type === "prompt_failed") return patched(s, ref, { error: m.message });
  // Shown again by its service (a link that came back): what was typed here is the newer.
  if (known) return patched(s, ref, { ended: false });
  const terminal = m.channel;
  const cwd = s.tabs.find((t) => t.id === terminal)?.cwd ?? "";
  const worktree = s.terminals[terminal]?.worktree ?? cwd;
  const doc = toText(m.content);
  const tab: PromptTab = { ...ref, terminal, worktree, doc, ended: false, error: null };
  const old = s.prompts.length < MOST ? undefined : s.prompts.find((p) => p.ended);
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

/** Shows the prompt's tab over the bar's own. */
export const showPrompt = ({ prompt, host }: PromptRef) =>
  useHive.setState((s) => ({ openView: { prompt, host }, ...makeRoom(s) }));

const find = (ref: PromptRef) => useHive.getState().prompts.find((p) => samePrompt(p, ref));

/** Each prompt's send still to come, by its host and id. */
const waiting = new Map<string, { ref: PromptRef; timer: ReturnType<typeof setTimeout> }>();
const keyOf = (ref: PromptRef) => `${ref.host ?? ""}\n${ref.prompt}`;

/** Forgets `ref`'s send still to come; whether there was one. */
function unsent(ref: PromptRef): boolean {
  clearTimeout(waiting.get(keyOf(ref))?.timer);
  return waiting.delete(keyOf(ref));
}

/**
 * Its service cannot be reached: nothing takes the text now. The service says again that the
 * prompt is open once the link is back.
 */
const lost = (ref: PromptRef) => () => useHive.setState((s) => patched(s, ref, { ended: true }));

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
  transport.setPrompt(p.prompt, promptText(p), p.host).catch(lost(ref));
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

/** `prompt_opened` of a prompt already here: the service gets what was typed since. */
export function promptAgain(m: HostMessage): void {
  if (m.type !== "prompt_opened") return;
  const p = find({ prompt: m.prompt, host: m.host ?? null });
  if (p && promptText(p) !== m.content) sendSoon(p);
}

/**
 * Closes the prompt's tab: Claude goes on with its text, or, `discard`, with the one it came with.
 * The tab goes once the service saved it. One that Claude no longer waits for just closes.
 */
export function closePrompt(ref: PromptRef, discard = false): void {
  const p = find(ref);
  if (!p) return;
  unsent(ref);
  if (p.ended) useHive.setState((s) => dropped(s, ref));
  else if (discard || fits(p))
    transport.closePrompt(p.prompt, discard ? null : promptText(p), p.host).catch(lost(ref));
}

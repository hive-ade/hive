import { noLongerWaits, noteAgent, notePull, onlyWaiting } from "./away";
import { agentHost, spaceLabel } from "./hosts";
import { enterSpace } from "./jumps";
import type {
  AgentState,
  AgentStatus,
  BackgroundStatus,
  HostMessage,
  Mention,
  ServiceMessage,
} from "./protocol";
import { goToAgent } from "./shortcuts";
import {
  type AgentAlert,
  activateTab,
  addToInbox,
  endRestore,
  everyHost,
  findWorktree,
  type HiveState,
  hostView,
  linkDown,
  owner,
  select,
  setOpenFile,
  showHost,
  showPanelView,
  spaceOf,
  useHive,
} from "./store";
import { transport } from "./transport";
import { usageAlertText } from "./usage";
import { isMac } from "./window";

// Presentation of the alerts the service decided (hive.md item 5, 2.4, 13.4, #37): a tone and
// an inbox item for each `agent_state` with an `alert`, and an OS notification when the service
// says `notify` (the agent is not in view of the focused window). One it calls `quiet` (its space
// is silenced, 36.15, or another agent stopped by the same cause alerted just before, 36.11) is
// the inbox item alone. Nothing here computes a state or a transition.

/** What an alert says after the agent's name; "finished" when it finished. */
const ALERT_TEXT: Partial<Record<AgentState, string>> = {
  waiting_permission: "is waiting for permission",
  waiting_plan: "is waiting for plan approval",
  waiting_answer: "is waiting for your answer",
  waiting_you: "is waiting for you",
  error: "failed",
};
/** Agents changing within this window share one tone. */
export const TONE_GAP_MS = 500;

let lastTone = Number.NEGATIVE_INFINITY;
let audio: AudioContext | undefined;

/**
 * The alert tone at `volume` percent. On macOS the app plays it (17.19): App Nap throttles a
 * hidden webview, so its own tone could come late or not at all; the webview's is the fallback.
 */
function tone(volume: number): void {
  if (isMac()) transport.playTone(volume).catch(() => webTone(volume));
  else webTone(volume);
}

/**
 * A short synthesized beep at `volume` percent; no audio file. The context is suspended when
 * the beep ends, so it does not keep the audio thread running between alerts.
 */
function webTone(volume: number): void {
  audio ??= new AudioContext();
  void audio.resume();
  const t = audio.currentTime;
  const osc = audio.createOscillator();
  const gain = audio.createGain();
  osc.frequency.value = 880;
  gain.gain.setValueAtTime((0.15 * volume) / 100, t);
  gain.gain.exponentialRampToValueAtTime(0.001, t + 0.2);
  osc.connect(gain).connect(audio.destination);
  osc.onended = () => void audio?.suspend();
  osc.start(t);
  osc.stop(t + 0.2);
}

/**
 * "space · project · worktree" for the agent, as far as the service placed it; the space is
 * named only when there are several (6.14: agents of every space alert).
 */
export function agentPlace(s: HiveState, id: string): string {
  const view = hostView(s, agentHost(id));
  const agent = view.agents[id];
  const project = agent?.project ? view.projects?.[agent.project] : undefined;
  const worktree = project?.worktrees.find((w) => w.id === agent?.worktree);
  return [spaceName(s, id), project?.name, worktree?.name].filter(Boolean).join(" · ");
}

/**
 * The name of the agent's space, only when there are several (6.14); a remote's always names
 * its host (26.18): "Work · gpu-box".
 */
export function spaceName(s: HiveState, id: string): string | undefined {
  const host = agentHost(id);
  const view = hostView(s, host);
  if ((view.spaces?.length ?? 0) < 2 && host === null) return undefined;
  return spaceLabel(spaceOf(view, view.agents[id]?.project ?? null), host) || undefined;
}

type AgentStateMessage = Extract<ServiceMessage, { type: "agent_state" }>;

/** An alert's text: the OS notification's and, its title, the inbox item's. */
export type AlertText = { agent: string; title: string; body: string };

/**
 * The text of an `agent_state` with an alert: the title names the agent (its title, else
 * "Claude") and what happened ("fix login finished"); the body is where it is.
 */
export function alertText(s: HiveState, message: AgentStateMessage): AlertText {
  const { id, state, alert } = message;
  // A reminder of a resumed session, idle, alerts too (36.9).
  const what = alert === "finished" ? "finished" : (ALERT_TEXT[state] ?? ALERT_TEXT.waiting_you);
  const title = `${everyHost(s).agentTitles[id] ?? "Claude"} ${what}`;
  return { agent: id, title, body: agentPlace(s, id) };
}

/** What the bell keeps of an `agent_state` that alerts. */
function agentAlert(s: HiveState, m: AgentStateMessage & { host?: string }, at: number) {
  const host = m.host === undefined ? {} : { host: m.host };
  const stop = m.stop ? { stop: m.stop } : {};
  const { title: text } = alertText(s, m);
  const item = { agent: m.id, state: m.state, at, text, space: spaceName(s, m.id) };
  return { ...item, ...stop, ...host } satisfies AgentAlert;
}

/** Forgets when the last tone was (tests). */
export const forgetTone = () => {
  lastTone = Number.NEGATIVE_INFINITY;
};

/** The tone, at most one per `TONE_GAP_MS`. */
function toneAt(s: HiveState, now: number): void {
  const volume = s.settings.notifications.volume;
  if (volume > 0 && now - lastTone >= TONE_GAP_MS) {
    lastTone = now;
    tone(volume);
  }
}

/**
 * Presents a message's alert. The service sets `alert` only on the message whose state changed,
 * never on an agent's first state, the snapshot after `welcome` or an interrupt; it sends a
 * terminal's alerts (17.25) only when they alert.
 */
export function notify(
  message: HostMessage,
  s: HiveState = useHive.getState(),
  now = performance.now(),
  wall = Date.now(),
): void {
  if (message.type === "host_link") {
    linkChanged(s, message, wall);
    return;
  }
  if (message.type === "usage_alert") {
    usageAlert(message, wall);
    return;
  }
  if (message.type === "pull_ended") {
    offerRemoval(s, message, wall);
    return;
  }
  if (message.type === "mentions") {
    mentioned(s, message, now);
    return;
  }
  // A new service: its list comes again, first.
  if (message.type === "welcome") forgetHostMentions(message.host);
  if (message.type === "command_finished" || message.type === "terminal_notification") {
    const text = terminalAlertText(s, message);
    const failed = message.type === "command_finished" && !!message.exit;
    const host = message.host === undefined ? {} : { host: message.host };
    addToInbox({ terminal: message.channel, failed, at: wall, text: text.inbox, ...host });
    if (message.quiet) return;
    toneAt(s, now);
    const notifies = message.type === "command_finished" || message.notify;
    if (notifies) void transport.showNotification(text.title, text.body, text.agent);
    return;
  }
  if (message.type === "background_finished") {
    backgroundFinished(s, message, now, wall);
    return;
  }
  if (message.type === "rule_alert") {
    ruleMet(s, message, now, wall);
    return;
  }
  if (message.type === "agent_removed") noLongerWaits(message.id);
  if (message.type !== "agent_state") return;
  // Right after a reattach, the host's summary stands for its alerts (`summarize`), and says who
  // still waits: a shared one tells no agent pending until it has this app's `alert_for` (29.16).
  const settles = message.host !== undefined && settling.has(message.host);
  if (!message.pending && !settles) noLongerWaits(message.id);
  if (!message.alert) return;
  const item = agentAlert(s, message, wall);
  const all = everyHost(s);
  if (all.agents[message.id]) noteAgent(item, message, all.agentStates[message.id]?.state);
  if (settles) return;
  addToInbox(item);
  if (message.quiet) return;
  toneAt(s, now);
  if (!message.notify) return;
  const text = alertText(s, message);
  void transport.showNotification(text.title, text.body, text.agent);
}

/**
 * The mentions each host's app was told of since its link last came up, by host (29.17): one
 * an edit gave back (its id again) alerts no more.
 */
const knownMentions = new Map<string, Set<string>>();

/** Characters a mention's file name never shows (29.17): control and bidirectional ones. */
const UNSHOWN = /[\p{Cc}\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/gu;
/** The most characters of a mention's file name shown. */
export const MENTION_FILE_CHARS = 200;

/** A mention's file name as shown: without control or bidi characters, cut short. */
export const mentionFile = (file: string) =>
  Array.from(file.replace(UNSHOWN, "")).slice(0, MENTION_FILE_CHARS).join("");

/** The most characters of a mention's author shown: a display name's. */
export const MENTION_BY_CHARS = 40;

/** A mention's author as shown: cleaned as its file name, cut at a display name's length. */
export const mentionBy = (by: string) =>
  Array.from(by.replace(UNSHOWN, "")).slice(0, MENTION_BY_CHARS).join("");

/** What a mention says (29.17): "bob mentioned you in src/x.rs:12". */
export const mentionText = (m: Mention) =>
  `${mentionBy(m.by)} mentioned you in ${mentionFile(m.file)}:${m.line}`;

/** What an OS notification of a mention carries as its `agent`, so its click finds it. */
const MENTION_CLICK = "mention:";

/**
 * A host's mentions of the user came (29.17): the bell's inbox lists them as the service keeps
 * them. One new and unread since the host's first list (after its link came up) plays the tone
 * and shows an OS notification (#5), except while Hive's window has the focus and the comment's
 * file is shown on its host, or its space is silenced (`quiet`, 36.15).
 */
function mentioned(s: HiveState, m: Extract<HostMessage, { type: "mentions" }>, now: number) {
  const key = m.host ?? "";
  const known = knownMentions.get(key);
  knownMentions.set(key, new Set([...(known ?? []), ...m.items.map((item) => item.id)]));
  if (!known) return;
  const fresh = m.items.filter((item) => !item.read && !known.has(item.id));
  const inView = (item: Mention) =>
    s.focused &&
    (s.host ?? "") === key &&
    s.fileShown &&
    s.openFile?.worktree === item.worktree &&
    s.openFile.path === item.file;
  const first = fresh.find((item) => !item.quiet && !inView(item));
  if (!first) return;
  toneAt(s, now);
  const place = m.host === undefined ? "" : ` on ${m.host}`;
  const where = [key, first.worktree, first.file, first.line].join("\n");
  void transport.showNotification(
    `${mentionBy(first.by)} mentioned you`,
    `${mentionFile(first.file)}:${first.line}${place}`,
    `${MENTION_CLICK}${where}`,
  );
}

/** A host's link came up again, or went (29.17): its next list is its first. */
export const forgetHostMentions = (host: string | undefined) => knownMentions.delete(host ?? "");

/** Forgets the mentions known (tests). */
export const forgetMentions = () => knownMentions.clear();

/**
 * Goes to a mention's comment (29.17): its host, its worktree selected (its space with it, as
 * for an agent), its file at its line, and the Comments view.
 */
export function goToMention(host: string | null, worktree: string, file: string, line: number) {
  endRestore();
  showHost(host);
  const s = useHive.getState();
  const project = owner(s.projects, worktree);
  const space = spaceOf(s, project?.id ?? null);
  enterSpace(space?.id);
  if (findWorktree(s.projects, worktree)) select(worktree);
  setOpenFile({ worktree, path: file }, false, line);
  showPanelView("comments");
}

type BackgroundFinished = Extract<ServiceMessage, { type: "background_finished" }>;

/**
 * One of an agent's background commands ended (28.8): an inbox item on its terminal (a click shows
 * it), red when the service says it `failed`. Only a failure plays the tone, and shows an OS
 * notification when the service says `notify`; any other end is quiet, since Claude's own turn
 * that it wakes alerts as usual.
 */
function backgroundFinished(
  s: HiveState,
  m: BackgroundFinished & { host?: string },
  now: number,
  wall: number,
): void {
  const text = backgroundText(s, m);
  const failed = m.alert === "failed";
  const host = m.host === undefined ? {} : { host: m.host };
  addToInbox({ terminal: m.channel, failed, at: wall, text: text.title, ...host });
  if (!failed || m.quiet) return;
  toneAt(s, now);
  if (!m.notify) return;
  // The OS keeps its notifications (Notification Center), and a command line may hold a secret:
  // the notification names the command by its description only.
  const shown = backgroundText(s, { ...m, command: "" });
  void transport.showNotification(shown.title, shown.body, shown.agent);
}

/**
 * An agent met one of the user's own alert rules (37.9): a row of the bell, which waits for
 * nothing, with the tone and an OS notification (a click goes to the agent) when the service says
 * so. It names the rule and the agent only: neither the service nor this knows more to say.
 */
function ruleMet(
  s: HiveState,
  m: Extract<ServiceMessage, { type: "rule_alert" }> & { host?: string },
  now: number,
  wall: number,
): void {
  const text = `${everyHost(s).agentTitles[m.id] ?? "Claude"} matched “${m.rule}”`;
  const host = m.host === undefined ? {} : { host: m.host };
  addToInbox({ ruled: m.id, at: wall, text, space: spaceName(s, m.id), ...host });
  if (m.tone) toneAt(s, now);
  if (m.notify) void transport.showNotification(text, agentPlace(s, m.id), m.id);
}

/** How a background command that did not fail ended, in its alert (28.8). */
const NEUTRAL_END: Record<BackgroundStatus, string> = {
  completed: "finished",
  failed: "failed",
  stopped: "stopped",
  unknown: "ended",
};

/**
 * A background command's alert text (28.8): "Background command failed (exit 3): Build" (its
 * description, else its command line), body "<terminal> · after 12s".
 */
export function backgroundText(s: HiveState, m: BackgroundFinished): AlertText {
  const what = m.kind === "monitor" ? "Monitor" : "Background command";
  const code = m.exit !== null && m.exit !== 0 ? ` (exit ${m.exit})` : "";
  // Only a known success says it finished; an end Claude Code gave no result for is neutral.
  const how = m.alert === "failed" ? `failed${code}` : NEUTRAL_END[m.status];
  const named = m.description || m.command;
  const title = named ? `${what} ${how}: ${named}` : `${what} ${how}`;
  const body = `${terminalName(s, m.channel)} · after ${duration(m.secs)}`;
  return { agent: `${TERMINAL_CLICK}${m.channel}`, title, body };
}

type PullEnded = Extract<ServiceMessage, { type: "pull_ended" }>;

/**
 * A worktree's pull request merged or closed (17.27): an inbox item offering to remove the
 * worktree ("#12 merged: remove fix-login?"), naming its project (and space, when there are
 * several). No tone and no OS notification: nothing waits on the user.
 */
function offerRemoval(s: HiveState, m: PullEnded & { host?: string }, wall: number): void {
  const host = m.host ?? null;
  const view = hostView(s, host);
  const project = view.projects?.[m.project];
  const worktree = project?.worktrees.find((w) => w.id === m.worktree);
  const several = (view.spaces?.length ?? 0) > 1 || host !== null;
  const space = several ? spaceLabel(spaceOf(view, m.project), host) : undefined;
  const item = {
    offer: { worktree: m.worktree, number: m.number, title: m.title, state: m.state },
    at: wall,
    text: `#${m.number} ${m.state}: remove ${worktree?.name ?? "its worktree"}?`,
    space: [space, project?.name].filter(Boolean).join(" · ") || undefined,
    ...(m.host === undefined ? {} : { host: m.host }),
  };
  addToInbox(item);
  notePull(item);
}

/**
 * A window of the account's usage reached 80% or 95% (17.23; the service sends it once per
 * threshold and window): an inbox item and an OS notification, focused or not, with no agent
 * (a click only brings the window up) and no tone.
 */
function usageAlert(message: Extract<ServiceMessage, { type: "usage_alert" }>, wall: number) {
  const text = usageAlertText(message);
  addToInbox({ agent: null, state: null, at: wall, text: text.title });
  void transport.showNotification(text.title, text.body, "");
}

/** What a terminal's OS notification carries as its `agent`, so its click finds the terminal. */
const TERMINAL_CLICK = "terminal:";

/**
 * A terminal's name in its alerts: its worktree's, else its folder's; a remote's names its host
 * (26.18): "train-run on gpu-box".
 */
export function terminalName(s: HiveState, channel: number): string {
  const terminal = s.terminals[channel];
  const host = terminal?.host ?? null;
  const worktree = findWorktree(hostView(s, host).projects, terminal?.worktree ?? null);
  const cwd = s.tabs.find((t) => t.id === channel)?.cwd ?? "";
  const name = worktree?.name ?? (cwd.slice(cwd.lastIndexOf("/") + 1) || "Terminal");
  return host === null ? name : `${name} on ${host}`;
}

/** "12s", "3m 4s", "1h 2m": how long a command ran. */
export function duration(secs: number): string {
  if (secs < 60) return `${secs}s`;
  if (secs < 3600) return `${Math.floor(secs / 60)}m ${secs % 60}s`;
  return `${Math.floor(secs / 3600)}h ${Math.floor(secs / 60) % 60}m`;
}

type TerminalAlert = Extract<
  ServiceMessage,
  { type: "command_finished" } | { type: "terminal_notification" }
>;

/**
 * A terminal alert's text (17.25): the OS notification's title and body, and the inbox item's.
 * A long command says how it ended and how long it ran. A program's notification is titled with
 * the terminal's name, never the program's own title, so a program cannot pass its text off as
 * Hive's (an agent's alert); its title and body follow ("make — done").
 */
export function terminalAlertText(s: HiveState, m: TerminalAlert): AlertText & { inbox: string } {
  const name = terminalName(s, m.channel);
  const agent = `${TERMINAL_CLICK}${m.channel}`;
  if (m.type === "command_finished") {
    const how = m.exit ? `Command failed (exit ${m.exit})` : "Command finished";
    const title = `${how} in ${name}`;
    const body = `after ${duration(m.secs)}`;
    return { agent, title, body, inbox: `${title} ${body}` };
  }
  const body = [m.title, m.body].filter((part) => part).join(" — ");
  const inbox = body ? `${name}: ${body}` : name;
  return { agent, title: name, body, inbox };
}

/**
 * A click on an OS notification (13.5): goes to its agent as an inbox item does, switching
 * space when needed, or shows its terminal (17.25). One whose agent or terminal is gone changes
 * nothing; the app side already brought the window up.
 */
export function goToClicked(id: string): void {
  if (id.startsWith(MENTION_CLICK)) {
    const [host = "", worktree = "", file = "", line = "0"] = id
      .slice(MENTION_CLICK.length)
      .split("\n");
    goToMention(host === "" ? null : host, worktree, file, Number(line));
    return;
  }
  const s = useHive.getState();
  const agent = everyHost(s).agents[id];
  const tab = s.tabs.find((t) => `${TERMINAL_CLICK}${t.id}` === id);
  if (agent) goToAgent(agent);
  else if (tab) activateTab(tab);
}

/** How long after a reattach a host's alerts wait for its one summary (26.18). */
export const SUMMARY_MS = 1500;

/**
 * The hosts just reattached (26.18), each with what was pending on it when its link was last
 * up: their alerts wait for `summarize`.
 */
const settling = new Map<string, Map<string, AgentState>>();
/** The hosts whose link was ever up: a later `connected` is a reattach. */
const linked = new Set<string>();

/** "2 agents waiting on gpu-box". */
const waitingOn = (agents: number, host: string) =>
  `${agents === 1 ? "1 agent" : `${agents} agents`} waiting on ${host}`;

/** What `host`'s pending agents wait for, by key, as the store last heard. */
function pendingOn(s: HiveState, host: string): Map<string, AgentState> {
  const view = hostView(s, host);
  return new Map(
    Object.entries(view.agentStates).flatMap(([id, status]) =>
      status.pending && view.agents[id] ? [[id, status.state]] : [],
    ),
  );
}

/**
 * A remote host's link changed (26.17): once welcomed again, its alerts missed while it was
 * down come as one summary after `SUMMARY_MS` ("2 agents waiting on gpu-box"), not a burst.
 */
function linkChanged(s: HiveState, m: Extract<HostMessage, { type: "host_link" }>, wall: number) {
  if (m.state === "removed") {
    linked.delete(m.host);
    settling.delete(m.host);
    forgetHostMentions(m.host);
    return;
  }
  if (m.state !== "connected" || s.links[m.host]?.state === "connected") return;
  forgetHostMentions(m.host);
  if (!linked.has(m.host)) {
    linked.add(m.host);
    return;
  }
  settling.set(m.host, pendingOn(s, m.host));
  setTimeout(() => summarize(m.host, wall + SUMMARY_MS), SUMMARY_MS);
}

/**
 * The summary of `host`'s agents that came to wait while its link was down (26.18): one inbox
 * item, one tone and one notification, none when nothing new waits. Those held back in a silenced
 * space (36.15) are in the inbox item only; those quiet because another agent stopped by the same
 * cause alerted (36.11) are counted in both, since the summary stands for that alert too.
 */
export function summarize(host: string, wall = Date.now(), s = useHive.getState()): void {
  const before = settling.get(host);
  if (!before) return;
  settling.delete(host);
  const pending = pendingOn(s, host);
  // Gone again already, it did not say.
  if (!linkDown(s, host)) onlyWaiting(host, pending);
  const fresh = [...pending].filter(([id, state]) => before.get(id) !== state);
  if (fresh.length === 0) return;
  addToInbox({ summary: true, at: wall, text: waitingOn(fresh.length, host), host });
  const states = hostView(s, host).agentStates;
  // In the summary of an absence (36.13) each is a line of its own, by when the link came back.
  for (const [id] of fresh) {
    const status = states[id] as AgentStatus;
    const item = agentAlert(s, { type: "agent_state", id, ...status, host }, wall);
    noteAgent(item, status, before.get(id), wall - SUMMARY_MS);
  }
  // Silenced, an agent stops in no group: one that has it (`stop`) is quiet for its group alone.
  const loud = fresh.filter(([id, state]) => {
    const { quiet, alert, stop } = states[id] ?? {};
    return !quiet || (state === "error" && alert && stop);
  }).length;
  if (loud === 0) return;
  toneAt(s, performance.now());
  void transport.showNotification(waitingOn(loud, host), "", "");
}

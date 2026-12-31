import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { promptsAtStake, sendAll } from "../prompts";
import type { AgentState } from "../protocol";
import { type HiveState, hostView, knownHosts, openModal, useHive } from "../store";
import { type PromptTab, promptKey } from "../tabs";
import { transport } from "../transport";
import { CANCEL, Dialog } from "../ui/Dialog";
import { type EditBuffer, isDirty, isFor } from "../viewer/buffer";
import { closeWindow } from "../window";
import { promptAgent } from "./PromptView";
import { saveNow } from "./SettingsDialog";

const AT_RISK = new Set<AgentState>([
  "working",
  "with_subagents",
  "waiting_permission",
  "waiting_plan",
  "waiting_answer",
  "waiting_you",
]);

/**
 * The agents that make closing ask first (#18): working, with subagents, waiting for permission,
 * a plan or an answer, or waiting for you, as the service last said. An agent with no state yet is idle.
 */
export const agentsAtRisk = (s: HiveState) => atRisk(hostView(s, null));

/** `s`'s agents at risk, of the host whose data it holds. */
const atRisk = (s: HiveState) =>
  Object.values(s.agents).filter((a) => AT_RISK.has(s.agentStates[a.id]?.state ?? "idle"));

/**
 * The remote hosts whose agents quitting asks about (26.18, Q2), as "<host>\n<count>": each one
 * linked with agents at risk, which keep running unless the user says otherwise.
 */
export const remoteAgents = (s: HiveState): string[] =>
  Object.keys(s.links)
    .filter((host) => s.links[host]?.state === "connected")
    .flatMap((host) => {
      const count = atRisk(hostView(s, host)).length;
      return count > 0 ? [`${host}\n${count}`] : [];
    });

/**
 * The open files with unsaved edits, of every host (33.18): quitting and an update's restart lose
 * them. Their paths as their tabs show them, each host's open file first; a path held in more
 * than one worktree names its worktree ("README.md · fix-login", 33.19), so each line is one file
 * and no two are alike.
 */
export const unsavedFiles = (s: HiveState): string[] => {
  const files = knownHosts(s).flatMap((host) => {
    const view = hostView(s, host);
    const open = view.openFile;
    // The open file's buffer is the live one; its tab's is not.
    const tabs = view.openFiles.filter((f) => !(open && isFor(f, open))).map((f) => f.edit);
    const dirty = (b: EditBuffer | null | undefined): b is EditBuffer => !!b && isDirty(b);
    const worktrees = Object.values(view.projects ?? {}).flatMap((p) => p.worktrees);
    return [view.edit, ...tabs].filter(dirty).map(({ worktree, path }) => {
      // The name the tree shows; its folder while no project lists it.
      const name = worktrees.find((w) => w.id === worktree)?.name ?? worktree;
      return { host, worktree, path, name };
    });
  });
  return files.map((file) => {
    const same = files.filter((f) => f.path === file.path);
    if (same.length === 1) return file.path;
    // Two worktrees of one name on one host (two projects' main ones): their folders differ.
    const alike = same.filter((f) => f.host === file.host && f.name === file.name).length > 1;
    const on = file.host === null ? "" : ` on ${file.host}`;
    return `${file.path} · ${alike ? file.worktree : file.name}${on}`;
  });
};

/** How many open files and prompts the app's end loses text of (33.18, 38.11). */
const unsavedCount = (s: HiveState) => unsavedFiles(s).length + promptsAtStake(s).length;

/**
 * Keeps the app side told how many open files have unsaved edits (33.18), and prompts of Claude's
 * text that is only here (38.11), sent when it changes:
 * quitting asks while any has, and an update waiting to restart waits for them. A send that fails
 * is sent again at the next change of the store. Returns the unsubscribe.
 */
export function followUnsaved(
  send: (count: number) => Promise<void> = (count) => transport.unsavedEdits(count),
): () => void {
  let sent = -1;
  // What the count is made of: unchanged, so is the count.
  let from: unknown[] = [];
  const sync = (s: HiveState) => {
    const inputs = [s.edit, s.openFiles, s.openFile, s.stash, s.host, s.prompts];
    if (inputs.every((x, i) => x === from[i])) return;
    from = inputs;
    const count = unsavedCount(s);
    if (count === sent) return;
    sent = count;
    send(count).catch(() => {
      from = [];
      sent = -1;
    });
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

/**
 * The close guard: asks when agents would end with the app, or run on a remote host (26.18),
 * unless the `confirm_close` setting is off; and when open files have unsaved edits (33.18) or a
 * prompt has text that is only here (38.11), whatever the setting, which is about the agents. True keeps the window open; else what was just
 * typed in Settings is sent first (37.21), as Settings does itself when the question takes its place.
 */
export function confirmClose(): boolean {
  const s = useHive.getState();
  const agents = agentsAtRisk(s).length > 0 || remoteAgents(s).length > 0;
  const asks = (s.settings.agents.confirm_close && agents) || unsavedCount(s) > 0;
  if (!asks) {
    leave();
    return false;
  }
  openModal("close-app");
  return true;
}

/** Sends what was just typed, in Settings (37.21) and in a prompt (38.11), before the app goes. */
function leave(): void {
  saveNow();
  sendAll();
}

/**
 * Quits after the remote hosts were told (26.18): each keeps its agents running, or ends them
 * when the user unticked it. Without `confirm_close`, or with nothing asked, they are kept.
 */
async function quit(ending: string[]): Promise<void> {
  const hosts = remoteAgents(useHive.getState()).map((x) => x.slice(0, x.indexOf("\n")));
  if (hosts.length > 0) {
    // Every goodbye at once: the app side waits once for all of them.
    await transport.byeHosts(hosts.map((host) => [host, ending.includes(host)])).catch(() => {});
  }
  // What Settings had typed when the question took its place may wait for an answer still (37.21).
  leave();
  closeWindow();
}

/**
 * ⌘Q, the Dock's Quit or logging out (D17.3): the app side asks only while agents would end, so
 * this asks through the same guard as closing the window, and quits when it has nothing to ask.
 */
export function requestQuit(): void {
  if (!confirmClose()) closeWindow();
}

/** Installs the downloaded update now (4.19); the app restarts, or says why it could not. */
export function installUpdate(): void {
  openModal(null);
  // As `quit`: the restart hears no answer.
  leave();
  const slot = (phase: "ready" | "restarting") =>
    useHive.setState((s) => ({ update: s.update && { phase, version: s.update.version } }));
  slot("restarting");
  // Not sent (a toast says why): the button comes back.
  transport.installUpdate().catch(() => slot("ready"));
}

/**
 * "Update when they finish" (33.17): the app side restarts by itself once no agent is in the
 * middle of a turn, after a countdown; the slot follows what it says (`update_waiting`).
 */
export function installWhenIdle(): void {
  openModal(null);
  void transport.installUpdate(true).catch(() => {});
}

/**
 * The update button: restarting ends agents as closing does, and loses unsaved edits (33.18) and
 * prompts' text (38.11), so it asks the same way. A translocated app cannot replace itself (17.10): it explains how to move
 * it instead.
 */
export function requestUpdate(): void {
  const s = useHive.getState();
  if (s.translocated) openModal("translocated");
  else if (agentsAtRisk(s).length === 0 && unsavedCount(s) === 0) installUpdate();
  else openModal("update-app");
}

/** The most unsaved files a question names; the rest are counted. Of prompts too. */
export const FILES_NAMED = 10;

/** What closing, or an update's restart, loses: unsaved files (33.18) and prompts' text (38.11). */
export const UnsavedWork = (props: { updating?: boolean }) => (
  <>
    <UnsavedFiles {...props} />
    <UnsavedPrompts {...props} />
  </>
);

/** The prompts typed in that would go, by who each is for. */
function UnsavedPrompts({ updating = false }: { updating?: boolean }) {
  const prompts = useHive(useShallow(promptsAtStake));
  if (prompts.length === 0) return null;
  const them = prompts.length === 1 ? "it" : "them";
  const more = prompts.length - FILES_NAMED;
  return (
    <>
      <p>
        {updating ? "Updating restarts Hive, which loses" : "Closing Hive loses"} what you typed in{" "}
        {prompts.length === 1 ? "1 prompt" : `${prompts.length} prompts`} to Claude; finish or copy{" "}
        {them} first to keep {them}:
      </p>
      <ul className="unsaved-files" aria-label="Prompts you typed in">
        {prompts.slice(0, FILES_NAMED).map((prompt) => (
          <PromptName key={promptKey(prompt)} prompt={prompt} />
        ))}
        {more > 0 && <li>{more === 1 ? "and 1 more prompt" : `and ${more} more prompts`}</li>}
      </ul>
    </>
  );
}

const PromptName = ({ prompt }: { prompt: PromptTab }) => (
  <li>Prompt to {useHive((s) => promptAgent(s, prompt))}</li>
);

/**
 * The files whose unsaved edits closing (or, `updating`, an update's restart) loses (33.18),
 * named so the user can save them first; nothing is saved on their behalf. Nothing without any.
 */
function UnsavedFiles({ updating = false }: { updating?: boolean }) {
  const files = useHive(useShallow(unsavedFiles));
  if (files.length === 0) return null;
  const them = files.length === 1 ? "it" : "them";
  const more = files.length - FILES_NAMED;
  return (
    <>
      <p>
        {updating ? "Updating restarts Hive, which loses" : "Closing Hive loses"} the unsaved
        changes in {files.length === 1 ? "1 file" : `${files.length} files`}; save {them} first to
        keep {them}:
      </p>
      <ul className="unsaved-files" aria-label="Files with unsaved changes">
        {files.slice(0, FILES_NAMED).map((file) => (
          <li key={file}>
            <code>{file}</code>
          </li>
        ))}
        {more > 0 && <li>{more === 1 ? "and 1 more file" : `and ${more} more files`}</li>}
      </ul>
    </>
  );
}

/**
 * Closing ends this Mac's terminals and the agents in them (#18), and so does the restart of an
 * update (`updating`), which leaves a remote host's running there. The prototype has no screen
 * for it.
 */
export function CloseAppDialog({ updating = false }: { updating?: boolean }) {
  // Closing with `confirm_close` off asks only for unsaved work (33.19): it names no agent, and
  // the remote hosts keep theirs, as when nothing is asked. An update always asks about them.
  const agentsAsked = useHive((s) => updating || s.settings.agents.confirm_close);
  const count = useHive((s) => agentsAtRisk(s).length);
  const atRisk = agentsAsked ? count : 0;
  // Each remote host's agents, kept unless unticked (Q2: keep is the default).
  const remotes = useHive(useShallow(remoteAgents)).map((x) => {
    const at = x.indexOf("\n");
    return { host: x.slice(0, at), count: Number(x.slice(at + 1)) };
  });
  // A restart says no goodbye (26.18 review): a remote host's terminals keep running there.
  const remoteKept = useHive((s) => updating && s.tabs.some((t) => !!t.host));
  const files = useHive((s) => unsavedFiles(s).length);
  const prompts = useHive((s) => promptsAtStake(s).length);
  const unsaved = files + prompts;
  const [ending, setEnding] = useState<string[]>([]);
  const title = updating ? "Update Hive?" : "Close Hive?";
  // With only unsaved work to wait for (33.18), the restart waits for it alone.
  const wait =
    count > 0 || unsaved === 0
      ? "Update when they finish"
      : prompts === 0
        ? "Update when saved"
        : "Update when done";
  const waitsFor = [
    count > 0 || unsaved === 0 ? "no agent is in the middle of a turn" : "",
    files > 0 ? "every file is saved" : "",
    prompts > 0 ? "every prompt is closed" : "",
  ];
  return (
    <Dialog
      className="close-app"
      // Opens on Cancel (32.18): Enter closes it, never quits or restarts by accident.
      focus={CANCEL}
      onSubmit={() => {
        if (updating) installWhenIdle();
        else void quit(ending);
      }}
    >
      <Dialog.Header>{title}</Dialog.Header>
      <Dialog.Body>
        {(atRisk > 0 || (updating && unsaved === 0)) && (
          <p>
            {count === 1 ? "1 agent is" : `${count} agents are`} running.{" "}
            {updating ? "Updating restarts Hive, which ends" : "Closing Hive ends"}{" "}
            {remoteKept ? "this Mac's terminals" : "every terminal"} and the agents in them.
          </p>
        )}
        {remoteKept && (
          <p className="field-help">
            Remote hosts keep their terminals and agents running for the time set in Settings →
            Hosts.
          </p>
        )}
        <UnsavedWork updating={updating} />
        {updating && (
          <p className="field-help">
            {wait}: Hive restarts by itself once {waitsFor.filter(Boolean).join(" and ")}, after a
            10-second countdown you can stop.
          </p>
        )}
        {!updating &&
          agentsAsked &&
          remotes.map(({ host, count }) => (
            <label key={host} className="checkbox">
              <input
                type="checkbox"
                checked={!ending.includes(host)}
                onChange={(e) =>
                  setEnding(
                    e.currentTarget.checked ? ending.filter((h) => h !== host) : [...ending, host],
                  )
                }
              />
              Keep {count === 1 ? "1 agent" : `${count} agents`} running on {host}?
            </label>
          ))}
        {!updating && agentsAsked && remotes.length > 0 && (
          <p className="field-help">
            A host keeps the agents you keep for the time set in Settings → Hosts; Hive takes them
            up again when it opens.
          </p>
        )}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        {updating && (
          <button type="button" className="secondary" onClick={installUpdate}>
            Update now
          </button>
        )}
        <Dialog.Submit>{updating ? wait : "Close Hive"}</Dialog.Submit>
      </Dialog.Footer>
    </Dialog>
  );
}

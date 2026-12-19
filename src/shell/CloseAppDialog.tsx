import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import type { AgentState } from "../protocol";
import { type HiveState, hostView, openModal, useHive } from "../store";
import { transport } from "../transport";
import { CANCEL, Dialog } from "../ui/Dialog";
import { closeWindow } from "../window";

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
 * The close guard: asks when agents would end with the app, or run on a remote host (26.18),
 * unless the `confirm_close` setting is off. True keeps the window open.
 */
export function confirmClose(): boolean {
  const s = useHive.getState();
  const asks = agentsAtRisk(s).length > 0 || remoteAgents(s).length > 0;
  if (!s.settings.agents.confirm_close || !asks) return false;
  openModal("close-app");
  return true;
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
 * The update button: restarting ends agents as closing does, so it asks the same way. A
 * translocated app cannot replace itself (17.10): it explains how to move it instead.
 */
export function requestUpdate(): void {
  const s = useHive.getState();
  if (s.translocated) openModal("translocated");
  else if (agentsAtRisk(s).length === 0) installUpdate();
  else openModal("update-app");
}

/**
 * Closing ends this Mac's terminals and the agents in them (#18), and so does the restart of an
 * update (`updating`), which leaves a remote host's running there. The prototype has no screen
 * for it.
 */
export function CloseAppDialog({ updating = false }: { updating?: boolean }) {
  const count = useHive((s) => agentsAtRisk(s).length);
  // Each remote host's agents, kept unless unticked (Q2: keep is the default).
  const remotes = useHive(useShallow(remoteAgents)).map((x) => {
    const at = x.indexOf("\n");
    return { host: x.slice(0, at), count: Number(x.slice(at + 1)) };
  });
  // A restart says no goodbye (26.18 review): a remote host's terminals keep running there.
  const remoteKept = useHive((s) => updating && s.tabs.some((t) => !!t.host));
  const [ending, setEnding] = useState<string[]>([]);
  const title = updating ? "Update Hive?" : "Close Hive?";
  return (
    <Dialog
      // Opens on Cancel (32.18): Enter closes it, never quits or restarts by accident.
      focus={CANCEL}
      onSubmit={() => {
        if (updating) installWhenIdle();
        else void quit(ending);
      }}
    >
      <Dialog.Header>{title}</Dialog.Header>
      <Dialog.Body>
        {(count > 0 || updating) && (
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
        {updating && (
          <p className="field-help">
            Update when they finish: Hive restarts by itself once no agent is in the middle of a
            turn, after a 10-second countdown you can stop.
          </p>
        )}
        {!updating &&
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
        {!updating && remotes.length > 0 && (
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
        <button type="submit" className="primary">
          {updating ? "Update when they finish" : "Close Hive"}
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

import { ArrowCircleUpIcon } from "@phosphor-icons/react";
import { useState } from "react";
import { openModal, useHive } from "../store";
import { transport } from "../transport";
import { CANCEL, Dialog } from "../ui/Dialog";
import { installUpdate, requestUpdate } from "./CloseAppDialog";

// The title bar's update slot (4.19, 33.17): what the app side says of a newer release, from its
// download to the restart. The app side decides when (#37); this only shows it and sends clicks.

/**
 * "Check for Updates…" (the app menu, 17.13): the slot says "Checking for updates…" until the app
 * side answers (a download, the button, or `update_checked`).
 */
export function checkForUpdates(): void {
  useHive.setState({ updateChecking: true });
  // Not sent (a toast says why): nothing is on its way.
  transport.checkUpdate(true).catch(() => useHive.setState({ updateChecking: false }));
}

/** "Not now", "Don't update yet": the update waits for the agents no more; the button is back. */
export function cancelUpdate(): void {
  if (useHive.getState().modal === "update-waiting") openModal(null);
  void transport.cancelUpdate().catch(() => {});
}

/** "1 agent finishes", "3 agents finish". */
const finishing = (agents: number) =>
  agents === 1 ? "1 agent finishes" : `${agents} agents finish`;

/** The slot: a status while it downloads or checks, else a button. */
export function UpdateSlot() {
  const update = useHive((s) => s.update);
  const checking = useHive((s) => s.updateChecking);
  const translocated = useHive((s) => s.translocated);
  if (!update) {
    return checking ? <span className="update-status">Checking for updates…</span> : null;
  }
  if (update.phase === "downloading") {
    const percent = update.percent === null ? "" : ` ${update.percent}%`;
    return <span className="update-status">{`Downloading v${update.version}…${percent}`}</span>;
  }
  if (update.phase === "waiting" || update.phase === "countdown") {
    return (
      <button
        type="button"
        className="update-button waiting"
        title="Update now, or don't update yet"
        onClick={() => openModal("update-waiting")}
      >
        <ArrowCircleUpIcon size={16} weight="bold" aria-hidden="true" />
        {update.phase === "waiting"
          ? `Updating when ${finishing(update.agents)}`
          : `Restarting to update in ${update.seconds} s`}
      </button>
    );
  }
  return (
    <button
      type="button"
      className="update-button"
      title={
        translocated ? "Move Hive to Applications to update" : "Restart Hive to finish the update"
      }
      disabled={update.phase === "restarting"}
      onClick={requestUpdate}
    >
      <ArrowCircleUpIcon size={16} weight="bold" aria-hidden="true" />
      {update.phase === "restarting" ? "Restarting…" : `Restart to update to v${update.version}`}
    </button>
  );
}

/**
 * A click on the waiting slot: update now (ending the agents' turns), or don't update yet (the
 * button comes back). Opens on "Don't update yet", so Enter restarts nothing (32.18).
 */
export function UpdateWaitingDialog() {
  const update = useHive((s) => s.update);
  const version = update?.version ?? "";
  const when =
    update?.phase === "waiting"
      ? `once ${finishing(update.agents)} ${update.agents === 1 ? "its" : "their"} turn`
      : update?.phase === "countdown"
        ? `in ${update.seconds} s`
        : "when you choose";
  return (
    <Dialog focus={CANCEL} onSubmit={installUpdate}>
      <Dialog.Header>Update Hive?</Dialog.Header>
      <Dialog.Body>
        <p>
          Hive restarts to update to v{version} {when}. Updating now ends every terminal and the
          agents in them.
        </p>
      </Dialog.Body>
      <Dialog.Footer>
        <button type="button" className="secondary" data-cancel="" onClick={cancelUpdate}>
          Don't update yet
        </button>
        <button type="submit" className="primary">
          Update now
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

/**
 * The countdown's notice (33.17): Hive restarts by itself in a few seconds, unless "Not now". It
 * takes no focus: the user may be typing elsewhere. In the toasts' live region a screen reader
 * reads it as it starts, with the seconds it starts from, and the restart: not every second.
 */
function Countdown({ version, seconds }: { version: string; seconds: number }) {
  const [from] = useState(seconds);
  return (
    <div className="toast" data-kind="update">
      <span className="sr-only">{`Restarting to update to v${version} in ${from} seconds`}</span>
      <span className="toast-text" aria-hidden="true">
        {`Restarting to update to v${version} in ${seconds} s`}
      </span>
      <button type="button" className="toast-action" onClick={cancelUpdate}>
        Not now
      </button>
    </div>
  );
}

/** The update's notice: its countdown, then its restart. */
export function UpdateCountdown() {
  const update = useHive((s) => s.update);
  if (update?.phase === "restarting") {
    return (
      <div className="toast" data-kind="update">
        <span className="toast-text">{`Restarting to update to v${update.version}…`}</span>
      </div>
    );
  }
  if (update?.phase !== "countdown") return null;
  return <Countdown version={update.version} seconds={update.seconds} />;
}

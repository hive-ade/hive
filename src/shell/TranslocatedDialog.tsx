import { copy } from "../sessions";
import { openModal } from "../store";
import { Dialog } from "../ui/Dialog";

/** Lifts the quarantine macOS put on the downloaded app, so it no longer runs translocated. */
export const UNQUARANTINE = "xattr -dr com.apple.quarantine /Applications/Hive.app";

const close = () => openModal(null);

/**
 * macOS runs Hive translocated (17.10): opened where it was downloaded, from a read-only copy
 * the updater cannot replace. Opened once per run by the app side (`translocated`), and by the
 * update button while translocated.
 */
export function TranslocatedDialog() {
  return (
    <Dialog focus=".primary" onSubmit={close}>
      <Dialog.Header>Move Hive to Applications</Dialog.Header>
      <Dialog.Body>
        <p>
          macOS runs Hive from a temporary read-only copy, because it was opened where it was
          downloaded. Hive works, but updates cannot install there.
        </p>
        <ol>
          <li>Quit Hive.</li>
          <li>In Finder, drag Hive into the Applications folder.</li>
          <li>
            In Terminal, run <code>{UNQUARANTINE}</code>
          </li>
          <li>Open Hive from Applications.</li>
        </ol>
      </Dialog.Body>
      <Dialog.Footer>
        <button
          type="button"
          className="secondary"
          onClick={() => void copy(UNQUARANTINE, "command")}
        >
          Copy command
        </button>
        <button type="submit" className="primary">
          OK
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

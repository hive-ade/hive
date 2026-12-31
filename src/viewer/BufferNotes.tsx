import { setEdit } from "../store";
import { type EditBuffer, resolve } from "./buffer";

/**
 * Over a view of the buffer: the conflict banner when the file changed on disk under unsaved
 * edits (Reload, Keep mine and, where the text shows, View diff), and why a save failed.
 */
export function BufferNotes({
  edit,
  comparing = false,
  onCompare,
}: {
  edit: EditBuffer;
  comparing?: boolean;
  onCompare?: (comparing: boolean) => void;
}) {
  const { conflict } = edit;
  const choose = (keepMine: boolean) => {
    onCompare?.(false);
    setEdit(resolve(edit, keepMine, comparing));
  };
  return (
    <>
      {conflict && (
        <div className="conflict-banner" role="alert">
          <span className="conflict-text">
            {conflict.content === null ? "Deleted on disk." : "Changed on disk."}
          </span>
          <button type="button" className="conflict-choice" onClick={() => choose(false)}>
            Reload
          </button>
          <button
            type="button"
            className="conflict-choice"
            title="The next save overwrites the file"
            onClick={() => choose(true)}
          >
            Keep mine
          </button>
          {onCompare && (
            <button
              type="button"
              className="conflict-choice"
              aria-pressed={comparing}
              onClick={() => onCompare(!comparing)}
            >
              View diff
            </button>
          )}
        </div>
      )}
      {edit.error && <div className="files-error">{edit.error}</div>}
    </>
  );
}

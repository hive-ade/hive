import { useState } from "react";
import { noteOn, openModal, useHive } from "../store";
import { transport } from "../transport";
import { Dialog } from "../ui/Dialog";
import { NOTE_MOST } from "./ResumeStrip";

/** Writes, changes or deletes (emptied) the user's note on a worktree or a session (36.12). */
export function NoteDialog() {
  const edited = useHive((s) => s.noteDialog);
  const note = useHive((s) => (edited ? noteOn(s, edited.host, edited.target) : undefined)) ?? "";
  // As it was when the dialog opened: only what is changed here is saved, never an old text over
  // a note another app changed meanwhile.
  const [opened] = useState(note);
  const [text, setText] = useState(opened);
  if (!edited) return null;
  const kind = edited.target.kind === "session" ? "session" : "worktree";
  const save = () => {
    // Why one is refused comes as `note_failed`, a toast.
    if (text.trim() !== opened) void transport.setNote(edited.target, text, edited.host);
    openModal(null);
  };
  return (
    <Dialog focus="input[name=note]" onSubmit={save}>
      <Dialog.Header>Note</Dialog.Header>
      <Dialog.Body>
        <div className="field">
          <label htmlFor="note-text">
            On the {kind} {edited.name}
          </label>
          <input
            id="note-text"
            name="note"
            value={text}
            maxLength={NOTE_MOST}
            onChange={(e) => setText(e.target.value)}
            placeholder="What to do when you are back"
            autoComplete="off"
            aria-describedby="note-help"
          />
          <span className="field-help" id="note-help">
            Only you see it: it is kept in Hive's folder, never in the repository. Empty it to
            delete it.
          </span>
        </div>
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <button type="submit" className="primary">
          Save
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

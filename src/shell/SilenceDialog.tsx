import { useState } from "react";
import { type SilenceFor, silenceChoices, silenceFor } from "../silence";
import { currentSpace, useHive } from "../store";
import { transport } from "../transport";
import { Dialog } from "../ui/Dialog";
import { Select } from "../ui/Select";

/**
 * Silences the current space (36.15): for how long, and whether what asks for an action still
 * alerts. The service answers `silences` (the dialog closes) or why it refused (shown).
 */
export function SilenceDialog() {
  const space = useHive(currentSpace);
  const error = useHive((s) => s.spaceError);
  const was = useHive((s) => (space ? s.silences[space.id] : undefined));
  const [how, setHow] = useState<SilenceFor>("hour");
  const [except, setExcept] = useState(was?.except_actions ?? true);
  const [choices] = useState(() => silenceChoices());
  if (!space) return null;
  return (
    <Dialog
      focus=".select-trigger"
      onSubmit={() => void transport.silenceSpace(space.id, silenceFor(how, except))}
    >
      <Dialog.Header>Silence {space.name}</Dialog.Header>
      <Dialog.Body>
        <div className="field">
          <span id="silence-for-label">Silence it</span>
          <Select
            aria-labelledby="silence-for-label"
            value={how}
            options={choices}
            onChange={setHow}
          />
          <p className="field-help">
            Its agents and terminals play no tone and show no notification. Their states and the
            bell's count stay as they are.
          </p>
        </div>
        <label className="checkbox">
          <input
            type="checkbox"
            checked={except}
            onChange={(e) => setExcept(e.target.checked)}
            aria-describedby="silence-except-help"
          />
          Still alert for permissions and errors
        </label>
        <p className="field-help" id="silence-except-help">
          An agent that asks for a permission, a plan's approval or an answer, or that failed.
        </p>
        {error && (
          <span className="field-error" role="alert">
            {error}
          </span>
        )}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel />
        <button type="submit" className="primary">
          Silence
        </button>
      </Dialog.Footer>
    </Dialog>
  );
}

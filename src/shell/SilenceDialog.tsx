import { useState } from "react";
import { type SilenceFor, silenceChoices, silenceFor } from "../silence";
import { currentSpace, useHive } from "../store";
import { transport } from "../transport";
import { Dialog } from "../ui/Dialog";
import { Select } from "../ui/Select";

/**
 * Silences the space that was the current one as it opened (36.15; another app may show another
 * since): for how long, and whether what asks for an action still alerts, from what is set. The
 * service answers with the `silences` that hold it (the dialog closes) or why it refused (shown).
 */
export function SilenceDialog() {
  const [space] = useState(() => currentSpace(useHive.getState()));
  const [was] = useState(() => space && useHive.getState().silences[space.id]);
  const error = useHive((s) => s.spaceError);
  const kept = was?.until_ms ?? null;
  const [how, setHow] = useState<SilenceFor>(!was ? "hour" : kept === null ? "on" : "keep");
  const [except, setExcept] = useState(was?.except_actions ?? true);
  const [choices] = useState(() => silenceChoices(kept));
  if (!space) return null;
  const submit = () => {
    const silence = silenceFor(how, except, kept);
    useHive.setState({ silencing: { id: space.id, silence }, spaceError: null });
    void transport.silenceSpace(space.id, silence);
  };
  return (
    <Dialog focus=".select-trigger" onSubmit={submit}>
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
          An agent that asks for a permission, a plan's approval or an answer, or that failed. A
          background command that fails stays quiet.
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

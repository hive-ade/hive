import { EditorView } from "@codemirror/view";
import { useEffect, useRef } from "react";
import { useShortcut } from "../keymap";
import { terminalName } from "../notify";
import { closePrompt, promptService, promptText, promptTyped, sendNow } from "../prompts";
import { copy } from "../sessions";
import { type HiveState, hostView, useHive } from "../store";
import { type PromptTab, promptKey, shownPrompt } from "../tabs";
import { createEditor } from "../viewer/editor";

/** Who the prompt is for: its agent's session, else its terminal's worktree. */
export function promptAgent(s: HiveState, p: PromptTab): string {
  const { agents, agentTitles } = hostView(s, p.host);
  const agent = Object.values(agents).find((a) => a.terminal === p.terminal);
  return (agent && agentTitles[agent.id]) ?? terminalName(s, p.terminal);
}

/** The prompt shown (38.11). */
export function PromptPane() {
  const prompt = useHive(shownPrompt);
  return prompt && <PromptView key={promptKey(prompt)} prompt={prompt} />;
}

/**
 * Claude's prompt in the viewer's editor (38.11), with the keyboard: closing its tab gives Claude
 * the text, "Discard changes" the one it came with. Once Claude no longer waits it says so, and
 * keeps the text until closed; while its service cannot be reached, that too, and the tab stays.
 */
function PromptView({ prompt }: { prompt: PromptTab }) {
  const parent = useRef<HTMLDivElement>(null);
  const latest = useRef(prompt);
  const agent = useHive((s) => promptAgent(s, prompt));
  const keys = useShortcut("close-tab");
  useEffect(() => {
    const p = latest.current;
    const on = {
      change: (doc: PromptTab["doc"]) => promptTyped(p, doc),
      save: () => sendNow(p),
      select: () => {},
    };
    const label = EditorView.contentAttributes.of({ "aria-label": "Prompt" });
    const extra = [EditorView.lineWrapping, label];
    const { view, destroy } = createEditor(parent.current as HTMLElement, "p.md", p.doc, on, extra);
    // At the end, where the text goes on.
    view.dispatch({ selection: { anchor: p.doc.length }, scrollIntoView: true });
    view.focus();
    return destroy;
  }, []);
  const close = keys && ` (${keys})`;
  return (
    <section className="file-view" aria-label={`Prompt to ${agent}`}>
      <div className="file-view-bar">
        <span className="prompt-hint">
          {prompt.ended
            ? `Prompt to ${agent}`
            : `Close this tab${close} to give the text back to ${agent}. Then send it from its terminal.`}
        </span>
        {!prompt.ended && (
          <>
            <button
              type="button"
              className="ghost text"
              title="Close, leaving the prompt as it was"
              onClick={() => closePrompt(prompt, true)}
            >
              Discard changes
            </button>
            <button type="button" className="ghost text" onClick={() => closePrompt(prompt)}>
              Done
            </button>
          </>
        )}
      </div>
      {(prompt.ended || prompt.away) && (
        <div className="conflict-banner" role="alert">
          <span className="conflict-text">
            {prompt.ended
              ? "Claude is not waiting for this prompt. Your text stays here until you close the tab."
              : `${promptService(prompt)} cannot be reached. Your text is kept here and sent once it is back.`}
          </span>
          <button
            type="button"
            className="conflict-choice"
            onClick={() => void copy(promptText(prompt), "prompt")}
          >
            Copy text
          </button>
        </div>
      )}
      {prompt.error && (
        <div className="files-error" role="alert">
          {prompt.error}
        </div>
      )}
      <div ref={parent} className="code-view" />
    </section>
  );
}

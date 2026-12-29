import { defaultKeymap } from "@codemirror/commands";
import { search } from "@codemirror/search";
import type { Extension } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { useEffect, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import {
  copyText,
  MISSING,
  openOutput,
  outputOf,
  pasteText,
  WHY,
  worktreeOf,
} from "../commandOutput";
import type { Block, Output } from "../marks";
import { mayOwn, openModal, useHive } from "../store";
import { terminal } from "../terminals";
import { Dialog, Fact } from "../ui/Dialog";
import { createViewer, editorSearchKeymap } from "../viewer/editor";
import { AgentItem, SendButton } from "../viewer/SendButton";
import { createSearchPanel } from "../viewer/searchPanel";
import { guardEnter } from "../viewer/sendEnter";
import { agentsIn, NO_AGENT, pickOrder, savePick } from "../viewer/target";
import { ContextMenu, MenuLabel } from "./WorktreeMenu";

// What can be done with a command's output (38.12): the menu of its bar (17.25), and the dialog
// that shows it.

/** Where a bar was clicked, and its command. */
export type OutputAt = { id: number; block: Block; x: number; y: number };

/** The bar's menu. Without an output to give it says why, and its items are off. */
export function OutputMenu({ at, onClose }: { at: OutputAt; onClose: () => void }) {
  const { id, block } = at;
  const [output] = useState(() => outputOf(id, block));
  const [worktree] = useState(() => worktreeOf(id));
  // The owner's agents take the owner's words only (38.10, D29.4).
  const owner = useHive(mayOwn);
  const agents = useHive(useShallow((s) => agentsIn(s, worktree)));
  const why = typeof output === "string" ? WHY[output] : null;
  const command = block.command;
  const run = (act: (output: Output) => void) => () => {
    onClose();
    // The bar takes no focus: the keyboard goes back to its terminal, but not the Enter that chose.
    guardEnter();
    terminal(id)?.focus();
    act(output as Output);
  };
  const several = agents.length > 1;
  const noAgent = agents.length === 0 ? NO_AGENT : null;
  return (
    <ContextMenu
      at={at}
      label="Command output"
      onClose={onClose}
      subject={command ? { name: command, literal: true } : null}
    >
      {why && <MenuLabel>{why}</MenuLabel>}
      <button
        type="button"
        role="menuitem"
        disabled={why !== null}
        onClick={run((o) => void copyText(o))}
      >
        Copy output
      </button>
      <button
        type="button"
        role="menuitem"
        disabled={why !== null}
        onClick={run(() => openOutput(id, block))}
      >
        Open output
      </button>
      {owner && !why && noAgent && (
        <>
          <hr />
          <MenuLabel>{noAgent}</MenuLabel>
        </>
      )}
      {owner && !(several && !why) && (
        <button
          type="button"
          role="menuitem"
          disabled={why !== null || noAgent !== null}
          title={why ? undefined : (noAgent ?? undefined)}
          onClick={run((o) => pasteText(worktree, o, agents[0]?.terminal))}
        >
          Paste into agent
        </button>
      )}
      {owner && several && !why && (
        <>
          <hr />
          <MenuLabel>Paste into</MenuLabel>
          {pickOrder(agents, worktree).map((agent) => (
            <AgentItem
              key={agent.id}
              agent={agent}
              onPick={run((o) => {
                savePick(worktree, agent.id);
                pasteText(worktree, o, agent.terminal);
              })}
            />
          ))}
        </>
      )}
    </ContextMenu>
  );
}

/** The editor's keys and find bar over a text that is no file. */
const READING: Extension = [
  keymap.of([...editorSearchKeymap, ...defaultKeymap]),
  search({ top: true, createPanel: createSearchPanel }),
  EditorView.contentAttributes.of({
    "aria-label": "Output",
    "aria-readonly": "true",
    // Focusable as what scrolls it, by any browser's rule.
    tabindex: "0",
  }),
];

/** `text` in Hive's editor, read-only, shown from its end, where a command says how it went. */
function OutputText({ text }: { text: string }) {
  const parent = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const viewer = createViewer(parent.current as HTMLDivElement, "", undefined, READING);
    viewer.show({ content: text, original: null });
    const { view } = viewer;
    view.dispatch({
      selection: { anchor: text.length },
      effects: EditorView.scrollIntoView(text.length, { y: "end" }),
    });
    view.focus();
    return () => viewer.destroy();
  }, [text]);
  return <div className="code-view output-text" ref={parent} />;
}

/** A command's output, as it was when it was opened. */
export function OutputDialog() {
  const shown = useHive((s) => s.commandOutput);
  const owner = useHive(mayOwn);
  // Closed: it goes with the modal.
  if (!shown) return null;
  const { worktree, output } = shown;
  const { command, exit, missing } = output;
  return (
    <Dialog className="command-output">
      <Dialog.Header subject={command && <span title={command}>{command}</span>}>
        Command output
      </Dialog.Header>
      <Dialog.Body>
        {missing && <p role="note">{MISSING[missing]}</p>}
        <OutputText text={output.text} />
      </Dialog.Body>
      <Dialog.Footer line={exit !== null && <Fact name="exit status">{String(exit)}</Fact>}>
        <Dialog.Cancel>Close</Dialog.Cancel>
        <button type="button" className="secondary" onClick={() => void copyText(output)}>
          Copy
        </button>
        {owner && (
          <SendButton
            worktree={worktree}
            why={null}
            className="secondary"
            title="Paste the output into the agent's terminal, without Enter"
            onSend={(chosen) => {
              openModal(null);
              pasteText(worktree, output, chosen);
            }}
          >
            Paste into agent
          </SendButton>
        )}
      </Dialog.Footer>
    </Dialog>
  );
}

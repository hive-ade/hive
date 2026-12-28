import { type KeyboardEvent, useEffect, useEffectEvent, useRef, useState } from "react";
import {
  elementQuote,
  type PickAnswer,
  type PickAsk,
  type Picked,
  type PickStep,
  pageAsker,
  problemText,
  type ShownElement,
} from "../elementPicker";
import { plainText } from "../plainText";
import { quoteText, sendQuote } from "../viewer/quote";
import { SendButton } from "../viewer/SendButton";

const STEPS: Record<string, PickStep> = {
  ArrowUp: "parent",
  ArrowDown: "child",
  ArrowLeft: "previous",
  ArrowRight: "next",
};

const HELP = "Click an element. Arrows: parent, child, siblings. Enter picks, Esc leaves.";

/** The outline of `element`: two lines, seen on any page. */
function Outline({ element }: { element: ShownElement }) {
  const [left, top, width, height] = element.box;
  return <span className="element-outline" style={{ left, top, width, height }} />;
}

/** "3 matches" when the selector finds more than the element itself. */
const matchesOf = ({ matches }: Picked) => (matches > 1 ? `${matches} matches` : null);

/** The element outlined, or why there is none: read out as it changes. */
function Status({ answer, port }: { answer: PickAnswer | null; port: number }) {
  const picked = answer && "element" in answer ? answer.element?.picked : null;
  const problem = answer && "problem" in answer ? answer.problem : null;
  return (
    <p className="element-status" role="status" data-problem={problem !== null || undefined}>
      {picked ? (
        <>
          <code className="element-selector" title={plainText(picked.selector)}>
            <bdi>{plainText(picked.selector)}</bdi>
          </code>
          {picked.text && <span className="element-text">{plainText(picked.text)}</span>}
          {matchesOf(picked) && <span className="element-matches">{matchesOf(picked)}</span>}
        </>
      ) : problem ? (
        problemText(problem, port)
      ) : answer ? (
        "Nothing there."
      ) : (
        HELP
      )}
    </p>
  );
}

/** The element picked: the text for the agent, whole, the user's note, and Send to agent. */
function PickedCard(props: { worktree: string; picked: Picked; onLeave: () => void }) {
  const { worktree, picked, onLeave } = props;
  const [note, setNote] = useState("");
  // The service's text for the pick alone: the note is in its own field.
  const [text, setText] = useState<string | null>(null);
  useEffect(() => quoteText(elementQuote(worktree, picked, ""), setText), [worktree, picked]);
  return (
    <section
      className="element-card"
      aria-label="Picked element"
      onKeyDown={(e) => {
        // The send menu's own Esc is its own.
        if (e.key !== "Escape" || e.defaultPrevented) return;
        e.preventDefault();
        e.stopPropagation();
        onLeave();
      }}
    >
      {/* biome-ignore lint/a11y/noNoninteractiveTabindex: it scrolls, so the keyboard reaches it */}
      <section className="element-paste" tabIndex={0} aria-label="Text for the agent">
        {text ?? "Preparing the text…"}
      </section>
      <div className="element-send">
        <input
          type="text"
          // biome-ignore lint/a11y/noAutofocus: the pick leads here, from the keyboard too
          autoFocus
          aria-label="Note for the agent"
          placeholder="Note (optional)"
          maxLength={1000}
          value={note}
          onChange={(e) => setNote(e.target.value)}
        />
        <SendButton
          worktree={worktree}
          why={text === null ? "Preparing the text…" : null}
          className="secondary"
          title="Paste it into the agent's terminal, without Enter"
          onSend={(chosen) =>
            sendQuote(worktree, elementQuote(worktree, picked, note), chosen, onLeave)
          }
        >
          Send to agent
        </SendButton>
      </div>
    </section>
  );
}

/**
 * Pointing at an element of the page in the preview's frame, which lies under this layer and
 * gets no event while it is there (38.14). The layer is one button, so Enter, Space and a click
 * pick; the page itself is asked by the app, and cannot tell.
 */
export function ElementLayer(props: { worktree: string; port: number; onLeave: () => void }) {
  const { worktree, port, onLeave } = props;
  const [answer, setAnswer] = useState<PickAnswer | null>(null);
  const [picked, setPicked] = useState<Picked | null>(null);
  const layer = useRef<HTMLButtonElement>(null);
  const asker = useRef<ReturnType<typeof pageAsker>>(null);
  const show = useEffectEvent((given: PickAnswer, ask: PickAsk) => {
    setAnswer(given);
    if (ask.kind === "choose" && "element" in given && given.element) {
      setPicked(given.element.picked);
    }
  });
  useEffect(() => {
    const page = pageAsker(port, (given, ask) => show(given, ask));
    asker.current = page;
    layer.current?.focus();
    return page.stop;
  }, [port]);
  const keys = (e: KeyboardEvent) => {
    const to = STEPS[e.key];
    if (!to && e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    if (to) asker.current?.ask({ kind: "step", to });
    else onLeave();
  };
  /** The pointer's place in the frame, which fills the layer. */
  const at = (e: { clientX: number; clientY: number; currentTarget: Element }) => {
    const box = e.currentTarget.getBoundingClientRect();
    return { x: e.clientX - box.left, y: e.clientY - box.top };
  };
  const element = answer && "element" in answer ? answer.element : null;
  return (
    <>
      <button
        ref={layer}
        type="button"
        className="element-layer"
        aria-label="Point at an element of the page"
        aria-description={HELP}
        disabled={picked !== null}
        onPointerMove={(e) => {
          const { x, y } = at(e);
          asker.current?.hover(x, y);
        }}
        onKeyDown={keys}
        onClick={(e) => {
          // A key's click has no place: it picks what is outlined.
          const point: PickAsk[] = e.detail > 0 ? [{ kind: "point", ...at(e) }] : [];
          asker.current?.ask(...point, { kind: "choose" });
        }}
      >
        {element && <Outline element={element} />}
      </button>
      <Status answer={answer} port={port} />
      {picked && <PickedCard worktree={worktree} picked={picked} onLeave={onLeave} />}
    </>
  );
}

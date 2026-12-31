import {
  type KeyboardEvent,
  type RefObject,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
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
import { useHive } from "../store";
import { focusHolder } from "../ui/focus";
import { quoteText, sendQuote } from "../viewer/quote";
import { SendButton } from "../viewer/SendButton";
import { keepKeys } from "./keepKeys";
import { useKept, viewKey } from "./panelPlace";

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

const TAKEN = "The page took the keyboard, so Hive closed it until you leave (Esc).";
/** How often it may while the user points: a page that loads again may focus a field of its own. */
const THEFTS = 3;

/** "3 matches" when the selector finds more than the element itself. */
const matchesOf = ({ matches }: Picked) => (matches > 1 ? `${matches} matches` : null);

/** The element outlined, or why there is none: read out as it changes. */
function Status(props: { answer: PickAnswer | null; port: number; taken: boolean }) {
  const { answer, port, taken } = props;
  const picked = answer && "element" in answer ? answer.element?.picked : null;
  const problem = answer && "problem" in answer ? answer.problem : null;
  return (
    <p
      className="element-status"
      role="status"
      data-problem={taken || problem !== null || undefined}
    >
      {taken ? (
        TAKEN
      ) : picked ? (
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

/** Where the note being written on an element of `worktree`'s page is kept. */
export const elementNoteKey = (host: string | null, worktree: string) =>
  viewKey("element-note", host, worktree);

/** The element picked: the text for the agent, whole, the user's note, and Paste into agent. */
function PickedCard(props: { worktree: string; picked: Picked; onLeave: () => void }) {
  const { worktree, picked, onLeave } = props;
  const host = useHive((s) => s.host);
  // Kept while the panel's view goes and comes; dropped once sent or left (`ScriptsView`).
  const [note, setNote] = useKept(elementNoteKey(host, worktree), "");
  // The service's text for the pick alone: the note is in its own field.
  const [text, setText] = useState<string | null>(null);
  // Asked again when the service is back: an answer lost with it never comes.
  const connected = useHive((s) => s.connection.status === "connected");
  useEffect(() => {
    if (connected) return quoteText(elementQuote(worktree, picked, ""), setText);
  }, [worktree, picked, connected]);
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
          Paste into agent
        </SendButton>
      </div>
    </section>
  );
}

/**
 * Pointing at an element of the page in the preview's `frame`, which lies under this layer and
 * gets no event while it is there (38.14). The layer is one button, so Enter, Space and a click
 * pick; the page itself is asked by the app, and cannot tell. `onTaken`: the page takes the
 * keyboard, and is to be closed; `taken` says that it is.
 */
export function ElementLayer(props: {
  worktree: string;
  port: number;
  frame: RefObject<HTMLIFrameElement | null>;
  taken: boolean;
  onTaken: () => void;
  onLeave: () => void;
}) {
  const { worktree, port, frame, onLeave } = props;
  const [answer, setAnswer] = useState<PickAnswer | null>(null);
  const [picked, setPicked] = useState<ShownElement | null>(null);
  const layer = useRef<HTMLButtonElement>(null);
  const asker = useRef<ReturnType<typeof pageAsker>>(null);
  const show = useEffectEvent((given: PickAnswer, ask: PickAsk) => {
    setAnswer(given);
    if (ask.kind === "choose" && "element" in given && given.element) {
      setPicked(given.element);
    }
  });
  const element = answer && "element" in answer ? answer.element : null;
  /** The frame has another size (the card opened): what was outlined may be elsewhere in it. */
  const resized = useEffectEvent(() => {
    if (element) asker.current?.again();
  });
  useEffect(() => {
    const page = pageAsker(port, (given, ask) => show(given, ask));
    asker.current = page;
    const size = new ResizeObserver(() => resized());
    size.observe(layer.current as HTMLButtonElement);
    return () => {
      size.disconnect();
      page.stop();
    };
  }, [port]);
  // The keys come here, and go back where they went once it is left; unless they moved on
  // meanwhile (the agent's terminal, after a paste).
  useEffect(() => {
    const before = focusHolder();
    const button = layer.current;
    button?.focus();
    return () => {
      const now = document.activeElement;
      if (!now || now === document.body || now === button) before?.focus();
    };
  }, []);
  const taken = useEffectEvent(() => props.onTaken());
  // Once an element is picked the page is not needed, and what is typed is the note.
  const limit = useEffectEvent(() => (picked ? 1 : THEFTS));
  useEffect(() => {
    // The note's field once there is one: the layer takes no key then.
    const home = () =>
      layer.current?.parentElement?.querySelector<HTMLElement>(".element-send input") ??
      layer.current;
    if (!frame.current) return;
    return keepKeys(frame.current, { home, limit: () => limit(), taken: () => taken() });
  }, [frame]);
  const keys = (e: KeyboardEvent) => {
    const to = STEPS[e.key];
    if (!to && e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    if (to) asker.current?.step(to);
    else onLeave();
  };
  /** The pointer's place in the frame, which fills the layer. */
  const at = (e: { clientX: number; clientY: number; currentTarget: Element }) => {
    const box = e.currentTarget.getBoundingClientRect();
    return { x: e.clientX - box.left, y: e.clientY - box.top };
  };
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
        // WebKit gives a clicked button no focus and takes it from what had it: the keys stay.
        onMouseDown={(e) => e.preventDefault()}
        // A key's click has no place: it picks what is outlined.
        onClick={(e) => asker.current?.pick(e.detail > 0 ? at(e) : undefined)}
      >
        {element && <Outline element={element} />}
      </button>
      <Status answer={picked ? { element: picked } : answer} port={port} taken={props.taken} />
      {picked && <PickedCard worktree={worktree} picked={picked.picked} onLeave={onLeave} />}
    </>
  );
}

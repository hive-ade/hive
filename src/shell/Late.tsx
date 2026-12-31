import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { markdownPart, type Part, usePart } from "../parts";
import { unfocused } from "../viewer/unfocused";
import type { Markdown as MarkdownView } from "./Markdown";

// What shows in the place of a part of the app whose code loads after the first paint (38.26,
// `src/parts.ts`): the part once it is there, at the first render when it came before, else a
// line saying it is on its way, or that it could not be loaded, with a way to try again.
// No `Suspense`: it holds back what replaces its fallback, up to 0.3 s after it showed.

/** Loading, as every view says it (motion.md: a line of text, at once). */
const LOADING = <div className="hint file-why">Loading…</div>;

/** "Loading…" with the keyboard, so what is typed meanwhile goes nowhere, not to a terminal. */
function Held() {
  const line = useRef<HTMLDivElement>(null);
  useEffect(() => line.current?.focus(), []);
  return (
    <div className="hint file-why" ref={line} tabIndex={-1}>
      Loading…
    </div>
  );
}

/**
 * Why a part does not show, for as long as it does not; the button stays while it tries again.
 * `onGone` when it goes with the focus on its button: where it was.
 */
function Failed(props: {
  part: string;
  times: number;
  retry: () => void;
  onGone: (place: HTMLElement) => void;
}) {
  const { part, times, retry } = props;
  const button = useRef<HTMLButtonElement>(null);
  const onGone = useRef(props.onGone);
  useLayoutEffect(() => {
    const el = button.current as HTMLButtonElement;
    const place = el.parentElement?.parentElement as HTMLElement;
    // Before its element is taken off the page, which the focus then falls from.
    return () => {
      if (document.activeElement === el) onGone.current(place);
    };
  }, []);
  return (
    <div className="conflict-banner late-failed" role="alert">
      <span className="conflict-text">
        {times === 1
          ? `Hive could not load ${part}.`
          : `Hive still could not load ${part} (tried ${times} times). Opening Hive again may help.`}
      </span>
      <button
        ref={button}
        type="button"
        className="conflict-choice"
        onClick={() => {
          // WebKit gives a clicked button no focus.
          button.current?.focus();
          retry();
        }}
      >
        Try again
      </button>
    </div>
  );
}

export function Late<T>(props: {
  part: Part<T>;
  /** `late`: it came after this showed, so it takes the focus only if nothing else has it. */
  children: (code: T, late: boolean) => ReactNode;
  /** What shows takes the keyboard as it comes: so does its "Loading…". */
  takesFocus?: boolean;
  /** Shown over "Loading…" and over why it did not come: what needs none of the part's code. */
  meanwhile?: ReactNode;
  /**
   * It came with the focus on "Try again", which is gone: puts it where it goes. Without it, what
   * holds the part gets it, unless the part took it.
   */
  onRetried?: () => void;
}) {
  const { part, children, takesFocus, meanwhile, onRetried } = props;
  const { code, failed } = usePart(part);
  const [late] = useState(code === null);
  // The tries the user asked for that failed too.
  const [again, setAgain] = useState(0);
  // Where "Try again" was when it went with the focus.
  const left = useRef<HTMLElement | null>(null);
  const there = code !== null;
  useEffect(() => {
    const place = left.current;
    left.current = null;
    if (!there || !place) return;
    // Once every effect ran: React's strict mode makes the part's view twice.
    queueMicrotask(() => {
      if (!unfocused(place)) return;
      if (onRetried) return onRetried();
      if (!place.hasAttribute("tabindex")) place.tabIndex = -1;
      place.focus();
    });
  }, [there, onRetried]);
  if (code !== null) return children(code, late);
  if (failed) {
    const retry = async () => {
      if (!(await part.load())) setAgain((n) => n + 1);
    };
    return (
      <>
        {meanwhile}
        <Failed
          part={part.name}
          times={again + 1}
          retry={() => void retry()}
          onGone={(place) => {
            left.current = place;
          }}
        />
      </>
    );
  }
  return (
    <>
      {meanwhile}
      {takesFocus ? <Held /> : LOADING}
    </>
  );
}

/** The Markdown view (`Markdown.tsx`), its code loaded late. */
export function Markdown(props: Parameters<typeof MarkdownView>[0]) {
  return <Late part={markdownPart}>{(code) => <code.Markdown {...props} />}</Late>;
}

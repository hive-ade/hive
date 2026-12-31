import { type ReactNode, useEffect, useRef, useState } from "react";
import { markdownPart, type Part, usePart } from "../parts";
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

/** Why a part does not show, for as long as it does not; the button stays while it tries again. */
function Failed({ part, times, retry }: { part: string; times: number; retry: () => void }) {
  return (
    <div className="conflict-banner late-failed" role="alert">
      <span className="conflict-text">
        {times === 1
          ? `Hive could not load ${part}.`
          : `Hive still could not load ${part} (tried ${times} times). Opening Hive again may help.`}
      </span>
      <button type="button" className="conflict-choice" onClick={retry}>
        Try again
      </button>
    </div>
  );
}

export function Late<T>(props: {
  part: Part<T>;
  children: (code: T) => ReactNode;
  /** What shows takes the keyboard as it comes: so does its "Loading…". */
  takesFocus?: boolean;
  /** It came after "Try again", whose button had the focus: puts it where it goes. */
  onRetried?: () => void;
}) {
  const { part, children, takesFocus, onRetried } = props;
  const { code, failed } = usePart(part);
  // The tries the user asked for that failed too.
  const [again, setAgain] = useState(0);
  const retried = useRef(false);
  const there = code !== null;
  // biome-ignore lint/correctness/useExhaustiveDependencies: once, as the part comes
  useEffect(() => {
    // Once every effect ran: React's strict mode makes the part's view twice.
    if (there && retried.current) queueMicrotask(() => onRetried?.());
  }, [there]);
  if (code !== null) return children(code);
  if (failed) {
    const retry = async () => {
      retried.current = true;
      if (!(await part.load())) setAgain((n) => n + 1);
    };
    return <Failed part={part.name} times={again + 1} retry={() => void retry()} />;
  }
  return takesFocus ? <Held /> : LOADING;
}

/** The Markdown view (`Markdown.tsx`), its code loaded late. */
export function Markdown(props: Parameters<typeof MarkdownView>[0]) {
  return <Late part={markdownPart}>{(code) => <code.Markdown {...props} />}</Late>;
}

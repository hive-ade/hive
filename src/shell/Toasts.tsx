import { XIcon } from "@phosphor-icons/react";
import { type CSSProperties, useEffect } from "react";
import { undoable, undoClose } from "../closed";
import { dismissNotice, type Notice, useHive } from "../store";
import { dismissClosed } from "../terminals";
import { ICON } from "./icons";
import { UpdateCountdown } from "./UpdateSlot";

/** How long a confirmation ("info") shows; its fade (styles.css, `--toast-life`) ends then. */
export const INFO_MS = 4000;

const LIFE = { "--toast-life": `${INFO_MS}ms` } as CSSProperties;

function Toast({ notice: { id, kind, text } }: { notice: Notice }) {
  useEffect(() => {
    if (kind !== "info") return;
    const timer = setTimeout(() => dismissNotice(id), INFO_MS);
    return () => clearTimeout(timer);
  }, [id, kind]);
  return (
    <div className="toast" data-kind={kind} style={LIFE}>
      <span className="toast-text">{text}</span>
      <button
        type="button"
        className="toast-close"
        aria-label="Dismiss"
        onClick={() => dismissNotice(id)}
      >
        <XIcon {...ICON} />
      </button>
    </div>
  );
}

/**
 * The tab closed last (36.20), while it can come back. How many more can is for the eyes only: the
 * region would read the notice again each time one of them is over.
 */
function ClosedTabs() {
  const last = useHive((s) => undoable(s).at(-1)?.label);
  const more = useHive((s) => undoable(s).length - 1);
  if (last === undefined) return null;
  return (
    <div className="toast">
      <span className="toast-text">
        Closed {last}
        {more > 0 && <span aria-hidden="true"> and {more} more</span>}
      </span>
      <button type="button" className="toast-action" onClick={undoClose}>
        Undo
      </button>
      <button type="button" className="toast-close" aria-label="Dismiss" onClick={dismissClosed}>
        <XIcon {...ICON} />
      </button>
    </div>
  );
}

/**
 * The notices (10.3) in the window's bottom-right corner, above the status bar, the newest at
 * the bottom. The region is always there, so a screen reader announces what gets added to it.
 */
export function Toasts() {
  const notices = useHive((s) => s.notices);
  return (
    <div className="toasts" role="status" aria-live="polite" aria-label="Messages">
      <UpdateCountdown />
      {notices.map((n) => (
        <Toast key={n.id} notice={n} />
      ))}
      <ClosedTabs />
    </div>
  );
}

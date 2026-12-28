import { XIcon } from "@phosphor-icons/react";
import { type CSSProperties, Fragment, useEffect, useRef } from "react";
import { undoable, undoClose } from "../closed";
import { afterDismiss, dismissRestored, earlierOf, offerNames, undoLastRestore } from "../restore";
import { dismissNotice, type Notice, useHive } from "../store";
import { dismissClosed } from "../terminals";
import { ICON } from "./icons";
import { moveToasts } from "./toastMotion";
import { UpdateCountdown } from "./UpdateSlot";

/** How long a confirmation ("info") shows; its fade (styles.css, `--toast-life`) ends then. */
export const INFO_MS = 4000;

const LIFE = { "--toast-life": `${INFO_MS}ms` } as CSSProperties;

/**
 * A notice's words: its message, then the literal it ends with (a reason the system gave, a path),
 * under an error's message, in a confirmation's line. A path breaks after a slash, not in a name.
 */
function Words({ kind, text, detail }: Omit<Notice, "id">) {
  if (!detail) return text;
  const what = text.slice(0, text.length - detail.length);
  const [message, colon] = kind === "error" ? [what.slice(0, -2), what.slice(-2)] : [what, ""];
  return (
    <>
      <span className="toast-message">
        {message}
        {colon && <span className="sr-only">{colon}</span>}
      </span>
      <span className="toast-detail">
        {detail.split(/(?<=\/)/).map((part, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: a path's parts, in their order.
          <Fragment key={i}>
            {i > 0 && <wbr />}
            {part}
          </Fragment>
        ))}
      </span>
    </>
  );
}

function Toast({ notice: { id, ...notice } }: { notice: Notice }) {
  const { kind } = notice;
  useEffect(() => {
    if (kind !== "info") return;
    const timer = setTimeout(() => dismissNotice(id), INFO_MS);
    return () => clearTimeout(timer);
  }, [id, kind]);
  return (
    <div className="toast" data-kind={kind} style={LIFE}>
      <span className="toast-text">
        <Words {...notice} />
      </span>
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
 * The last restore (37.13), until it is undone or dismissed; one that stopped says why, and so
 * does an undo that could not be done or stopped, which can be tried again. Those before it are
 * offered once it is undone or dismissed, and counted.
 */
function LastRestore() {
  const last = useHive((s) => s.undoRestore);
  if (!last) return null;
  const { undoing } = last;
  const more = earlierOf(last);
  const next = afterDismiss(last);
  const left = next ? 1 + earlierOf(next) : 0;
  const wrong = undoing
    ? null
    : (last.failed ??
      (last.error && `The ${last.discarded ? "discard" : "restore"} stopped: ${last.error}`));
  return (
    <div className="toast" data-kind={wrong ? "error" : undefined}>
      <span className="toast-text">
        {wrong ? (
          <Words kind="error" text={wrong} detail={wrong} />
        ) : undoing ? (
          `Undoing ${offerNames(last).what}…`
        ) : (
          offerNames(last).done
        )}
        {wrong
          ? left > 0 && <span>{` ${left} more can be undone once this is dismissed.`}</span>
          : more > 0 && !undoing && <span>{` and ${more} more`}</span>}
      </span>
      {/* Not disabled: it would lose the keyboard's focus. */}
      <button
        type="button"
        className="toast-action"
        aria-disabled={undoing}
        onClick={undoLastRestore}
      >
        Undo
      </button>
      <button
        type="button"
        className="toast-close"
        aria-label="Dismiss"
        aria-disabled={undoing && more > 0}
        title={
          left < more
            ? "Dismiss, with the ones before it in this file"
            : more > 0
              ? "Dismiss, and show the one before"
              : undefined
        }
        onClick={dismissRestored}
      >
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
  const region = useRef<HTMLDivElement>(null);
  useEffect(() => moveToasts(region.current as HTMLDivElement), []);
  return (
    <div ref={region} className="toasts" role="status" aria-live="polite" aria-label="Messages">
      <UpdateCountdown />
      {notices.map((n) => (
        <Toast key={n.id} notice={n} />
      ))}
      <LastRestore />
      <ClosedTabs />
    </div>
  );
}

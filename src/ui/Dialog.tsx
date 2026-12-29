import {
  createContext,
  type ReactNode,
  type RefCallback,
  type RefObject,
  use,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";
import { type HiveState, linkDown, openModal, useHive } from "../store";
import { keyText } from "../window";

// One dialog shell (R32.4.2): a native modal dialog (the page behind is inert, Esc closes it)
// with a header (its title, and what it is about), a body and a foot, inside a form when it
// submits. Every dialog with a title uses it, so they open, focus and close alike. Its foot closes
// it and names the key that does (36.1): there is no second way out in the corner.

/** The selected row of the sidebar's tree: the place the window shows. */
const PLACE = ".tree-row .row-main[aria-current='true']";

/**
 * Gives the focus, left on the page's body, back to `before`. The row or button a dialog was
 * opened from may be gone with what it did (an archived or deleted worktree's, the first
 * project's): then to the place now shown.
 */
function refocus(before: HTMLElement) {
  if (document.activeElement !== document.body) return;
  (before.isConnected ? before : document.querySelector<HTMLElement>(PLACE))?.focus();
}

/** The footer's Cancel (`Dialog.Cancel`), which a destructive dialog focuses. */
export const CANCEL = "[data-cancel]";
/** Its submit button (`Dialog.Submit`), for a dialog that only asks to go on (Push). */
export const SUBMIT = "button.primary";

/**
 * Opens a native modal dialog once and focuses `focus` (a selector) inside it, if given. What it
 * returns closes the dialog as React takes it away and gives the focus back to what had it (36.1):
 * closed by its submit, its Cancel or the service's answer, it would be left on the page's body.
 */
export const showModal =
  (focus?: string): RefCallback<HTMLDialogElement> =>
  (dialog) => {
    if (!dialog || dialog.open) return;
    const before = document.activeElement as HTMLElement | null;
    dialog.showModal();
    if (focus) dialog.querySelector<HTMLElement>(focus)?.focus();
    return () => {
      // Closed by the user already (Esc): the browser gave the focus back.
      if (!dialog.open) return;
      // Its `close` event comes later, and is no "close" of the user's.
      const ours = (e: Event) => e.stopImmediatePropagation();
      dialog.addEventListener("close", ours, { capture: true, once: true });
      dialog.close();
      before?.focus();
      // Once React is done: the same change may take `before` away and show another place, or turn
      // it on again (Push…, off while its request ran). Nothing had it (a click, in WebKit):
      // nothing gets it, nor for what was in this dialog.
      if (before && before !== document.body && !dialog.contains(before))
        queueMicrotask(() => refocus(before));
    };
  };

/** `showModal` for a dialog that is open for as long as it is there. */
export const useModal = (focus?: string) => useState(() => showModal(focus))[0];

const closeModal = () => openModal(null);

type Shared = {
  titleId: string;
  close: () => void;
  busy: boolean;
  /** Opened on Cancel. */
  careful: boolean;
  /** Opened on its submit button. */
  onSubmit: boolean;
};
const DialogContext = createContext<Shared>({
  titleId: "",
  close: closeModal,
  busy: false,
  careful: false,
  onSubmit: false,
});

/** The class of a dialog whose rows unfold: its top stays where it opened (38.24). */
export const UNFOLDS = "unfolds";

/**
 * For a row that unfolds in a dialog's body: brings what `ref` holds, the row and what is under
 * it, into view each time it is `open`, as little as it takes; one taller than the body, its top.
 */
export function useUnfolded<T extends HTMLElement>(open: boolean): RefObject<T | null> {
  const ref = useRef<T>(null);
  useEffect(() => {
    if (open) ref.current?.scrollIntoView({ block: "nearest" });
  }, [open]);
  return ref;
}

/**
 * A dialog's request, from its submit to the service's answer: `waiting` until `refusal` finds a
 * new one, the role is refused `request` (a toast says it), the request could not be sent (the
 * transport's toast says it), or its host's link ends, which leaves the answer unknown: `lost`
 * (the local service's end takes the dialog away).
 * A success closes the dialog. A second Enter meanwhile sends nothing. Cancel stays: an answer
 * that never comes does not hold the user.
 */
export function useWaiting(refusal: (s: HiveState) => unknown) {
  const [state, setState] = useState({ waiting: false, lost: false });
  const stop = useRef<(() => void) | null>(null);
  useEffect(() => () => stop.current?.(), []);
  const wait = (request: string, send: () => Promise<unknown>) => {
    if (stop.current) return;
    const before = useHive.getState();
    const { host, notAllowed } = before;
    const refused = refusal(before);
    const unsubscribe = useHive.subscribe((s) => {
      const now = refusal(s);
      const barred = s.notAllowed !== notAllowed && s.notAllowed;
      if (now && now !== refused) end(false);
      else if (barred && barred.request === request && barred.host === host) end(false);
      else if (s.host !== host || linkDown(s, host)) end(true);
    });
    const mine = () => {
      unsubscribe();
      stop.current = null;
    };
    const end = (lost: boolean) => {
      mine();
      setState({ waiting: false, lost });
    };
    stop.current = mine;
    setState({ waiting: true, lost: false });
    send().catch(() => stop.current === mine && end(false));
  };
  /** What was lost was read: the user edits what was asked. */
  const edited = () => setState((now) => (now.lost ? { ...now, lost: false } : now));
  return { ...state, wait, edited };
}

type Common = {
  /** Classes besides `dialog`, e.g. `settings`. */
  className?: string;
  /** Closing it (Cancel, Esc). Defaults to `openModal(null)`. */
  onClose?: () => void;
  /** Wraps the content in a form whose submit (Enter, the submit button) runs this. */
  onSubmit?: () => void;
  /** Its request is running: Esc does not close it, nor can Cancel. */
  busy?: boolean;
  children: ReactNode;
};

/**
 * Opened on `focus` (a selector), else where the browser puts it; or `destructive` (its action
 * deletes, R32.4.1): opened on Cancel, so Enter cancels, and on Cancel again when `refusal`
 * comes (its button turns into "… anyway").
 */
type Focus =
  | { destructive?: false; focus?: string; refusal?: never }
  | { destructive: true; focus?: never; refusal?: string | null };

export function Dialog(props: Common & Focus) {
  const { className, onClose = closeModal, onSubmit, busy = false, children } = props;
  const titleId = useId();
  const node = useRef<HTMLDialogElement | null>(null);
  const focus = props.destructive ? CANCEL : props.focus;
  const [modal] = useState(() => {
    const open = showModal(focus);
    return (dialog: HTMLDialogElement | null) => {
      node.current = dialog;
      return open(dialog);
    };
  });
  const refusal = props.destructive ? props.refusal : null;
  useEffect(() => {
    if (refusal) node.current?.querySelector<HTMLElement>(CANCEL)?.focus();
  }, [refusal]);
  return (
    <DialogContext
      value={{
        titleId,
        close: onClose,
        busy,
        careful: focus === CANCEL,
        onSubmit: focus === SUBMIT,
      }}
    >
      <dialog
        className={className ? `dialog ${className}` : "dialog"}
        aria-labelledby={titleId}
        ref={modal}
        onCancel={(e) => {
          if (busy) e.preventDefault();
        }}
        onClose={onClose}
      >
        {onSubmit ? (
          <form
            onSubmit={(e) => {
              e.preventDefault();
              onSubmit();
            }}
          >
            {children}
          </form>
        ) : (
          children
        )}
      </dialog>
    </DialogContext>
  );
}

/** The dialog's title, and what it is about (a project, a branch), in the terminal's font. */
function Header({ children, subject }: { children: ReactNode; subject?: ReactNode }) {
  const { titleId } = use(DialogContext);
  return (
    <header>
      <h2 id={titleId}>{children}</h2>
      {subject && <span className="dialog-subject">{subject}</span>}
    </header>
  );
}

function Body({ className, children }: { className?: string; children: ReactNode }) {
  return <div className={className ? `dialog-body ${className}` : "dialog-body"}>{children}</div>;
}

/**
 * One name and its literal of the plain line: "folder .claude/worktrees/fix-cart/". A long literal
 * is cut at its end and whole in its `title`; one not known yet (a refused name) is a dash.
 */
export function Fact(props: { name: string; children: string; note?: string }) {
  return (
    <>
      <span>{props.name} </span>
      <b title={props.children}>
        {props.children || "—"}
        {props.note && <i> {props.note}</i>}
      </b>
    </>
  );
}

/** The dialog's foot: the plain line (`line`: what will exist, where) and the actions. */
function Footer({ children, line }: { children: ReactNode; line?: ReactNode }) {
  return (
    <footer>
      {line && <div className="fact">{line}</div>}
      {children}
    </footer>
  );
}

/** The key that does what its button does, drawn by the stylesheet: the button's text and its
 * name for a screen reader are its words alone. */
const KeyCap = ({ keys }: { keys: string }) => (
  <span className="key-cap" aria-hidden="true" data-key={keyText(keys)} />
);

/** The footer's button that closes the dialog ("Cancel", or e.g. "Close"); off while busy. */
function Cancel({ children = "Cancel" }: { children?: ReactNode }) {
  const { close, busy } = use(DialogContext);
  return (
    <button type="button" className="secondary" data-cancel="" disabled={busy} onClick={close}>
      {children}
      <KeyCap keys="Esc" />
    </button>
  );
}

/**
 * The foot's button that submits, with the key that does; a dialog opened on Cancel names none,
 * since Enter there cancels. One opened on this button while it waits for the service's answer
 * (Push) takes the focus from Cancel the first time it can be pressed, and never after: a request that
 * failed, or the person, has put it where it is. `waiting` for the answer (`useWaiting`) it is not
 * `disabled`, which would lose the keyboard's focus.
 */
function Submit(props: { children: ReactNode; disabled?: boolean; waiting?: boolean }) {
  const { children, disabled, waiting } = props;
  const { careful, onSubmit } = use(DialogContext);
  const button = useRef<HTMLButtonElement>(null);
  const offered = useRef(false);
  useEffect(() => {
    if (!onSubmit || disabled || offered.current) return;
    offered.current = true;
    if (document.activeElement?.matches(CANCEL)) button.current?.focus();
  }, [onSubmit, disabled]);
  return (
    <button
      ref={button}
      type="submit"
      className="primary"
      disabled={disabled}
      aria-disabled={waiting || undefined}
    >
      {children}
      {!careful && <KeyCap keys="Enter" />}
    </button>
  );
}

Dialog.Header = Header;
Dialog.Body = Body;
Dialog.Footer = Footer;
Dialog.Cancel = Cancel;
Dialog.Submit = Submit;

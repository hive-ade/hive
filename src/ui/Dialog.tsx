import { createContext, type ReactNode, use, useEffect, useId, useRef } from "react";
import { CloseIcon } from "../shell/icons";
import { openModal } from "../store";

// One dialog shell (R32.4.2): a native modal dialog (the page behind is inert, Esc closes it)
// with a header (its title and a "Close (Esc)" button), a body and a footer, inside a form when
// it submits. Every dialog with a title uses it, so they open, focus and close alike.

/** The footer's Cancel (`Dialog.Cancel`), which a destructive dialog focuses. */
export const CANCEL = "[data-cancel]";

/** Opens a native modal dialog once and focuses `focus` (a selector) inside it, if given. */
export const showModal = (focus?: string) => (dialog: HTMLDialogElement | null) => {
  if (dialog && !dialog.open) {
    dialog.showModal();
    if (focus) dialog.querySelector<HTMLElement>(focus)?.focus();
  }
};

const closeModal = () => openModal(null);

type Shared = { titleId: string; close: () => void; busy: boolean };
const DialogContext = createContext<Shared>({ titleId: "", close: closeModal, busy: false });

type Common = {
  /** Classes besides `dialog`, e.g. `settings`. */
  className?: string;
  /** Closing it (its header's button, Cancel, Esc). Defaults to `openModal(null)`. */
  onClose?: () => void;
  /** Wraps the content in a form whose submit (Enter, the submit button) runs this. */
  onSubmit?: () => void;
  /** Its request is running: Esc does not close it, nor can its header or Cancel. */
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
  const refusal = props.destructive ? props.refusal : null;
  useEffect(() => {
    if (refusal) node.current?.querySelector<HTMLElement>(CANCEL)?.focus();
  }, [refusal]);
  return (
    <DialogContext value={{ titleId, close: onClose, busy }}>
      <dialog
        className={className ? `dialog ${className}` : "dialog"}
        aria-labelledby={titleId}
        ref={(dialog) => {
          node.current = dialog;
          showModal(focus)(dialog);
        }}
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

/** The dialog's title, and its "Close (Esc)" button unless it is busy. */
function Header({ children }: { children: ReactNode }) {
  const { titleId, close, busy } = use(DialogContext);
  return (
    <header>
      <h2 id={titleId}>{children}</h2>
      {!busy && (
        <button type="button" className="ghost" title="Close (Esc)" onClick={close}>
          <CloseIcon />
        </button>
      )}
    </header>
  );
}

function Body({ className, children }: { className?: string; children: ReactNode }) {
  return <div className={className ? `dialog-body ${className}` : "dialog-body"}>{children}</div>;
}

function Footer({ children }: { children: ReactNode }) {
  return <footer>{children}</footer>;
}

/** The footer's button that closes the dialog ("Cancel", or e.g. "Close"); off while busy. */
function Cancel({ children = "Cancel" }: { children?: ReactNode }) {
  const { close, busy } = use(DialogContext);
  return (
    <button type="button" className="secondary" data-cancel="" disabled={busy} onClick={close}>
      {children}
    </button>
  );
}

Dialog.Header = Header;
Dialog.Body = Body;
Dialog.Footer = Footer;
Dialog.Cancel = Cancel;

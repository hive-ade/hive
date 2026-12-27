import { type KeyboardEvent, type ReactNode, useId, useRef, useState } from "react";
import { ChevronIcon } from "./icons";

/**
 * The bell's one row for several, in its menu: agents that stopped together (36.11), or what
 * happened while the user was away (36.13), which may hold the former. Choosing it shows or hides
 * their own rows (`children`) under it. → shows them, then goes to the first; ← hides them, from
 * any of them too.
 */
export function StopGroup(props: {
  /** "12 agents stopped: Work's limit". */
  text: string;
  /** A second line: what the rows are, in short. */
  note?: string;
  /** Its icon: the state cell of its agents. */
  icon: ReactNode;
  /** How long ago, at its end. */
  time: ReactNode;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const row = useRef<HTMLButtonElement>(null);
  const items = useRef<HTMLDivElement>(null);
  const forward = (e: KeyboardEvent) => {
    if (e.key !== "ArrowRight") return;
    e.preventDefault();
    if (open) items.current?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
    else setOpen(true);
  };
  const back = (e: KeyboardEvent) => {
    // Closed, it leaves ← to the group it is in, if any.
    if (e.key !== "ArrowLeft" || !open) return;
    e.preventDefault();
    e.stopPropagation();
    row.current?.focus();
    setOpen(false);
  };
  return (
    // No role: its rows are the menu's own.
    <div role="none" onKeyDown={back}>
      <button
        ref={row}
        type="button"
        role="menuitem"
        className="inbox-group"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onClick={() => setOpen(!open)}
        onKeyDown={forward}
      >
        {props.icon}
        {props.note ? (
          <span className="inbox-lines">
            <span className="label">{props.text}</span>
            <span className="inbox-note">{props.note}</span>
          </span>
        ) : (
          <span className="label">{props.text}</span>
        )}
        {props.time}
        <ChevronIcon open={open} />
      </button>
      {open && (
        // biome-ignore lint/a11y/useSemanticElements: a fieldset is no part of a menu
        <div ref={items} id={id} role="group" aria-label={props.text} className="inbox-group-rows">
          {props.children}
        </div>
      )}
    </div>
  );
}

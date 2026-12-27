import { type KeyboardEvent, type ReactNode, useId, useRef, useState } from "react";
import type { AgentState } from "../protocol";
import { ChevronIcon } from "./icons";
import { StateCell } from "./StateCell";

/**
 * The bell's one row for agents that stopped together (36.11), in its menu: choosing it shows or
 * hides their own rows (`children`) under it. → shows them, then goes to the first; ← hides them,
 * from any of them too.
 */
export function StopGroup(props: {
  /** "12 agents stopped: Work's limit". */
  text: string;
  state: AgentState;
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
    if (e.key !== "ArrowLeft") return;
    e.preventDefault();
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
        <StateCell state={props.state} />
        <span className="label">{props.text}</span>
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

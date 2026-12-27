import { createContext, type ReactNode, use, useId } from "react";
import { SearchIcon } from "../shell/icons";
import { composing, keyText } from "../window";
import { useModal } from "./Dialog";

// A dialog that asks for one row of a list (36.1): the palette and its lists, the worktree and the
// commit pickers. The field keeps the focus while the arrows move through the rows, so it is a
// combobox naming the row picked (`aria-activedescendant`): a screen reader reads it as it moves.

type Rows = {
  id: string;
  index: number;
  onHover: (i: number) => void;
  onPick: (i: number) => void;
};
/** Null outside a `Picker`, where no row is ever drawn. */
const RowsContext = createContext<Rows | null>(null);

/** The id of the row `i` of the list `id`, which `aria-activedescendant` names. */
export const rowId = (id: string, i: number) => `${id}-${i}`;

export function Picker(props: {
  /** The dialog's name, and its list's. */
  label: string;
  className?: string;
  placeholder: string;
  /** The field's name; its placeholder without one. */
  search?: string;
  query: string;
  onQuery: (query: string) => void;
  /** The row picked, of `count`; the arrows ask for another, the pointer over one for that one. */
  index: number;
  count: number;
  onMove: (i: number) => void;
  onHover: (i: number) => void;
  onPick: (i: number) => void;
  onClose: () => void;
  /** What Enter does, in the foot. */
  action: string;
  /** Its `PickerRow`s, in `PickerGroup`s or not. */
  children: ReactNode;
  /** Said under the rows, or in their place: loading, nothing found, more than shown. */
  note?: ReactNode;
}) {
  const { index, count, onClose } = props;
  const id = useId();
  const modal = useModal();
  return (
    // A native modal dialog: the page behind is inert and Esc closes it.
    <dialog
      className={props.className ? `dialog picker ${props.className}` : "dialog picker"}
      aria-label={props.label}
      ref={modal}
      onClose={onClose}
      // A click outside the picker lands on the dialog itself (its backdrop): it closes.
      onClick={(e) => e.target === e.currentTarget && onClose()}
      onKeyDown={(e) => {
        if (e.key === "ArrowDown") props.onMove(Math.max(0, Math.min(count - 1, index + 1)));
        else if (e.key === "ArrowUp") props.onMove(Math.max(0, index - 1));
        else if (e.key === "Enter" && !composing(e.nativeEvent)) props.onPick(index);
        else return;
        e.preventDefault();
      }}
    >
      <label className="picker-search">
        <SearchIcon />
        <input
          role="combobox"
          aria-label={props.search ?? props.placeholder}
          aria-expanded="true"
          aria-autocomplete="list"
          aria-controls={id}
          aria-activedescendant={index >= 0 && index < count ? rowId(id, index) : undefined}
          value={props.query}
          onChange={(e) => props.onQuery(e.target.value)}
          placeholder={props.placeholder}
          spellCheck={false}
          autoComplete="off"
        />
      </label>
      <div className="picker-list" role="listbox" id={id} aria-label={props.label}>
        <RowsContext value={{ id, index, onHover: props.onHover, onPick: props.onPick }}>
          {props.children}
        </RowsContext>
      </div>
      {props.note && (
        <div className="picker-note" role="status">
          {props.note}
        </div>
      )}
      <footer className="picker-hints">
        {[
          ["↑↓", "navigate"],
          [keyText("Enter"), props.action],
          [keyText("Esc"), "close"],
        ].map(([key, does]) => (
          <span key={does}>
            <kbd>{key}</kbd>
            {does}
          </span>
        ))}
      </footer>
    </dialog>
  );
}

/** Row `i` of the list, from 0 over every group; the picked one scrolls into view. */
export function PickerRow(props: {
  i: number;
  className?: string;
  "data-agent"?: boolean;
  children: ReactNode;
}) {
  const { i, className } = props;
  const { id, index, onHover, onPick } = use(RowsContext) as Rows;
  const picked = i === index;
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: the field keeps the focus and handles the keys.
    <div
      id={rowId(id, i)}
      role="option"
      tabIndex={-1}
      aria-selected={picked}
      className={className ? `picker-row ${className}` : "picker-row"}
      data-agent={props["data-agent"]}
      ref={picked ? (row) => row?.scrollIntoView({ block: "nearest" }) : undefined}
      // Not on entering: a pointer at rest where the list opens or scrolls picks nothing (36.16).
      onMouseMove={() => onHover(i)}
      // The focus stays in the field.
      onMouseDown={(e) => e.preventDefault()}
      onClick={() => onPick(i)}
    >
      {props.children}
    </div>
  );
}

/** Rows under a heading, which is the group's name and no row of the list. */
export function PickerGroup({ name, children }: { name: string; children: ReactNode }) {
  const id = useId();
  return (
    // biome-ignore lint/a11y/useSemanticElements: a listbox's groups are role="group" (ARIA).
    <div role="group" aria-labelledby={id}>
      <div id={id} className="picker-heading" role="presentation">
        {name}
      </div>
      {children}
    </div>
  );
}

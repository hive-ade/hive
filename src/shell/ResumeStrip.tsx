import { XIcon } from "@phosphor-icons/react";
import { type FocusEvent, type MouseEvent, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useShallow } from "zustand/react/shallow";
import { agentHost, sessionOf } from "../hosts";
import type { Agent } from "../protocol";
import { closeCard, expandCard, inDialog } from "../resumeCard";
import { shortcut } from "../shortcuts";
import { everyHost, type HiveState, noteOn, type ResumeCard, useHive } from "../store";
import { shownTerminals } from "../tabs";
import { endSearch, inTerminal, paneOf } from "../terminals";
import { transport } from "../transport";
import { composing } from "../window";
import { ChevronIcon, ICON } from "./icons";
import { Scroller } from "./Scroller";

// 36.12: the resume card, a strip over the top of an agent's pane when its user comes back after
// a while: their last prompt, its last answer, the files of its last turn and their own notes.
// It is laid over the terminal and never takes room from it, so nothing the agent draws moves;
// it never takes the keyboard by itself, and typing in the terminal puts it away.

/** The most files named, whatever a remote service sends. */
const FILES = 50;

/** The most characters a note takes (the service cuts there too). */
export const NOTE_MOST = 500;

/** The keys that type nothing by themselves. */
const MODIFIERS = ["Shift", "Control", "Alt", "Meta", "CapsLock", "Fn"];

/** Whether `event`, in a terminal, is typed into it: not a modifier alone, nor an app shortcut. */
const typed = (event: KeyboardEvent): boolean =>
  !MODIFIERS.includes(event.key) && !event.metaKey && shortcut(event) === null;

/**
 * A click on the strip's buttons takes the keyboard from nothing: the terminal keeps it (WebKit
 * would leave it nowhere).
 */
const keepFocus = (event: MouseEvent) => event.preventDefault();

/** The agent whose card is open over terminal `id`: most of the time no card is. */
function carded(s: HiveState, id: number): Agent | null {
  const keys = Object.keys(s.resumeCards);
  if (keys.length === 0) return null;
  const { agents } = everyHost(s);
  return keys.map((key) => agents[key]).find((agent) => agent?.terminal === id) ?? null;
}

/** The strips of the panes shown: a split's two terminals each have their own. */
export function ResumeStrips() {
  const panes = useHive(useShallow(shownTerminals));
  return panes.map((id) => <PaneStrip key={id} id={id} />);
}

function PaneStrip({ id }: { id: number }) {
  const agent = useHive((s) => carded(s, id));
  const card = useHive((s) => (agent ? s.resumeCards[agent.id] : undefined));
  // The search bar is in the same place, and was asked for.
  const searched = useHive((s) => s.terminalSearch === id);
  const pane = paneOf(id);
  if (!agent || !card || !pane || searched) return null;
  return createPortal(<Strip key={agent.id} agent={agent} card={card} pane={pane} />, pane);
}

function Strip({ agent, card, pane }: { agent: Agent; card: ResumeCard; pane: HTMLElement }) {
  const { id: key, terminal, worktree } = agent;
  const { expanded, asked, turn } = card;
  const host = agentHost(key);
  const session = sessionOf(key);
  const note = useHive((s) => noteOn(s, host, { kind: "session", id: session }));
  const treeNote = useHive((s) =>
    worktree ? noteOn(s, host, { kind: "worktree", path: worktree }) : undefined,
  );
  const dialog = useHive((s) => inDialog(everyHost(s).agentStates[key]?.state));
  const details = useId();
  const toggle = useRef<HTMLButtonElement>(null);
  /** Whether the keyboard is in the strip, and in its note. */
  const [within, setWithin] = useState(false);
  const [typing, setTyping] = useState(false);
  // It gives way to the agent's dialog, but never under a note being typed: the rest of it would
  // go nowhere, or answer the dialog.
  const covered = dialog && !typing;

  useEffect(() => {
    if (covered) closeCard(key);
  }, [covered, key]);
  useEffect(() => {
    if (asked && expanded) toggle.current?.focus();
  }, [asked, expanded]);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (inTerminal(event.target) && typed(event)) closeCard(key);
    };
    const onPaste = (event: Event) => {
      if (inTerminal(event.target)) closeCard(key);
    };
    // Before the terminal, which keeps its keys to itself.
    pane.addEventListener("keydown", onKey, true);
    pane.addEventListener("paste", onPaste, true);
    return () => {
      pane.removeEventListener("keydown", onKey, true);
      pane.removeEventListener("paste", onPaste, true);
    };
  }, [pane, key]);

  const files = turn?.files?.total ? turn.files : null;
  const empty = !turn?.prompt && !turn?.answer && !files && !note && !treeNote;
  // Opened by itself, it shows only once it has something to say: the notes alone while the
  // service cannot tell the turn (its link is down).
  if (covered || (empty && !asked)) return null;
  const close = () => {
    closeCard(key);
    endSearch(terminal);
  };
  return (
    <section
      className="resume-strip"
      aria-label="Resume card"
      // No stop of Tab's: a click on its text leaves the keyboard here, where Esc closes it.
      tabIndex={-1}
      onFocus={(e: FocusEvent<HTMLElement>) => {
        setWithin(true);
        setTyping(e.target instanceof HTMLInputElement);
      }}
      onBlur={(e: FocusEvent<HTMLElement>) => {
        if (e.currentTarget.contains(e.relatedTarget)) return;
        setWithin(false);
        setTyping(false);
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || composing(e.nativeEvent)) return;
        e.preventDefault();
        close();
      }}
    >
      <div className="resume-bar">
        <button
          ref={toggle}
          type="button"
          className="resume-toggle"
          aria-expanded={expanded}
          aria-controls={expanded ? details : undefined}
          onMouseDown={keepFocus}
          onClick={() => {
            // The keyboard was perhaps in what folds away.
            if (within) toggle.current?.focus();
            expandCard(key, !expanded);
          }}
        >
          <ChevronIcon open={expanded} />
          <span className="resume-line">
            {(note ?? treeNote) && (
              <span className="resume-note">
                <b>Note:</b> {note ?? treeNote}
              </span>
            )}
            {turn?.prompt && (
              <span>
                <b>You asked:</b> {turn.prompt}
              </span>
            )}
            {!turn?.prompt && turn?.answer && (
              <span>
                <b>It answered:</b> {turn.answer}
              </span>
            )}
            {files && !note && !treeNote && !turn?.prompt && !turn?.answer && (
              <span>Files of the last turn: {files.total}</span>
            )}
            {empty && (turn ? "Nothing to resume yet" : "Reading the session…")}
          </span>
        </button>
        <button
          type="button"
          className="ghost"
          title={within ? "Close (Esc)" : "Close"}
          aria-label="Close the resume card"
          onMouseDown={keepFocus}
          onClick={close}
        >
          <XIcon {...ICON} />
        </button>
      </div>
      {expanded && (
        <Scroller id={details} className="resume-details" label="Last turn">
          <dl>
            {turn?.prompt && <Part name="You asked">{turn.prompt}</Part>}
            {turn?.answer && <Part name="It answered">{turn.answer}</Part>}
            {files && (
              <Part name={`Files of the last turn (${files.total})`}>
                <Files paths={files.paths} total={files.total} />
              </Part>
            )}
            {treeNote && <Part name="Note on the worktree">{treeNote}</Part>}
          </dl>
          {worktree && <NoteField session={session} host={host} note={note ?? ""} />}
        </Scroller>
      )}
    </section>
  );
}

function Part({ name, children }: { name: string; children: React.ReactNode }) {
  return (
    <div>
      <dt>{name}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function Files({ paths, total }: { paths: string[]; total: number }) {
  const shown = paths.slice(0, FILES);
  return (
    <ul>
      {shown.map((path) => (
        <li key={path}>{path}</li>
      ))}
      {total > shown.length && <li className="resume-more">and {total - shown.length} more</li>}
    </ul>
  );
}

/**
 * The note on the session, saved on Enter, when the field is left and when it goes with what is
 * typed in it (the card folded or closed, another tab, the search, the agent ended).
 */
function NoteField(props: { session: string; host: string | null; note: string }) {
  const { session, host, note } = props;
  /** What is typed and not known to be saved; null: the note shows. */
  const [draft, setDraft] = useState<string | null>(null);
  /** The last text sent to be saved. */
  const [sent, setSent] = useState<string | null>(null);
  const [last, setLast] = useState(note);
  if (note !== last) {
    setLast(note);
    // The note changed: what was sent is saved. What was typed since is newer, and stays.
    if (draft === sent) setDraft(null);
  }
  const leaving = useRef(() => {});
  const save = () => {
    if (draft === null || draft.trim() === note) return;
    setSent(draft);
    // The field may go before it renders again: this text is sent once.
    leaving.current = () => {};
    void transport.setNote({ kind: "session", id: session }, draft, host);
  };
  useEffect(() => {
    leaving.current = () => {
      if (draft !== sent) save();
    };
  });
  useEffect(() => () => leaving.current(), []);
  const id = useId();
  return (
    <div className="resume-field">
      <label htmlFor={id}>Note on this session</label>
      <input
        id={id}
        type="text"
        autoComplete="off"
        maxLength={NOTE_MOST}
        placeholder="What to do when you are back"
        value={draft ?? note}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={save}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !composing(e.nativeEvent)) save();
        }}
      />
    </div>
  );
}

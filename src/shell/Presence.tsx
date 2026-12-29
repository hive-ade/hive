import type { CSSProperties } from "react";
import { useShallow } from "zustand/react/shallow";
import { follow, followed, stopFollowing } from "../following";
import {
  chipColor,
  initials,
  inWorktree,
  onFile,
  onTerminal,
  people,
  personKey,
  placeText,
  shownName,
} from "../presence";
import type { PresencePerson } from "../protocol";
import { type OpenFile, useHive } from "../store";

// Presence on a shared Hive (29.15, spike §6): a chip per person, their initials on the colour
// the service picked, in the title bar (a click follows them), on the sidebar row of the
// worktree they are in and on the tab they have open. Away and reconnecting chips are dimmed.

/** One person's chip: a button that follows them, or (`still`) a mark in a row or a tab. */
function Chip({ person, still = false }: { person: PresencePerson; still?: boolean }) {
  const tip = useHive((s) => placeText(s, person));
  const style = { "--chip": chipColor(person.color) } as CSSProperties;
  const state = person.reconnecting ? "reconnecting" : person.away ? "away" : undefined;
  if (still) {
    return (
      <span className="presence-chip" style={style} data-state={state} title={tip} aria-hidden>
        {initials(person)}
      </span>
    );
  }
  return (
    <button
      type="button"
      className="presence-chip"
      style={style}
      data-state={state}
      title={`${tip}\nClick to follow`}
      // The initials shown are in the name too (WCAG 2.5.3, label in name).
      aria-label={`Follow ${tip} · ${initials(person)}`}
      onClick={() => follow(person)}
    >
      {initials(person)}
    </button>
  );
}

/** Names `list` for a screen reader: "Bob and Carol are here". */
function hereText(list: PresencePerson[]): string {
  const names = list.map(shownName);
  const last = names.pop() as string;
  const all = names.length > 0 ? `${names.join(", ")} and ${last}` : last;
  return `${all} ${names.length > 0 ? "are" : "is"} here`;
}

/** The chips of the people in `list`, as one mark of a row or a tab; nothing for none. */
function Marks({ list }: { list: PresencePerson[] }) {
  if (list.length === 0) return null;
  return (
    <span className="presence-marks" role="img" aria-label={hereText(list)}>
      {list.map((p) => (
        <Chip key={personKey(p)} person={p} still />
      ))}
    </span>
  );
}

/** The people in the worktree at `path`, on its sidebar row. */
export function WorktreePresence({ path }: { path: string }) {
  const list = useHive(useShallow((s) => inWorktree(people(s), path)));
  return <Marks list={list} />;
}

/** The people on the shared terminal `id` (29.14b), on its tab and its agent's row. */
export function TerminalPresence({ id }: { id: number | undefined }) {
  const list = useHive(useShallow((s) => onTerminal(people(s), id)));
  return <Marks list={list} />;
}

/** The people with file `file` open, on its tab. */
export function FilePresence({ file }: { file: OpenFile }) {
  const list = useHive(useShallow((s) => onFile(people(s), file)));
  return <Marks list={list} />;
}

/**
 * The title bar's chips, one per other app on the shown host's shared service (a click follows
 * it), and while this app follows one, "Following Bob · Stop".
 */
export function TitlePresence() {
  const list = useHive(useShallow(people));
  const leader = useHive(followed);
  if (list.length === 0) return null;
  return (
    <div className="titlebar-presence">
      {/* Always here, empty until one is followed: a status added with its text is not announced. */}
      <span className="said-region" role="status">
        {leader && (
          <span className="following-bar" data-following>
            Following {shownName(leader)}
            <span aria-hidden> · </span>
            <button type="button" className="following-stop" onClick={stopFollowing}>
              Stop
            </button>
          </span>
        )}
      </span>
      <ul className="presence-chips" aria-label="People here">
        {list.map((p) => (
          <li key={personKey(p)}>
            <Chip person={p} />
          </li>
        ))}
      </ul>
    </div>
  );
}

import type { DiffBase, PastTurn, RestoreFrom, TurnFiles } from "./protocol";
import {
  type HiveState,
  openModal,
  setDiffBase,
  showPanelView,
  type UndoRestore,
  useHive,
} from "./store";
import { transport } from "./transport";
import { dayClock } from "./usage";

// The turn history of a worktree and its restores (37.13). The service keeps the turns, says what
// a restore would change and does it: here only what is asked, and its words.

/** When a turn started, on the user's clock: "Mon 14:05" (they are kept for a week). */
export const turnTime = (ms: number) => dayClock(ms / 1000);

/** `n` files, said. */
export const filesText = (n: number) => `${n} file${n === 1 ? "" : "s"}`;

/** "3 files: a.ts, b.ts…", or that none changed. */
export function changedText(files: TurnFiles | null): string {
  if (!files) return "files not known";
  if (files.total === 0) return "no files changed";
  const more = files.total > files.paths.length ? "…" : "";
  return `${filesText(files.total)}: ${files.paths.join(", ")}${more}`;
}

/** The turn kept of the worktree `path` that `base` names, if the history listed it. */
export const turnAt = (s: HiveState, path: string, base: DiffBase): PastTurn | undefined =>
  typeof base === "object" && "past_turn" in base
    ? s.turns[path]?.turns.find(
        (t) => t.session === base.past_turn.session && t.n === base.past_turn.n,
      )
    : undefined;

/** What the Diff compared with `base` can restore: its turn; null for a base that is none. */
export function restoreFrom(base: DiffBase): RestoreFrom | null {
  if (typeof base === "string") return null;
  if ("turn" in base) return { turn: { session: base.turn.session, n: null } };
  return "past_turn" in base ? { turn: { ...base.past_turn } } : null;
}

/** The turn `asked`, a session's last one without `n`, as the Diff or the history lists it. */
const turnOf = (
  s: HiveState,
  path: string,
  { session, n }: { session: string; n: number | null },
) =>
  n === null
    ? s.changes[path]?.turns?.find((t) => t.session === session)
    : s.turns[path]?.turns.find((t) => t.session === session && t.n === n);

/** Whether the files `from` puts back were kept only after the turn had begun to edit. */
export const isLate = (s: HiveState, path: string, from: RestoreFrom): boolean =>
  "turn" in from && turnOf(s, path, from.turn)?.late === true;

/** The moment `from` puts the files of the worktree `path` back to, said after "as they were ". */
export function momentText(s: HiveState, path: string, from: RestoreFrom): string {
  const listed = s.turns[path];
  if ("save" in from) {
    const save = listed?.saves.find((x) => x.id === from.save.id);
    const what = save?.undo ? "undo" : "restore";
    return save ? `before the ${what} of ${turnTime(save.made_ms)}` : "before that restore";
  }
  const turn = turnOf(s, path, from.turn);
  return turn
    ? `when a turn of ${turn.title} started, ${turnTime(turn.started_ms)}`
    : "when that turn started";
}

export const openTurnHistory = (path: string) => openModal("turn-history", null, path);

/** Compares the worktree at `path`, the one shown, with `turn`, in the Diff view. */
export function compareWith(path: string, { session, n }: PastTurn): void {
  setDiffBase(path, { past_turn: { session, n } });
  showPanelView("changes");
}

/** Asks, with what it changes, before restoreAsked the worktree `path`, or its one `file`. */
export function askRestore(path: string, from: RestoreFrom, file: string | null = null): void {
  openModal("restore", null, path);
  useHive.setState({
    restoreAsked: { path, from, file, plan: null, busy: false, refused: null },
  });
}

/** `what` of `host` (null: this Mac's service), as what is asked of one is kept. */
export const onHostKey = (host: string | null, what: string) => `${host ?? ""}\n${what}`;

/** `asked` (`HiveState.restores`) without one restore of the worktree `path` of `host`. */
export function restoreAnswered(asked: string[], host: string | null, path: string): string[] {
  const at = asked.indexOf(onHostKey(host, path));
  return asked.filter((_, i) => i !== at);
}

/** The user agreed to the plan shown: the service restores as it says, or not at all. */
export function confirmRestore(): void {
  const { restoreAsked, restores, host } = useHive.getState();
  if (!restoreAsked?.plan || restoreAsked.busy) return;
  const { path, from, file, plan } = restoreAsked;
  useHive.setState({
    restoreAsked: { ...restoreAsked, busy: true, refused: null },
    restores: [...restores, onHostKey(host, path)],
  });
  transport.restore(path, from, file, plan.token).catch((error: unknown) => {
    useHive.setState((s) => ({
      restoreAsked: { ...restoreAsked, busy: false, refused: String(error) },
      restores: restoreAnswered(s.restores, host, path),
    }));
  });
}

/** The most Undos offered one after the other: as many as the service keeps of a worktree. */
export const OFFERS = 20;

/** `offer` and those before it, `most` in all, none of them running. */
const cut = (offer: UndoRestore | null | undefined, most: number): UndoRestore | undefined =>
  offer && most > 0
    ? { ...offer, undoing: false, earlier: cut(offer.earlier, most - 1) }
    : undefined;

/** `offer` as the Undo to show, over the one that `s` shows. */
export const offered = (
  { undoRestore }: HiveState,
  offer: Omit<UndoRestore, "undoing" | "failed" | "earlier">,
): UndoRestore => ({
  ...offer,
  undoing: false,
  failed: null,
  earlier: cut(undoRestore, OFFERS - 1),
});

/** How many are offered once `offer` is undone or dismissed. */
export const earlierOf = ({ earlier }: UndoRestore): number =>
  earlier ? 1 + earlierOf(earlier) : 0;

/** `offer` said: `done`, and `what` it was, after "undo". */
export function offerNames({ discarded, counts, files }: UndoRestore) {
  if (discarded === undefined) return { done: `Restored ${filesText(files)}`, what: "the restore" };
  const where = `a change in ${discarded.split("/").at(-1)}`;
  const done = `Discarded ${where}${counts ? ` (${counts})` : ""}`;
  return { done, what: `the discard of ${where}` };
}

/** `offer` and those before it, without the discards in the file of `kept`. */
const without = (kept: UndoRestore, offer: UndoRestore | undefined): UndoRestore | undefined => {
  if (!offer) return undefined;
  const same = (["host", "path", "discarded"] as const).every((k) => offer[k] === kept[k]);
  const earlier = without(kept, offer.earlier);
  return same ? earlier : { ...offer, earlier };
};

/**
 * What is offered once `offer` is dismissed: those before it. The file of a discard that stays has
 * changed since each earlier one there, whose undo would be refused: they go with it.
 */
export const afterDismiss = (offer: UndoRestore): UndoRestore | null =>
  (offer.discarded === undefined ? offer.earlier : without(offer, offer.earlier)) ?? null;

/**
 * Dismisses the Undo shown: one before it is offered. Not while it runs and there is one before
 * it, which its answer would be taken for.
 */
export const dismissRestored = () =>
  useHive.setState(({ undoRestore: last }) =>
    last?.undoing && last.earlier ? {} : { undoRestore: last && afterDismiss(last) },
  );

/** Undo: what the last restore replaced comes back. It stays offered until it has. */
export function undoLastRestore(): void {
  const { undoRestore: last } = useHive.getState();
  if (!last || last.undoing) return;
  const undoing = { ...last, undoing: true, failed: null };
  useHive.setState({ undoRestore: undoing });
  transport.undoRestore(last.path, last.save, last.host).catch((error: unknown) => {
    // Unless it was dismissed, or another restore is offered, meanwhile.
    if (useHive.getState().undoRestore !== undoing) return;
    const failed = `Cannot undo ${offerNames(last).what}: ${error}`;
    useHive.setState({ undoRestore: { ...undoing, undoing: false, failed } });
  });
}

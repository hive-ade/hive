// Keep the service following what the files panel shows: the worktree it lists and the open file.

import { hunksOff } from "./hunks";
import { movedShown } from "./moved";
import { NOWHERE, viewAt } from "./presence";
import type { ViewAt } from "./protocol";
import {
  askBufferTable,
  baseKey,
  clearTableAsks,
  diffBase,
  dropTableAsks,
  type HiveState,
  hostKey,
  linkDown,
  type OpenFile,
  panelOpen,
  panelWorktree,
  setSaveAfterAsks,
  setTableSentFrom,
  sinceSeenShown,
  type TableAsk,
  tableShown,
  terminalShown,
  useHive,
} from "./store";
import { asideFile, asksPending, fileKey, fileTabState, paneState } from "./tabs";
import type { Transport } from "./transport";
import { isDirty, isFor } from "./viewer/buffer";
import { saveBuffer } from "./viewer/save";

/**
 * Keeps the service watching the worktree the right panel shows (`panelWorktree`), none while it
 * is closed. A new connection starts with no watch, so it is sent again, and so does a remote
 * host's new link (38.15: its files stayed as they were when it dropped). Also tells it which of
 * the listing's ignored folders (`dir/`) the Files tree has open (14.2), whenever that changes
 * and after every new watch (which starts with none). Returns the unsubscribe.
 */
export function followPanel(transport: Transport): () => void {
  let watched: string | null = null;
  let expanded: string[] = [];
  const sync = (s: HiveState) => {
    const connected = s.connection.status === "connected" && !linkDown(s, s.host);
    const open = connected && panelOpen(s);
    const shown = open ? (panelWorktree(s)?.worktree.path ?? null) : null;
    // A new base is watched anew: the service lists its changes against it.
    const base = shown && diffBase(s, shown);
    const key = shown && base && `${hostKey(s.host)}:${baseKey(base)}:${shown}`;
    if (key !== watched) {
      if (shown && base) void transport.watchWorktree(shown, base);
      else if (connected) void transport.unwatchWorktree();
      watched = key;
      expanded = [];
    }
    const listing = shown && s.worktreeFiles?.path === shown ? s.worktreeFiles : null;
    const folders = (listing?.ignored ?? [])
      .filter((p) => p.endsWith("/") && s.collapsed[`files:${shown}/${p.slice(0, -1)}`] === false)
      .map((p) => p.slice(0, -1));
    const same = folders.length === expanded.length && folders.every((p, i) => p === expanded[i]);
    if (!shown || same) return;
    expanded = folders;
    void transport.expandIgnored(shown, folders);
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

/**
 * Tells the service which terminal is in view (none while a file is shown), whether the window
 * has the focus and whether it is visible, whenever one changes and after a new `welcome`: the
 * service decides that an agent waiting for you there was already seen (hive.md item 5, 15.6),
 * and pauses its health check while the window is hidden (D18.11). The host the CPU and memory
 * dialog last opened on (37.7), when it is another one, hears the visibility too: its service
 * reads no processes for a hidden window. Returns the unsubscribe.
 */
export function followView(transport: Transport): () => void {
  let sent: unknown[] = [];
  /** What the dialog's host was last told, by its link; null when it was told nothing. */
  let measured: string | null = null;
  /** The host last told where this app is, until it is told this app left it. */
  let placed: string | null | undefined;
  const sync = (s: HiveState) => {
    // Where the UI is and whom it follows, for presence on a shared Hive (29.15).
    const following = s.following && s.following.host === s.host ? s.following : null;
    const at: ViewAt = {
      ...viewAt(s),
      following: following && { name: following.name, app: following.app },
    };
    const view = [
      s.connection,
      terminalShown(s) ? s.activeTab : null,
      s.focused,
      s.visible,
      s.host,
      JSON.stringify(at),
    ] as const;
    // The host left (29.15), whether the one shown now is connected or not: its service hears
    // this app is nowhere there, without the focus, so its person turns away there.
    if (placed !== undefined && placed !== s.host) {
      void transport.setView(null, false, s.visible, NOWHERE, placed);
      placed = undefined;
    }
    // Kept up after the dialog closes: a host left hidden would stay paused.
    const other = s.resources && s.resources.host !== s.host ? s.resources : null;
    const link = other?.host != null ? s.links[other.host] : null;
    const linked = other && (other.host === null || link?.state === "connected");
    const told = linked ? `${hostKey(other.host)}:${link?.since}:${s.visible}` : null;
    if (told !== measured) {
      measured = told;
      if (linked) void transport.setView(null, false, s.visible, NOWHERE, other.host);
    }
    if (s.connection.status !== "connected" || view.every((v, i) => v === sent[i])) return;
    sent = [...view];
    placed = s.host;
    void transport.setView(view[1], view[2], view[3], at);
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

/**
 * Tells each remote host's service what this app is alerted for (29.16, `alert_for`): after
 * every welcome there (its link coming up) and whenever the setting changes. This Mac's own
 * service is never shared. Returns the unsubscribe.
 */
export function followAlertFor(transport: Transport): () => void {
  const told = new Map<string, string>();
  const sync = (s: HiveState) => {
    for (const [host, link] of Object.entries(s.links)) {
      const key = link.state === "connected" ? `${link.since}:${s.alertEvery}` : undefined;
      if (told.get(host) === key) continue;
      if (key === undefined) told.delete(host);
      else {
        told.set(host, key);
        void transport.alertFor(s.alertEvery, host);
      }
    }
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

/**
 * Keeps the open file's text current: asks the service for it when it opens, whenever a new
 * list of its worktree's changes arrives (the file may have changed with it) or its base
 * changes, when "Since I saw it" is turned on or off (37.12), after a new `welcome`, and when a save found a newer version on disk. Returns the
 * unsubscribe.
 */
export function followOpenFile(transport: Transport): () => void {
  const reasons = (s: HiveState, open: OpenFile | null, recheck: number, since: boolean) => {
    const base = open && baseKey(diffBase(s, open.worktree));
    // A folder project's folder has no changes (23.1): each new listing of it stands in.
    const folder = open && s.projects?.[open.worktree]?.folder;
    const changes = open && (folder ? s.worktreeFiles : s.changesSeen[open.worktree]);
    return [open && fileKey(open), changes, base, s.connection, recheck, since];
  };
  const ask = (open: OpenFile | null, seen: unknown[], before: unknown[]) => {
    if (seen.every((reason, i) => reason === before[i])) return before;
    if (!open) return seen;
    const { worktree, path } = open;
    const s = useHive.getState();
    // Its text when it was marked seen (37.12): under the base the list was made against.
    const marked = seen.at(-1) ? s.changes[worktree]?.base : undefined;
    if (marked) void transport.openFile(worktree, path, marked, true);
    else void transport.openFile(worktree, path, diffBase(s, worktree));
    return seen;
  };
  let asked: unknown[] = [];
  // A pair's other file (25.1), followed as the open one is.
  let askedAside: unknown[] = [];
  const sync = (s: HiveState) => {
    const connected = s.connection.status === "connected";
    const open = connected ? s.openFile : null;
    asked = ask(open, reasons(s, open, s.edit?.recheck ?? 0, sinceSeenShown(s)), asked);
    const aside = connected ? asideFile(s) : null;
    const since = !!aside && sinceSeenShown(paneState(s, aside));
    askedAside = ask(aside, reasons(s, aside, aside?.edit?.recheck ?? 0, since), askedAside);
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

/**
 * Keeps the hunks of the diffs shown current (37.15): asks for them when a diff that can have some
 * shows, with each new list of its worktree's changes (the index may have changed with it), with
 * each new text, and after a new `welcome`. Returns the unsubscribe.
 */
export function followHunks(transport: Transport): () => void {
  const ask = (pane: HiveState | null, before: unknown[]) => {
    const connected = pane?.connection.status === "connected";
    const open = connected && hunksOff(pane) === null ? pane.openFile : null;
    if (!pane || !open) return [];
    const seen = [fileKey(open), pane.changesSeen[open.worktree], pane.file, pane.connection];
    if (seen.every((reason, i) => reason === before[i])) return before;
    void transport.listHunks(open.worktree, open.path);
    return seen;
  };
  let asked: unknown[] = [];
  // A pair's other file (25.1).
  let askedAside: unknown[] = [];
  const sync = (s: HiveState) => {
    asked = ask(s, asked);
    const aside = asideFile(s);
    askedAside = ask(aside && paneState(s, aside), askedAside);
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

/**
 * Asks which lines moved (37.16) in the diffs shown, the open file's and a pair's other one: once
 * a diff's texts are there, so it never waits for this, and again when they, the worktree's
 * changes, its base or the connection change. One at a time a host, so a worktree being written
 * never piles them up. Returns the unsubscribe.
 */
export function followMoved(transport: Transport): () => void {
  let asked = new Map<string, unknown[]>();
  /** What the last one was asked on; an answer changes `moved`. */
  let waiting: unknown[] = [];
  const sync = (s: HiveState) => {
    const flight = [s.connection, s.host, s.moved];
    if (flight.every((v, i) => v === waiting[i])) return;
    const aside = asideFile(s);
    const panes = s.connection.status === "connected" ? [s, aside && paneState(s, aside)] : [];
    const texts = panes.flatMap((pane) => (pane && movedShown(pane)) ?? []);
    const wants = new Map(
      texts.map((text) => {
        const { worktree, version, base_version } = text;
        const base = baseKey(diffBase(s, worktree));
        const reasons = [version, base_version, s.changesSeen[worktree], base, s.connection];
        return [fileKey(text), reasons];
      }),
    );
    const next = texts.find((text) => {
      const [now, before] = [wants.get(fileKey(text)), asked.get(fileKey(text))];
      return !now?.every((reason, i) => reason === before?.[i]);
    });
    asked = new Map([...asked].filter(([key]) => wants.has(key)));
    if (!next) return;
    const key = fileKey(next);
    asked.set(key, wants.get(key) as unknown[]);
    waiting = flight;
    void transport.getMoved(next.worktree, next.path, diffBase(s, next.worktree));
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

/**
 * Keeps the service sending the open table file's table (23.6) while it shows as one: when it
 * starts showing, on each new `changes` of its worktree, after a new `welcome`, and once its
 * buffer has no more unsaved edits. A table with unsaved edits (25.4) is its buffer's, not the
 * disk's: asked only when it starts showing, from that text.
 */
export function followOpenTable(transport: Transport): () => void {
  let asked: unknown[] = [];
  let askedAside: unknown[] = [];
  const sync = (s: HiveState) => {
    const connected = s.connection.status === "connected";
    // A table with unsaved edits is its buffer's (25.4), asked only when it starts showing.
    const ask = (file: OpenFile, dirty: boolean, shows: boolean) => {
      if (!dirty) void transport.openTable(file.worktree, file.path);
      else if (shows) askBufferTable(file);
    };
    const open = connected && tableShown(s) ? s.openFile : null;
    const dirty = !!open && !!s.edit && isFor(s.edit, open) && isDirty(s.edit);
    const reasons = [open, open && !dirty && s.changesSeen[open.worktree], s.connection, dirty];
    if (!reasons.every((reason, i) => reason === asked[i])) {
      const shows = open !== asked[0] || s.connection !== asked[2];
      asked = reasons;
      if (open) ask(open, dirty, shows);
    }
    // A pair's other file (25.1), shown as its table.
    const file = connected ? asideFile(s) : null;
    const aside = file && tableShown(paneState(s, file)) ? file : null;
    const asideDirty = !!aside?.edit && isDirty(aside.edit);
    const seen = [
      aside && fileKey(aside),
      aside && !asideDirty && s.changesSeen[aside.worktree],
      s.connection,
      asideDirty,
    ];
    if (seen.every((reason, i) => reason === askedAside[i])) return;
    const shows = seen[0] !== askedAside[0] || s.connection !== askedAside[2];
    askedAside = seen;
    if (aside) ask(aside, asideDirty, shows);
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

/**
 * Sends what is asked of a table being edited (25.4), one at a time, each with the text the last
 * answer left, noted so its answer applies to that text only; a save that waited for its file's
 * then goes. A connection lost answers nothing, so they are dropped; one that cannot be sent (too
 * large for a frame) says so through `transport` and under the header, and those of its file and
 * a save waiting on them go with it.
 */
export function followTableEdits(transport: Transport): () => void {
  // The ask last sent, by host (26.18 review): each host's asks are its own, and showing a host
  // again sends none of its asks twice. Only the shown host's go out, to its service.
  const sent = new Map<string, TableAsk | null>();
  const sync = (s: HiveState) => {
    if (s.connection.status !== "connected") {
      if (s.tableAsks.length > 0 || s.saveAfterAsks) clearTableAsks();
      return;
    }
    const waiting = s.saveAfterAsks;
    if (waiting && !asksPending(s, waiting)) {
      setSaveAfterAsks(null);
      saveBuffer(waiting);
    }
    const next = s.tableAsks[0] ?? null;
    const host = s.host;
    if (next === (sent.get(hostKey(host)) ?? null)) return;
    sent.set(hostKey(host), next);
    if (!next) return;
    const { edit } = fileTabState(s, next);
    // The file was closed meanwhile.
    if (!edit) return void dropTableAsks(next);
    setTableSentFrom(edit.doc);
    transport
      .editTable(next.worktree, next.path, edit.doc.toString(), next.edit)
      .catch((error: unknown) => dropTableAsks(next, String(error), host));
  };
  sync(useHive.getState());
  return useHive.subscribe(sync);
}

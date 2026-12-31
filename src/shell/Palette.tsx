import { useEffect, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { isPlaceCommand, placeCommands, placeOf, recentAgents, whereabouts } from "../agentPlaces";
import { openArchive, openArchives } from "../archives";
import { undoable } from "../closed";
import { installLanguage, megabytes } from "../codeInstall";
import { follow } from "../following";
import { drawnHunks, hunkCommands } from "../hunks";
import { shortcutText } from "../keymap";
import { editorPart } from "../parts";
import { people, placeText, shownName } from "../presence";
import { type AgentState, type Changes, pluginLabel } from "../protocol";
import { whoWrote } from "../provenance";
import { grouped } from "../reading";
import { openTurnHistory } from "../restore";
import { runScript, worktreeScripts } from "../scripts";
import { commandHolds, commandsOf, currentProject, goToAgent, jumpToAgent } from "../shortcuts";
import {
  askToPoint,
  codeKey,
  everyHost,
  type HiveState,
  mayChange,
  mayOwn,
  onRemote,
  openModal,
  panelWorktree,
  select,
  setPanelView,
  setRightPanel,
  setSinceSeen,
  showPanelView,
  sinceSeenShown,
  spaceProjects,
  treeAgents,
  useHive,
  withCollapsed,
} from "../store";
import { isPinned, shownTab } from "../tabs";
import { showOpenFailure } from "../terminals";
import { shownTheme } from "../theme";
import { transport } from "../transport";
import { Picker, PickerGroup, PickerRow } from "../ui/Picker";
import { codeSyncOf, nextQueryId } from "../viewer/codeSync";
import { openTheme, openThemesFolder } from "../viewer/external";
import { commentsTarget, openComments, sendOpenComments } from "../viewer/review";
import { isMac } from "../window";
import { askRemoveProject } from "./ConfirmDialog";
import { showConflicts } from "./Conflicts";
import { BranchIcon } from "./icons";
import { checkUpdates } from "./PluginsSettings";
import {
  focusPanel,
  leaveFile,
  markSeen,
  panelViews,
  SEARCH_DELAY_MS,
  sinceSeenOffered,
  unseenFiles,
} from "./RightPanel";
import { openSettings, saveSettings } from "./SettingsDialog";
import { STATE_LABEL, StateCell } from "./StateCell";

// The command palette (Ctrl+Shift+P, 6.3): one filtered list of commands, agents and worktrees,
// and the lines of the selected worktree's files holding the typed text.

/**
 * A palette row; `keys` is the shortcut hint of a command, `indent` how deep a symbol is
 * nested (30.4c); `preview` what reaching it with the arrow keys shows (a theme, 30.5); `state`
 * an agent's, its cell before its name (36.16), `worktree` one's row, under the tree's mark.
 */
export type PaletteItem = {
  label: string;
  detail?: string;
  keys?: string;
  indent?: number;
  run: () => void;
  preview?: () => void;
  state?: AgentState;
  worktree?: boolean;
};
type Group = { name: string; items: PaletteItem[] };

/** Most file matches listed: the rest is the Files panel's job. */
export const FILE_LIMIT = 50;

/** Characters after which a match starts a word. */
const WORD_START = " /-_.:";

/**
 * How well `query` matches `text` as a subsequence, ignoring case (higher is better), or null
 * when it does not. Consecutive characters and word starts score more; an empty query scores 0.
 */
export function fuzzy(query: string, text: string): number | null {
  const q = query.toLowerCase();
  const t = text.toLowerCase();
  let score = 0;
  let at = 0;
  let last = -2;
  for (const c of q) {
    const i = t.indexOf(c, at);
    if (i < 0) return null;
    score +=
      1 + (i === last + 1 ? 4 : 0) + (i === 0 || WORD_START.includes(t[i - 1] ?? "") ? 2 : 0);
    last = i;
    at = i + 1;
  }
  return score;
}

/** `items` matching `query` on their label and detail, the best first (ties keep their order). */
export function rank(items: PaletteItem[], query: string): PaletteItem[] {
  return items
    .map((item) => ({ item, score: fuzzy(query, `${item.label} ${item.detail ?? ""}`) }))
    .filter((e): e is { item: PaletteItem; score: number } => e.score !== null)
    .sort((a, b) => b.score - a.score)
    .map((e) => e.item);
}

/**
 * The palette's commands: every shortcut command that applies now but the palette itself, then the commands
 * without a shortcut that apply now, among them the selected worktree's run scripts (6.8).
 */
export function paletteCommands(s: HiveState): PaletteItem[] {
  const project = currentProject(s);
  const extra: PaletteItem[] = [];
  // A group (14.1) has no worktrees; a group's repository leaves only with its group.
  const { group = false, folder = false, parent = null, name } = s.projects?.[project ?? ""] ?? {};
  // What the user's role on a joined Hive allows (29.13c): the rest is not offered.
  const change = mayChange(s);
  const own = mayOwn(s);
  if (project && !group && change) {
    extra.push({
      label: "Remove merged worktrees…",
      detail: name,
      run: () => openModal("remove-merged", project),
    });
  }
  // Those of every project (38.13), whichever is shown.
  if (own) extra.push({ label: "Archived worktrees…", run: openArchives });
  if (project && !parent && own) {
    extra.push({
      label: group && !folder ? "Remove group…" : "Remove project…",
      detail: name,
      run: () => askRemoveProject(project),
    });
  }
  const place = panelWorktree(s);
  if (place) {
    const { worktree } = place;
    const listed = s.scripts[worktree.path];
    for (const script of change ? worktreeScripts(listed, s.settings, place.project.id) : []) {
      extra.push({
        label: `Run ${script.name}`,
        detail: worktree.name,
        run: () => showOpenFailure(runScript(worktree.path, script)),
      });
    }
    // Saved, then its folder removed (38.13).
    if (own && !place.project.folder && !worktree.main && !worktree.review_of) {
      extra.push({
        label: "Archive worktree…",
        detail: worktree.name,
        run: () => openArchive(worktree.path),
      });
    }
    // An element of its page, to show an agent (38.14): its dev server is this Mac's.
    const previewed = !place.project.folder && !onRemote(s) && listed?.port;
    if (s.elementPicker && previewed) {
      extra.push({
        label: "Point at an element in the preview",
        detail: worktree.name,
        run: () => {
          setPanelView("scripts");
          setRightPanel("files");
          askToPoint(worktree.path);
        },
      });
    }
    // Its turns, to compare with or restore (37.13): the owner's; a plain folder has none.
    if (own && !place.project.folder) {
      extra.push({
        label: "Turn history…",
        detail: worktree.name,
        run: () => openTurnHistory(worktree.path),
      });
    }
    // What it would conflict with (37.11), as its mark in the sidebar opens it.
    if (s.conflicts[worktree.path]) {
      extra.push({
        label: "Show conflicts",
        detail: worktree.name,
        run: () => showConflicts(worktree.path),
      });
    }
    // Its changes not seen yet (27.1), all marked at once: by any role, as themselves (29.17).
    const changes = s.changes[worktree.path];
    if (changes && unseenFiles(changes).length > 0) {
      const paths = changes.files.map((f) => f.path);
      extra.push({
        label: "Mark all as seen",
        detail: worktree.name,
        run: () => markSeen(changes, paths, true),
      });
    }
    // One group of the reading order (37.14), in one request: the keyboard's way to its eye,
    // which unmarks a group seen whole.
    for (const group of changes && s.fileOrder === "reading" ? grouped(changes.files) : []) {
      const unseen = group.files.filter((f) => f.seen !== "seen");
      const some = unseen.length > 0;
      const paths = (some ? unseen : group.files).map((f) => f.path);
      extra.push({
        label: `Mark the group as ${some ? "seen" : "not seen"}: ${group.label}`,
        detail: worktree.name,
        run: () => markSeen(changes as Changes, paths, some),
      });
    }
  }
  // As the rail's icons (25.3): the views the shown place has; each opens the panel on it.
  for (const { view, label } of panelViews(place?.project)) {
    extra.push({
      label: `Show ${label}`,
      run: () => {
        showPanelView(view);
        // From a terminal Tab is its program's: the view's icon is the keyboard's way in (38.15).
        requestAnimationFrame(focusPanel);
      },
    });
  }
  // The open file's diff since it was marked seen, or whole again (37.12), as its header's button.
  if (s.fileShown && sinceSeenOffered(s)) {
    const since = sinceSeenShown(s);
    extra.push({
      label: since
        ? "Since I saw it: show the whole diff"
        : "Since I saw it: show only what changed",
      detail: s.openFile?.path,
      run: () => setSinceSeen(!since),
    });
  }
  // The change at the cursor of the diff shown (37.15), as its buttons.
  const hunks = s.fileShown ? drawnHunks(s) : null;
  const at = hunks && editorPart.now()?.cursorAsk(hunks);
  for (const command of hunkCommands(hunks, at?.line ?? 1, !!s.undoRestore?.undoing)) {
    extra.push({ ...command, detail: hunks?.path });
  }
  const open = openComments(s);
  if (!("why" in commentsTarget(s, open.worktree, open.comments))) {
    extra.push({ label: "Send open comments", run: sendOpenComments });
  }
  // The cursor's line of the editor shown (27.5); no shortcut (Q8).
  const line = s.openFile && s.fileShown ? editorPart.now()?.cursorAsk(s.openFile) : null;
  if (line) {
    extra.push({
      label: "Who wrote this line?",
      detail: `${line.path}:${line.line}`,
      run: () => whoWrote(line),
    });
  }
  // What the owner used in these projects (37.10), theirs alone.
  if (own) extra.push({ label: "Usage history…", run: () => openModal("usage") });
  // Themes (30.5, §8): the list, and the files only where this Mac's paths open.
  extra.push({ label: "Theme: Select…", run: () => openModal("themes") });
  const theme = shownTheme(s);
  const user = s.themes.themes.some((t) => t.id === theme?.id && !t.builtin && t.plugin === null);
  if (theme && user && !onRemote(s)) {
    extra.push({
      label: "Theme: Edit current",
      detail: theme.name,
      run: () => openTheme(theme.id),
    });
  }
  if (!onRemote(s)) extra.push({ label: "Theme: Open folder", run: openThemesFolder });
  // Plugins (31.2i, spike §7.2): this Mac's, so not offered in a remote space (as the themes
  // folder); the answer shows in Settings → Plugins.
  if (!onRemote(s)) {
    extra.push({
      label: "Plugins: Check for updates",
      run: () => {
        openSettings("Plugins");
        checkUpdates();
      },
    });
    // The languages whose server Hive can install (38.21d), asked for as the palette opens.
    for (const language of s.codeLanguages?.available ?? []) {
      if (s.installing.includes(language.plugin)) continue;
      extra.push({
        label: `Install language support: ${language.name}`,
        detail: megabytes(language.size),
        run: () => installLanguage(language),
      });
    }
  }
  // As the app menu's item (23.5): only macOS has an app to remove; Windows keeps its own
  // uninstaller.
  if (isMac()) extra.push({ label: "Uninstall Hive…", run: () => openModal("uninstall") });
  // Follow… each other app on a shared Hive (29.15), as its title bar chip does (the key that
  // opened the palette stopped any following).
  for (const person of people(s)) {
    const label = `Follow ${shownName(person)}`;
    extra.push({ label, detail: placeText(s, person), run: () => follow(person) });
  }
  // "Pin the tab" says what it does to the tab shown, and shows only with one (29.2).
  const tab = shownTab(s);
  const pin = tab && isPinned(s, tab) ? "Unpin the tab" : "Pin the tab";
  // "Reopen the closed tab" only while one can be (36.20).
  const offered = (id: string) =>
    id !== "palette" &&
    (id !== "pin-tab" || !!tab) &&
    (id !== "undo-close" || undoable(s).length > 0);
  // The plugins' commands in use too (31.2d), after the app's, as "<plugin>: <label>".
  const all = commandsOf(s.plugins.plugins);
  // The numbered places' (36.16): only those that would do something, each naming its agent.
  const places = placeCommands(s);
  const commands = all
    .filter((c) => offered(c.id) && commandHolds(c, s))
    .filter((c) => !isPlaceCommand(c.id) || places.has(c.id))
    .map((c) => ({
      label: c.id === "pin-tab" ? pin : c.label,
      detail: places.get(c.id),
      keys: shortcutText(c.id) || undefined,
      run: c.run,
    }));
  return [...commands, ...extra];
}

/** Agents in tree order (of every space), then the current space's worktrees: Enter selects and shows it. */
export function places(s: HiveState): PaletteItem[] {
  const all = Object.values(s.projects ?? {});
  const worktreeName = (id: string | null) =>
    all.flatMap((p) => p.worktrees).find((w) => w.id === id)?.name;
  const agents = treeAgents(s).map((agent) => {
    const state = s.agentStates[agent.id]?.state;
    const where = worktreeName(agent.worktree) ?? agent.cwd ?? "";
    return {
      label: s.agentTitles[agent.id] ?? "Claude",
      detail: state ? `${STATE_LABEL[state]} · ${where}` : where,
      state: state ?? "idle",
      run: () => goToAgent(agent),
    };
  });
  const worktrees = spaceProjects(s).flatMap((project) =>
    project.worktrees.map((w) => ({
      label: w.name,
      detail: project.name,
      worktree: true,
      run: () => {
        // A group's repository opens its group too (14.1).
        const group = project.parent ?? "";
        useHive.setState((s) => ({
          collapsed: withCollapsed(s.collapsed, { [group]: false, [project.id]: false }),
        }));
        select(w.id);
      },
    })),
  );
  return [...agents, ...worktrees];
}

/** Shows theme `id`: the setting saved, the service then sends it (30.5). */
export const showTheme = (id: string) =>
  saveSettings((s) => {
    s.appearance.theme = id;
  });

/** "Theme: Select…": System and every theme; each previewed as the arrow keys reach it. */
export function themeItems(s: HiveState): PaletteItem[] {
  const system = { label: "System", detail: "The system's appearance's theme" };
  const themes = s.themes.themes.map((t) => ({
    label: t.name,
    detail: t.builtin
      ? "Built-in"
      : t.plugin === null
        ? t.appearance
        : `${pluginLabel(t.plugin)}, ${t.appearance}`,
    id: t.id,
  }));
  return [{ ...system, id: "system" }, ...themes].map(({ id, ...item }) => ({
    ...item,
    run: () => showTheme(id),
    preview: () => showTheme(id),
  }));
}

/** The agents last visited (36.16), the one before the agent shown first; Enter goes to it. */
export function recentItems(s: HiveState): PaletteItem[] {
  const { agentStates, agentTitles } = everyHost(s);
  return recentAgents(s).map((agent) => {
    const state = agentStates[agent.id]?.state ?? "idle";
    const place = placeOf(s, agent.id);
    return {
      label: agentTitles[agent.id] ?? "Claude",
      detail: `${STATE_LABEL[state]} · ${whereabouts(s, agent)}`,
      keys: (place !== null && shortcutText(`go-to-place-${place}`)) || undefined,
      state,
      run: () => jumpToAgent(agent),
    };
  });
}

/** What the palette lists in place of the commands: the themes (30.5) or the agents (36.16). */
type ListName = "themes" | "agents";
/** Each list's group, its rows, and what its dialog and its field say. */
const LISTS = {
  themes: {
    group: "Themes",
    items: themeItems,
    title: "Select a theme",
    placeholder: "Type a theme…",
    search: "Search themes",
    none: "No matches",
    action: "use",
  },
  agents: {
    group: "Last visited",
    items: recentItems,
    title: "Switch agent",
    placeholder: "Type an agent, worktree or space…",
    search: "Search the agents last visited",
    none: "No other agent visited yet",
    action: "go",
  },
} as const;

const close = () => openModal(null);

/** What starts the palette's outline mode (30.4c): the open file's symbols. */
export const OUTLINE_PREFIX = "@";

/** The deepest indent a symbol's row shows. */
const MOST_INDENT = 8;

/** An outline asked for: its id, and what cancels it. */
type Asked = { id: number; cancel: () => void };

/**
 * Asks for the symbols of the file `key` the editor has open, through its sync (its host and
 * buffer); null when the editor has no such file.
 */
function askOutline(key: string | null): Asked | null {
  const sync = key === null ? undefined : codeSyncOf(key);
  if (!sync) return null;
  // A new id each time, so an answer to an earlier ask is never shown.
  const id = nextQueryId();
  return { id, cancel: sync.outline(id) };
}

/**
 * The outline mode's rows: the open file's symbols whose name matches `q`, nested ones
 * indented, each with its kind; or the line said instead (no file in the editor, not answered
 * yet, no server).
 */
function outlineView(s: HiveState, q: string, asked: number | null) {
  const file = s.openFile;
  if (!file || asked === null) {
    return { groups: [], note: "Open a file in the editor to list its symbols" };
  }
  const answer = s.symbols?.id === asked ? s.symbols : null;
  if (!answer) return { groups: [], note: "Asking the language server…" };
  if (answer.error !== null) return { groups: [], note: answer.error };
  const symbols: PaletteItem[] = answer.items.map((symbol) => ({
    label: symbol.name,
    detail: symbol.kind,
    indent: Math.min(symbol.depth, MOST_INDENT),
    run: () => {
      // As a search result opens: editable text, then the place once the buffer is there.
      leaveFile(file, true);
      useHive.setState({ gotoLine: { ...file, line: 0, at: symbol.at } });
    },
  }));
  // In document order, as VS Code's "@": a nested one stays under its parent, so its indent holds.
  const items = symbols.filter((symbol) => fuzzy(q, symbol.label) !== null);
  const name = `Symbols in ${file.path.split("/").at(-1)}`;
  const groups: Group[] = items.length > 0 ? [{ name, items }] : [];
  const note = answer.truncated
    ? "Only the first 5,000 symbols are listed"
    : answer.items.length === 0
      ? "No symbols in this file"
      : null;
  return { groups, note };
}

/** What the palette shows for `q`: its groups, the worktree it searches, whether it still is. */
function paletteView(s: HiveState, q: string, list?: ListName) {
  if (list) {
    const { group, items: all } = LISTS[list];
    const items = rank(all(s), q);
    const groups: Group[] = items.length > 0 ? [{ name: group, items }] : [];
    return { worktree: null, groups, searching: false };
  }
  const worktree = panelWorktree(s)?.worktree.path ?? null;
  const results =
    worktree && s.searchResults?.worktree === worktree && s.searchResults.query === q
      ? s.searchResults
      : null;
  const files: PaletteItem[] = (results?.matches ?? []).slice(0, FILE_LIMIT).map((m) => ({
    label: `${m.path}:${m.line}`,
    detail: m.text.trim(),
    // As the Files panel opens them: editable text, changed or not.
    run: () => leaveFile({ worktree: results?.worktree ?? "", path: m.path }, true, m.line),
  }));
  const groups: Group[] = [
    { name: "Commands", items: rank(paletteCommands(s), q) },
    { name: "Agents and worktrees", items: rank(places(s), q) },
    { name: "Files", items: files },
  ].filter((g) => g.items.length > 0);
  return { worktree, groups, searching: !!worktree && q !== "" && !results };
}

/**
 * Ctrl+Shift+P: commands, agents and worktrees filtered as typed, plus the matching lines of the
 * selected worktree's files (searched by the service once typing pauses). Arrows move, Enter
 * (or a click) runs the row, Esc closes. With `list` "themes" ("Theme: Select…", 30.5): the
 * themes, each shown as the arrows reach it, and the one before back on Esc (or a click outside);
 * "agents" (36.16): the agents last visited.
 */
export function Palette({ list }: { list?: ListName }) {
  const only = list && LISTS[list];
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  // The theme setting before any preview, and whether one was previewed or picked.
  const [before] = useState(() => useHive.getState().settings.appearance.theme);
  const previewed = useRef(false);
  const picked = useRef(false);
  // The outline asked for when "@" was typed (30.4c); null when the editor has no file.
  const [asked, setAsked] = useState<Asked | null>(null);
  // Not answered by the time the palette closes, or "@" is typed anew: no longer wanted.
  useEffect(() => {
    if (!asked) return;
    return () => {
      if (useHive.getState().symbols?.id !== asked.id) asked.cancel();
    };
  }, [asked]);
  const q = query.trim();
  // The other lists have no outline mode.
  const outlining = !list && q.startsWith(OUTLINE_PREFIX);
  const shown = (s: HiveState) =>
    outlining
      ? {
          worktree: null,
          searching: false,
          ...outlineView(s, q.slice(OUTLINE_PREFIX.length).trim(), asked?.id ?? null),
        }
      : { ...paletteView(s, q, list), note: null };
  // Renders when the text it shows changes, not on every store update (19.17).
  useHive(
    useShallow((s) => {
      const { worktree, groups, searching, note } = shown(s);
      const rows = groups.flatMap((g) => [
        g.name,
        ...g.items.flatMap((i) => [i.label, i.detail, i.keys, i.indent, i.state]),
      ]);
      return [worktree, searching, note, ...rows];
    }),
  );
  const { worktree, groups, searching, note } = shown(useHive.getState());
  // The shown worktree's scripts, the repository's too (23.4).
  // Not a Viewer's of a joined Hive (29.13b: a Collaborator's only).
  const change = useHive(mayChange);
  useEffect(() => {
    if (worktree && change) void transport.listScripts(worktree);
  }, [worktree, change]);
  const remote = useHive(onRemote);
  useEffect(() => {
    if (!remote) void transport.listCodeLanguages();
  }, [remote]);
  useEffect(() => {
    if (!worktree || !q) return;
    const later = setTimeout(() => void transport.searchFiles(worktree, q), SEARCH_DELAY_MS);
    return () => clearTimeout(later);
  }, [worktree, q]);
  const items = groups.flatMap((g) => g.items);
  // Row `i` as the current state builds it: same text, same rows, the latest actions.
  const run = (i: number) => {
    const item = shown(useHive.getState()).groups.flatMap((g) => g.items)[i];
    if (!item) return;
    picked.current = true;
    close();
    item.run();
  };
  const move = (i: number) => {
    setIndex(i);
    const item = items[i];
    if (!item?.preview || i === index) return;
    previewed.current = true;
    item.preview();
  };
  // shortcut: a preview is the saved setting, so quitting Hive mid-preview, or a restore while a
  // lost connection blocks the app, keeps the previewed theme; a preview the service does not
  // save (a `preview_theme` message) would fix both.
  const restore = useRef(() => {});
  restore.current = () => {
    if (previewed.current && !picked.current) showTheme(before);
    previewed.current = false;
  };
  // Also when the palette goes another way: another dialog replaces it, or the app blocks.
  useEffect(() => () => restore.current(), []);
  const closed = () => {
    restore.current();
    close();
  };
  const search = (next: string) => {
    // "@" typed: the open file's symbols are asked for once, then filtered as typed.
    if (!list && !outlining && next.trim().startsWith(OUTLINE_PREFIX)) {
      // The file shown, not one left open behind a terminal.
      const { openFile: file, fileShown } = useHive.getState();
      setAsked(askOutline(file && fileShown ? codeKey(file.worktree, file.path) : null));
    }
    setQuery(next);
    setIndex(0);
  };
  const none = items.length === 0 && ((q === "" && only?.none) || "No matches");
  let n = 0;
  return (
    <Picker
      className={list === "themes" ? "palette see-through" : "palette"}
      label={only?.title ?? "Command palette"}
      placeholder={
        only?.placeholder ?? "Type a command, agent, worktree or text in files… (@ for symbols)"
      }
      search={only?.search ?? "Search commands, agents, worktrees and files"}
      query={query}
      onQuery={search}
      index={index}
      count={items.length}
      onMove={move}
      onHover={setIndex}
      onPick={run}
      onClose={closed}
      action={only?.action ?? "run"}
      note={searching ? "Searching files…" : (note ?? none)}
    >
      {groups.map((group) => (
        <PickerGroup key={group.name} name={group.name}>
          {group.items.map((item) => {
            const i = n++;
            return (
              <PickerRow key={`${i}:${item.label}`} i={i} data-agent={item.state && true}>
                {item.worktree && <BranchIcon />}
                {item.state && (
                  // The row's text names the state.
                  <span aria-hidden="true" className="picker-state">
                    <StateCell state={item.state} />
                  </span>
                )}
                <span
                  className="picker-name"
                  style={item.indent ? { paddingInlineStart: `${item.indent}em` } : undefined}
                >
                  {item.label}
                </span>
                <span className="picker-path">{item.detail}</span>
                {item.keys && <kbd>{item.keys}</kbd>}
              </PickerRow>
            );
          })}
        </PickerGroup>
      ))}
    </Picker>
  );
}

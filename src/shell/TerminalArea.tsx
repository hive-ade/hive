import {
  CaretRightIcon,
  ChatTextIcon,
  PushPinIcon,
  SquareSplitHorizontalIcon,
  TerminalWindowIcon,
} from "@phosphor-icons/react";
import {
  type CSSProperties,
  type MouseEvent,
  type ReactNode,
  type RefObject,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { useShallow } from "zustand/react/shallow";
import { useShortcut } from "../keymap";
import { closeViewTab, findView, placeViewTabs, showViewTab, viewId } from "../pluginViews";
import { closePrompt, showPrompt } from "../prompts";
import type { ProgressState } from "../protocol";
import { reminderLine, reminderNote } from "../remind";
import { draggedFrom, useReorder } from "../reorder";
import {
  accountLine,
  activateTab,
  closeRefused,
  dropOnPane,
  endRestore,
  type FileTab as FileTabData,
  type HiveState,
  keepFile,
  mayChange,
  moveTab,
  muted,
  openFileDialog,
  openModal,
  type PaneId,
  replacePane,
  selectedPlace,
  setOpenFile,
  swapSides,
  type Tab,
  terminalShown,
  togglePin,
  useHive,
  useTerminal,
} from "../store";
import {
  type BarItem,
  barItems,
  barKey,
  droppable,
  fileKey,
  fileName,
  fileTabState,
  inBarOrder,
  isPinned,
  itemLabel,
  itemWorktree,
  type PromptTab,
  paneFile,
  paneIdOf,
  placePrompts,
  promptKey,
  samePrompt,
  shownOver,
  shownPane,
  shownPanes,
  shownPrompt,
  shownSplit,
  shownTerminals,
  shownViewTab,
  splitOf,
  type ViewTab,
  viewTabKey,
  visibleTabs,
  worktreeAt,
} from "../tabs";
import {
  closeTerminal,
  commandAt,
  inTerminal,
  mountTerminals,
  openClaude,
  openTerminal,
  showOpenFailure,
  showTerminals,
  splitTerminal,
  terminalAction,
  terminalAt,
} from "../terminals";
import { runsWith } from "../usage";
import { isDirty, isFor } from "../viewer/buffer";
import { isMac } from "../window";
import { RemindItems } from "./AgentMenu";
import { type OutputAt, OutputMenu } from "./CommandOutput";
import { HostOverlay } from "./Hosts";
import { AddFolderIcon, CloseIcon, FileIcon, ICON, PlusIcon, TerminalIcon } from "./icons";
import { PluginView } from "./PluginView";
import { FilePresence, TerminalPresence } from "./Presence";
import { PromptPane, promptAgent } from "./PromptView";
import { PluginIcon } from "./pluginIcons";
import { ResumeStrips } from "./ResumeStrip";
import { closeFile, FileView } from "./RightPanel";
import { ResizeHandle } from "./resize";
import { useStuckLines } from "./Sidebar";
import { StateCell, StateLegend, useArrival } from "./StateCell";
import { TerminalSearch } from "./TerminalSearch";
import { ContextMenu, fileSubject, MenuLabel, menuSize } from "./WorktreeMenu";

/** Screen 1e: shown once the service said there are no projects. */
function EmptyState() {
  const mac = isMac();
  const addKeys = useShortcut("add-project");
  return (
    <div className="empty-state">
      <div className="empty-state-content">
        <AddFolderIcon />
        <div>
          <h2>No project open</h2>
          <p>Add a project to follow the agents running in its worktrees.</p>
        </div>
        <button type="button" className="primary" onClick={() => openModal("add-project")}>
          Add project
          <Keys keys={addKeys || undefined} />
        </button>
        <div className="empty-state-example">
          <span>A project is a folder{mac ? "" : " inside WSL"}, for example:</span>
          <code>{mac ? "/Users/you" : "/home/user"}/projects/shop</code>
        </div>
        <StateLegend />
      </div>
    </div>
  );
}

/**
 * Pane `id`'s pair as its tab shows it (20.5): its side, its partner's label, and whether the pair
 * is shown; null outside every pair.
 */
const usePair = (id: PaneId) =>
  useHive(
    useShallow((s) => {
      const split = splitOf(s, id);
      if (!split) return null;
      const other = split.left === id ? split.right : split.left;
      const partner = [...s.tabs, ...s.openFiles].find((t) => paneIdOf(t) === other);
      return {
        side: split.left === id ? ("left" as const) : ("right" as const),
        partner: partner ? itemLabel(s, partner) : "",
        shown: shownSplit(s) === split,
      };
    }),
  );

/** The DOM id of the tab of `key`, by which the tablist owns it: no space, which would end it. */
const tabId = (key: string) => `tab-${encodeURIComponent(key)}`;

/** The drag-and-drop props of a tab (`useReorder`), to move it along the bar (8.21). */
type Drag = ReturnType<ReturnType<typeof useReorder>>;

/**
 * A tab of the bar: its label shows it, its × closes it, dragging it moves it. Terminals and
 * files share it. With unsaved edits the × shows a dot instead, as in other editors, and
 * turns back into the × on hover or keyboard focus, where it is about to be used. A pinned tab
 * (29.2) has a pin in the ×'s place, which does nothing (its unsaved edits' dot, when it has
 * them), and says "Pinned" after its label.
 */
function TabItem(props: {
  /** What its id is made of (`tabId`). */
  of: string;
  drag: Drag;
  active: boolean;
  /** Its side in a pair (20.5): the pair's two tabs are drawn as one group. */
  pair?: "left" | "right";
  /** A paired tab not focused: its pair shown ("view", the pane beside the active tab) or not. */
  split?: "view" | "paired";
  onMenu?: (event: MouseEvent) => void;
  title: string;
  onShow: () => void;
  /** A double click on the label (a file's: keeps its preview tab, 11.1). */
  onKeep?: () => void;
  /** Read by screen readers after the label (e.g. "Preview"). */
  description?: string;
  close: string;
  onClose: () => void;
  dirty?: boolean;
  pinned?: boolean;
  children: ReactNode;
}) {
  const { pinned, dirty } = props;
  const notes = [props.description, pinned && "Pinned", pinned && dirty && "Unsaved changes"];
  const description = notes.filter(Boolean).join(". ") || undefined;
  return (
    <div
      {...props.drag}
      className="tab"
      data-active={props.active}
      data-pair={props.pair}
      data-split={props.split}
      data-pinned={pinned || undefined}
      title={pinned ? `${props.title}\nPinned` : props.title}
    >
      <button
        type="button"
        role="tab"
        id={tabId(props.of)}
        aria-selected={props.active}
        className="tab-label"
        aria-description={description}
        onClick={props.onShow}
        onDoubleClick={props.onKeep}
        onContextMenu={props.onMenu}
      >
        {props.children}
      </button>
      {pinned ? (
        <span className="tab-pin" aria-hidden="true">
          {dirty ? <span className="dirty" /> : <PushPinIcon size={12} />}
        </span>
      ) : (
        <button
          type="button"
          className="tab-close"
          data-dirty={props.dirty || undefined}
          title={props.dirty ? `${props.close} (unsaved changes)` : props.close}
          aria-label={props.dirty ? `${props.close} (unsaved changes)` : props.close}
          onClick={props.onClose}
        >
          {props.dirty && <span className="dirty" aria-hidden="true" />}
          <CloseIcon />
        </button>
      )}
    </div>
  );
}

/** Why the tab of a `claude` without Hive's hooks says so (39.14): what the user can do. */
const NOT_FOLLOWED =
  "Hive cannot follow this Claude: it runs without Hive's hooks, for example when started by its full path. Its state is not known, and it raises no alerts.";

/**
 * A terminal's tab: the worktree's name, or, while a Claude agent runs in it, the agent's state
 * and its session's name (as in Orca). Tabs show only their worktree's, so no project.
 */
function TerminalTab(props: { tab: Tab; onMenu: (menu: TabMenu) => void; drag: Drag }) {
  const { tab, onMenu } = props;
  const active = useHive((s) => s.activeTab === tab.id && terminalShown(s));
  const pair = usePair(tab.id);
  const state = useTerminal(tab.id);
  const name = useHive((s) => worktreeAt(s, tab.cwd)?.worktree.name ?? tab.cwd);
  const agent = useHive((s) => Object.values(s.agents).find((a) => a.terminal === tab.id)?.id);
  const agentState = useHive((s) => (agent ? (s.agentStates[agent]?.state ?? "idle") : null));
  // Its cell arrives on each of the service's calls (33.23).
  const call = useHive((s) => (agent ? s.agentCalls[agent] : undefined));
  const calls = useArrival(agentState ?? undefined, call);
  const seen = useHive((s) => muted(agent ? s.agentStates[agent] : null));
  const status = useHive((s) => (agent ? s.agentStates[agent] : undefined));
  const title = useHive((s) => (agent ? s.agentTitles[agent] : undefined));
  const label = title ?? name;
  const paired = pair ? `Split with ${pair.partner}` : undefined;
  const account = useHive((s) => accountLine(s, tab.id));
  const runs = useHive((s) => runsWith(agent ? s.agentUsage[agent] : undefined));
  const stuck = useStuckLines(status);
  const tip = [title, tab.cwd, account, runs, stuck, reminderLine(status)]
    .filter(Boolean)
    .join("\n");
  const pinned = useHive((s) => isPinned(s, tab));
  return (
    <TabItem
      of={String(tab.id)}
      drag={props.drag}
      active={active}
      pinned={pinned}
      pair={pair?.side}
      split={pair && !active ? (pair.shown ? "view" : "paired") : undefined}
      description={paired}
      onMenu={(event) => {
        event.preventDefault();
        onMenu({ tab: tab.id, x: event.clientX, y: event.clientY });
      }}
      title={paired ? `${tip}\n${paired}` : tip}
      onShow={() => activateTab(tab)}
      close={`Close terminal ${label}`}
      onClose={() => closeTerminal(tab.id)}
    >
      {pair?.side === "left" && <SquareSplitHorizontalIcon className="tab-split" {...ICON} />}
      {agentState && (
        <StateCell
          key={calls}
          state={agentState}
          muted={seen}
          note={reminderNote(status)}
          arrive={calls > 0}
        />
      )}
      <span className="tab-name" data-agent={title ? true : undefined}>
        {label}
      </span>
      {state?.badge && (
        <span className="tab-badge label-badge" title="Set with hive badge">
          {state.badge}
        </span>
      )}
      {state?.progress && <ProgressHint {...state.progress} />}
      <TerminalPresence id={state?.shared} />
      {state?.driving && !state.driving.you && (
        <span className="tab-note" title={`${state.driving.name} is driving this terminal`}>
          {state.driving.name} is typing
        </span>
      )}
      {state?.unhooked && !state.exited && (
        <span className="tab-note" title={NOT_FOLLOWED}>
          not followed
        </span>
      )}
      {state?.exited && (
        <span className="tab-note" title={`Exit code: ${state.code ?? "none (killed)"}`}>
          exited
        </span>
      )}
    </TabItem>
  );
}

/** What a program's progress (OSC 9;4, 17.25) says, by state. */
const PROGRESS_TEXT: Record<Exclude<ProgressState, "none">, string> = {
  normal: "Progress",
  error: "Failed at",
  indeterminate: "Busy",
  paused: "Paused at",
};

/** The progress a program in the terminal reports (17.25): a small bar on its tab. */
function ProgressHint({ state, value }: { state: ProgressState; value: number }) {
  const busy = state === "indeterminate";
  const text = PROGRESS_TEXT[state as Exclude<ProgressState, "none">];
  const label = busy ? text : `${text} ${value}%`;
  return (
    <span
      className="tab-progress"
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={busy ? undefined : value}
      title={label}
      data-state={state}
    >
      <span
        className="tab-progress-fill"
        style={{ transform: `scaleX(${busy ? 0 : value / 100})` }}
      />
    </span>
  );
}

/** An open file's tab (8.21); closing it asks first when its edits are unsaved. */
function FileTab(props: { file: FileTabData; onMenu: (menu: TabMenu) => void; drag: Drag }) {
  const { file, onMenu, drag } = props;
  const pair = usePair(fileKey(file));
  const active = useHive(
    (s) => s.fileShown && !!s.openFile && isFor(file, s.openFile) && !shownOver(s),
  );
  const dirty = useHive((s) => {
    const { edit } = fileTabState(s, file);
    return !!edit && isDirty(edit);
  });
  const name = fileName(file.path);
  const pinned = useHive((s) => isPinned(s, file));
  const preview = !!file.preview;
  const paired = pair ? `Split with ${pair.partner}` : undefined;
  const tip = preview ? `${file.path}\nPreview: opening another file replaces it` : file.path;
  return (
    <TabItem
      of={fileKey(file)}
      drag={drag}
      active={active}
      pinned={pinned}
      pair={pair?.side}
      split={pair && !active ? (pair.shown ? "view" : "paired") : undefined}
      onMenu={(event) => {
        event.preventDefault();
        onMenu({ tab: fileKey(file), x: event.clientX, y: event.clientY });
      }}
      title={paired ? `${tip}\n${paired}` : tip}
      onShow={() => setOpenFile(file)}
      onKeep={() => keepFile(file)}
      description={[preview ? "Preview" : "", paired ?? ""].filter(Boolean).join(". ") || undefined}
      close={`Close file ${name}`}
      onClose={() => closeFile(file)}
      dirty={dirty}
    >
      {pair?.side === "left" && <SquareSplitHorizontalIcon className="tab-split" {...ICON} />}
      <span className="tab-name" data-preview={preview || undefined}>
        {name}
      </span>
      <FilePresence file={file} />
    </TabItem>
  );
}

/**
 * A plugin's tab view (31.2h): its icon and label; shown over the bar's own tab when picked, its ×
 * closes it. Never dragged, pinned or split.
 */
function PluginTab({ tab }: { tab: ViewTab }) {
  const active = useHive((s) => {
    const shown = shownViewTab(s);
    return !!shown && viewTabKey(shown) === viewTabKey(tab);
  });
  const [label, name, icon] = useHive(
    useShallow((s) => {
      const found = findView(s.plugins.plugins, viewId(tab.plugin, tab.view), "tab");
      const label = found?.view.label ?? tab.view;
      return [label, found ? `${found.plugin.name}: ${label}` : label, found?.view.icon ?? null];
    }),
  );
  return (
    <TabItem
      of={viewTabKey(tab)}
      drag={NO_DRAG}
      active={active}
      title={`${name}\n${tab.worktree}`}
      onShow={() => showViewTab(tab)}
      close={`Close ${name}`}
      onClose={() => closeViewTab(tab)}
    >
      <PluginIcon name={icon} />
      <span className="tab-name">{label}</span>
    </TabItem>
  );
}

/**
 * The tab of Claude's prompt (38.11), after its agent's terminal's: its × closes it, and Claude
 * goes on with the text. Never dragged, pinned or split.
 */
function PromptTabItem({ prompt }: { prompt: PromptTab }) {
  const active = useHive((s) => {
    const shown = shownPrompt(s);
    return !!shown && samePrompt(shown, prompt);
  });
  const agent = useHive((s) => promptAgent(s, prompt));
  return (
    <TabItem
      of={promptKey(prompt)}
      drag={NO_DRAG}
      active={active}
      title={`Prompt to ${agent}`}
      onShow={() => showPrompt(prompt)}
      close={`Close prompt to ${agent}`}
      onClose={() => closePrompt(prompt)}
    >
      <ChatTextIcon {...ICON} />
      <span className="tab-name">Prompt: {agent}</span>
      {prompt.ended && <span className="tab-note">not waiting</span>}
      {prompt.away && <span className="tab-note">not reachable</span>}
    </TabItem>
  );
}

/** What a tab that is not dragged takes of a drag: nothing. */
const NO_DRAG = {} as Drag;

/** A plugin's tab view's pane (31.2h). */
function PluginTabPane({ id }: { id: string }) {
  const tab = useHive((s) => s.viewTabs.find((t) => viewTabKey(t) === id));
  if (!tab) return null;
  const place = { plugin: tab.plugin, view: tab.view, host: tab.host, worktree: tab.worktree };
  return (
    <section className="plugin-tab-pane" aria-label={tab.view}>
      <PluginView place={place} />
    </section>
  );
}

/**
 * Keeps the tab shown in sight in the strip (38.15), which scrolls once its tabs do not fit: when
 * another is shown (a key, F8, a text sent to an agent), and, unless the user scrolled it out of
 * sight, when the strip or that tab changes width (the side panel opens, the agent is named).
 */
function useShownTabInSight(shown: PaneId | null): RefObject<HTMLDivElement | null> {
  const strip = useRef<HTMLDivElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: `shown` is which tab is active
  useEffect(() => {
    const tabs = strip.current as HTMLDivElement;
    const tab = tabs.querySelector<HTMLElement>('.tab[data-active="true"]');
    if (!tab) return;
    let seen = true;
    let widths = "";
    const look = () => {
      const [room, box] = [tabs.getBoundingClientRect(), tab.getBoundingClientRect()];
      // A width changed since: what is out of sight is not the user's doing.
      if (widths !== `${room.width} ${box.width}`) return;
      // Whole, or filling the strip; a scroll is in whole pixels, a tab's width is not.
      const [start, end] = [box.left - room.left, room.right - box.right];
      seen = Math.min(start, end) > -1 || (Math.abs(start) < 1 && end < 0);
    };
    const show = () => {
      const [room, box] = [tabs.getBoundingClientRect(), tab.getBoundingClientRect()];
      widths = `${room.width} ${box.width}`;
      if (!seen) return;
      // Of one wider than the strip, its start.
      const over = Math.min(box.right - room.right, box.left - room.left);
      if (over > 0) tabs.scrollLeft += over;
      else if (box.left < room.left) tabs.scrollLeft -= room.left - box.left;
    };
    show();
    const sizes = new ResizeObserver(show);
    sizes.observe(tabs);
    sizes.observe(tab);
    tabs.addEventListener("scroll", look);
    return () => {
      sizes.disconnect();
      tabs.removeEventListener("scroll", look);
    };
  }, [shown]);
  return strip;
}

type TabMenu = { tab: PaneId; x: number; y: number };

/** A menu item that closes the menu, then runs `action`. */
function MenuItem(props: {
  onClose: () => void;
  action: () => void;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      role="menuitem"
      disabled={props.disabled}
      onClick={() => {
        props.onClose();
        props.action();
      }}
    >
      {props.children}
    </button>
  );
}

/** A menu item's key, after its label; nothing without one. */
const Keys = ({ keys }: { keys?: string }) =>
  keys ? (
    <>
      {" "}
      <kbd>{keys}</kbd>
    </>
  ) : null;

/**
 * "Split right" for tab `tab`, or "Unsplit" when it is a shown pane (6.11); with its key when
 * `keys`.
 */
function SplitItem(props: { tab: PaneId; onClose: () => void; keys?: boolean }) {
  const { tab, onClose } = props;
  const split = useHive((s) => !!splitOf(s, tab));
  const splitKeys = useShortcut("split-terminal");
  return (
    <MenuItem onClose={onClose} action={() => showOpenFailure(splitTerminal(tab))}>
      {split ? "Unsplit" : "Split right"}
      <Keys keys={(props.keys && splitKeys) || undefined} />
    </MenuItem>
  );
}

/** Between a submenu and its item, and the least between it and the window's edges. */
const SUBMENU_GAP = 4;

/** A submenu beside its menu (on its left without room on its right), its first item focused. */
export function Submenu({ label, children }: { label: string; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  // Fixed in the window, so a menu that scrolls does not cut it (36.1).
  useLayoutEffect(() => {
    const el = ref.current as HTMLDivElement;
    const item = (el.parentElement as HTMLElement).getBoundingClientRect();
    const { width, height } = menuSize(el);
    const left = item.right + SUBMENU_GAP;
    const fits = left + width + SUBMENU_GAP <= window.innerWidth;
    el.style.left = `${fits ? left : Math.max(SUBMENU_GAP, item.left - SUBMENU_GAP - width)}px`;
    const lowest = window.innerHeight - height - 2 * SUBMENU_GAP;
    el.style.top = `${Math.max(SUBMENU_GAP, Math.min(item.top - SUBMENU_GAP, lowest))}px`;
    el.querySelector<HTMLElement>("[role=menuitem]")?.focus();
  }, []);
  return (
    <div ref={ref} className="context-menu submenu" role="menu" aria-label={label}>
      {children}
    </div>
  );
}

/**
 * What can take a pane of `tab`'s pair (20.5, 25.1): the other tabs of its worktree, terminals and
 * files, in the bar's order, as [pane, label] after one another. Tabs of the same name (a
 * worktree's plain terminals) also say their place in the bar. Null outside every pair.
 */
function replacements(s: HiveState, tab: PaneId): (PaneId | string)[] | null {
  const split = splitOf(s, tab);
  const own = [...s.tabs, ...s.openFiles].find((t) => paneIdOf(t) === tab);
  if (!split || !own) return null;
  const place = itemWorktree(s, own);
  const same = inBarOrder(
    s,
    [...s.tabs, ...s.openFiles].filter((t) => itemWorktree(s, t) === place),
  );
  const labels = same.map((t) => itemLabel(s, t));
  return same.flatMap((t, i) => {
    const pane = paneIdOf(t);
    if (pane === split.left || pane === split.right) return [];
    const label = labels[i] as string;
    const repeated = labels.indexOf(label) !== labels.lastIndexOf(label);
    return [pane, repeated ? `${label} (tab ${i + 1})` : label];
  });
}

/**
 * For tab `tab` in a pair (20.5): "Replace with ▸", a submenu of its worktree's other tabs,
 * terminals and files (25.1), one of which takes its pane; and "Swap sides".
 */
function PairItems({ tab, onClose }: { tab: PaneId; onClose: () => void }) {
  const others = useHive(useShallow((s) => replacements(s, tab)));
  const [open, setOpen] = useState(false);
  if (!others) return null;
  return (
    <>
      <div className="submenu-anchor">
        <button
          type="button"
          role="menuitem"
          aria-haspopup="menu"
          aria-expanded={open}
          disabled={others.length === 0}
          title={others.length === 0 ? "No other tab in this worktree" : undefined}
          onClick={() => setOpen(!open)}
          onKeyDown={(e) => {
            if (e.key !== "ArrowRight") return;
            e.preventDefault();
            setOpen(true);
          }}
        >
          Replace with
          <CaretRightIcon className="submenu-caret" {...ICON} />
        </button>
        {open && (
          <Submenu label="Replace with">
            {others.map((x, i) =>
              i % 2 ? null : (
                <MenuItem key={x} onClose={onClose} action={() => replacePane(tab, x)}>
                  {typeof x === "number" ? <TerminalIcon /> : <FileIcon />}
                  <MenuLabel>{others[i + 1] as string}</MenuLabel>
                </MenuItem>
              ),
            )}
          </Submenu>
        )}
      </div>
      <MenuItem onClose={onClose} action={() => swapSides(tab)}>
        Swap sides
      </MenuItem>
    </>
  );
}

/** With more than one Claude account, the one terminal `tab` runs as (21.7), atop its menus. */
function AccountNote({ tab }: { tab: number }) {
  const account = useHive((s) => accountLine(s, tab));
  if (!account) return null;
  return (
    <>
      <div className="menu-note">{account}</div>
      <hr />
    </>
  );
}

/**
 * A tab menu's last items: "Pin tab" or "Unpin tab" (29.2), then its Close (`label`), disabled
 * with "Unpin to close" beside it while the tab is pinned.
 */
function PinAndClose(props: {
  item: BarItem;
  label: string;
  close: () => void;
  onClose: () => void;
}) {
  const { item, onClose } = props;
  const pinned = useHive((s) => isPinned(s, item));
  return (
    <>
      <MenuItem onClose={onClose} action={() => togglePin(item)}>
        {pinned ? "Unpin tab" : "Pin tab"}
      </MenuItem>
      <MenuItem
        onClose={onClose}
        action={() => closeRefused(item) || props.close()}
        disabled={pinned}
      >
        {props.label}
        {pinned && <span className="menu-item-note">Unpin to close</span>}
      </MenuItem>
    </>
  );
}

/** A terminal tab's context menu (right click): split it, rearrange its pair, pin or close it. */
function TerminalTabMenu(props: { tab: number; at: TabMenu; onClose: () => void }) {
  const { tab, at, onClose } = props;
  const item = useHive((s) => s.tabs.find((t) => t.id === tab));
  const agent = useHive((s) => Object.values(s.agents).find((a) => a.terminal === tab)?.id);
  const name = useHive((s) => item && itemLabel(s, item));
  const state = useHive((s) => (agent ? (s.agentStates[agent]?.state ?? "idle") : undefined));
  if (!item || name === undefined) return null;
  return (
    <ContextMenu at={at} label="Terminal" onClose={onClose} subject={{ name, state }}>
      <AccountNote tab={tab} />
      {agent && <RemindItems agent={agent} onClose={onClose} divided />}
      <SplitItem tab={tab} onClose={onClose} />
      <PairItems tab={tab} onClose={onClose} />
      <PinAndClose
        item={item}
        label="Close terminal"
        close={() => closeTerminal(tab)}
        onClose={onClose}
      />
    </ContextMenu>
  );
}

/** A file tab's context menu (25.1, also on its pane's header), as a terminal's. */
function FileTabMenu({ at, onClose }: { at: TabMenu; onClose: () => void }) {
  const file = useHive((s) => paneFile(s, at.tab));
  if (!file) return null;
  return (
    <ContextMenu at={at} label="File" onClose={onClose} subject={fileSubject(file.path)}>
      <SplitItem tab={at.tab} onClose={onClose} />
      <PairItems tab={at.tab} onClose={onClose} />
      <PinAndClose item={file} label="Close file" close={() => closeFile(file)} onClose={onClose} />
    </ContextMenu>
  );
}

type PaneMenu = { tab: number; x: number; y: number; selection: boolean };

/**
 * The menu of a terminal itself (17.20, right click or a two-finger tap in it): an app menu,
 * never the WebView's (#53). Copy, Paste and Clear do what their keys do.
 */
function TerminalPaneMenu({ menu, onClose }: { menu: PaneMenu; onClose: () => void }) {
  const mac = isMac();
  const run = (action: "copy" | "paste" | "clear") => () => terminalAction(menu.tab, action);
  return (
    <ContextMenu at={menu} label="Terminal" onClose={onClose}>
      <AccountNote tab={menu.tab} />
      <MenuItem onClose={onClose} action={run("copy")} disabled={!menu.selection}>
        Copy
        <Keys keys={mac ? "⌘C" : "Ctrl+Shift+C"} />
      </MenuItem>
      <MenuItem onClose={onClose} action={run("paste")}>
        Paste
        <Keys keys={mac ? "⌘V" : "Ctrl+Shift+V"} />
      </MenuItem>
      <MenuItem onClose={onClose} action={run("clear")}>
        Clear
        <Keys keys={mac ? "⌘K" : undefined} />
      </MenuItem>
      <hr />
      <SplitItem tab={menu.tab} onClose={onClose} keys />
      <PairItems tab={menu.tab} onClose={onClose} />
    </ContextMenu>
  );
}

/**
 * Where xterm.js renders; the terminal manager owns everything inside it. Split, the two panes
 * sit side by side; beside a file (25.1), it takes its side of the divider (`half`). A right
 * click in a terminal opens its menu. A tab of the worktree dragged from the bar onto a pane, file
 * or terminal, takes it, or onto a tab alone makes a pair on the side it is dropped (20.5, 25.1),
 * highlighted: the whole terminal body takes the drop, ahead of an editor under it.
 */
function TerminalHost(props: { hidden: boolean; half?: "left" | "right" }) {
  const { hidden, half } = props;
  const ref = useRef<HTMLDivElement>(null);
  // The terminal to give the keyboard: none while a file's pane has the focus.
  const active = useHive((s) => (terminalShown(s) ? s.activeTab : null));
  const panes = useHive(useShallow(shownTerminals));
  const share = useHive(leftShare);
  const [drop, setDrop] = useState<"left" | "right" | null>(null);
  const [menu, setMenu] = useState<PaneMenu | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const [output, setOutput] = useState<OutputAt | null>(null);
  const closeOutput = useCallback(() => setOutput(null), []);
  useEffect(() => {
    const host = ref.current as HTMLDivElement;
    const body = host.parentElement as HTMLElement;
    const onMenu = (event: globalThis.MouseEvent) => {
      // The WebView's own menu, in a field laid over the pane (its search, a note, 36.12).
      const at = inTerminal(event.target) ? terminalAt(event.target) : null;
      if (!at) return;
      event.preventDefault();
      setMenu({ tab: at.id, selection: at.selection, x: event.clientX, y: event.clientY });
    };
    // A prompt's bar (38.12): its press selects nothing and leaves the focus where it is.
    const onPress = (event: globalThis.MouseEvent) => {
      if (event.button !== 0 || !commandAt(event.target)) return;
      event.preventDefault();
      event.stopPropagation();
    };
    const onClick = (event: globalThis.MouseEvent) => {
      const at = commandAt(event.target);
      if (at) setOutput({ ...at, x: event.clientX, y: event.clientY });
    };
    const side = (event: DragEvent) => {
      const box = body.getBoundingClientRect();
      return event.clientX < box.left + box.width * leftShare(useHive.getState())
        ? "left"
        : "right";
    };
    const dragged = () => {
      const key = draggedFrom("tabs");
      return key !== null && droppable(useHive.getState(), key) !== null ? key : null;
    };
    const onOver = (event: DragEvent) => {
      if (!dragged()) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
      setDrop(side(event));
    };
    const onLeave = (event: DragEvent) => {
      if (!body.contains(event.relatedTarget as Node | null)) setDrop(null);
    };
    const onDrop = (event: DragEvent) => {
      setDrop(null);
      const key = dragged();
      if (!key) return;
      event.preventDefault();
      event.stopPropagation();
      dropOnPane(key, side(event));
    };
    const drops = { dragover: onOver, dragleave: onLeave, drop: onDrop };
    host.addEventListener("contextmenu", onMenu);
    host.addEventListener("mousedown", onPress, true);
    host.addEventListener("click", onClick);
    for (const [type, on] of Object.entries(drops))
      body.addEventListener(type, on as EventListener, true);
    const unmount = mountTerminals(host);
    return () => {
      host.removeEventListener("contextmenu", onMenu);
      host.removeEventListener("mousedown", onPress, true);
      host.removeEventListener("click", onClick);
      for (const [type, on] of Object.entries(drops))
        body.removeEventListener(type, on as EventListener, true);
      unmount();
    };
  }, []);
  // Shown again after the file's tab: the focused terminal takes the focus back.
  useEffect(() => {
    if (!hidden) showTerminals(panes, active);
  }, [panes, active, hidden]);
  const split = panes.length > 1 && !hidden;
  return (
    <>
      <div
        className="terminal-host"
        ref={ref}
        hidden={hidden}
        data-split={split || undefined}
        data-half={half}
      />
      {drop && (
        <div
          className="pane-drop"
          data-side={drop}
          style={{ "--drop": share } as CSSProperties}
          aria-hidden="true"
        />
      )}
      {!hidden && panes.length > 0 && <HostOverlay />}
      <TerminalSearch />
      <ResumeStrips />
      {/* Out of the terminal's body, whose own layers are under the side panel's. */}
      {menu && createPortal(<TerminalPaneMenu menu={menu} onClose={closeMenu} />, document.body)}
      {output && createPortal(<OutputMenu at={output} onClose={closeOutput} />, document.body)}
    </>
  );
}

/** The left pane's share of the terminal area: the divider's in a split, else half (a drop there makes a pair). */
const leftShare = (s: HiveState) => (shownSplit(s) ? s.splitPercent / 100 : 0.5);

/** A worktree without terminals yet: its tab bar is empty. */
function NoTerminals({ worktree }: { worktree: string }) {
  const name = useHive((s) => worktreeAt(s, worktree)?.worktree.name ?? worktree);
  // A Viewer opens no terminal (29.13c).
  const change = useHive(mayChange);
  return (
    <div className="empty-state">
      <div className="empty-state-content centered">
        <TerminalWindowIcon size={28} weight="light" aria-hidden="true" />
        <p>No terminal in {name}</p>
        {change && (
          <div className="empty-state-actions">
            <button
              type="button"
              className="primary"
              onClick={() => showOpenFailure(openTerminal(worktree))}
            >
              New terminal
            </button>
            <button
              type="button"
              className="secondary"
              title="New chat: a terminal running claude"
              onClick={() => showOpenFailure(openClaude(worktree))}
            >
              New chat
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

/**
 * The tab bar's "+": a menu to open a terminal or a new file (its name asked first)
 * in `worktree`. Enter, Space or ↓ open it; Esc closes it and gives the focus back to "+".
 */
function NewTabButton({ worktree }: { worktree: string | null }) {
  const [plus, setPlus] = useState<HTMLButtonElement | null>(null);
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  const close = useCallback(() => {
    setAt(null);
    plus?.focus();
  }, [plus]);
  const show = () => {
    const box = (plus as HTMLButtonElement).getBoundingClientRect();
    setAt({ x: box.left, y: box.bottom + 4 });
  };
  const act = (action: (worktree: string) => void) => () => {
    close();
    action(worktree as string);
  };
  // A Viewer opens no terminal and makes no file (29.13c).
  const change = useHive(mayChange);
  if (!change) return null;
  return (
    <>
      <button
        ref={setPlus}
        type="button"
        className="ghost new-tab"
        title="New terminal or file"
        aria-label="New terminal or file"
        aria-haspopup="menu"
        aria-expanded={at !== null}
        disabled={worktree === null}
        onClick={() => (at ? close() : show())}
        onKeyDown={(e) => {
          if (e.key !== "ArrowDown") return;
          e.preventDefault();
          show();
        }}
      >
        <PlusIcon size={14} />
      </button>
      {at && worktree !== null && (
        <ContextMenu at={at} label="New tab" onClose={close} anchor={plus}>
          <button
            type="button"
            role="menuitem"
            onClick={act((w) => showOpenFailure(openTerminal(w)))}
          >
            Terminal
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={act((w) => openFileDialog({ worktree: w, folder: "", path: null }))}
          >
            New file…
          </button>
        </ContextMenu>
      )}
    </>
  );
}

/** The view of the file pane `id` shows, on its `side` in a pair (25.1). */
function FilePane(props: { id: string; side?: "left" | "right"; onMenu: (menu: TabMenu) => void }) {
  const { id, side, onMenu } = props;
  const file = useHive(
    useShallow((s) => {
      const tab = paneFile(s, id);
      return tab ? { worktree: tab.worktree, path: tab.path } : null;
    }),
  );
  if (!file) return null;
  return (
    <FileView
      worktree={file.worktree}
      file={file}
      pane={side}
      onMenu={(event) => {
        event.preventDefault();
        onMenu({ tab: id, x: event.clientX, y: event.clientY });
      }}
    />
  );
}

// "+" opens a terminal or a new file in the selected worktree; Ctrl+Shift+T opens the worktree picker. Only
// the selected worktree's tabs show (a project's are its main worktree's).
export function TerminalArea() {
  const empty = useHive((s) => s.projects !== null && Object.keys(s.projects).length === 0);
  const tabs = useHive(useShallow(visibleTabs));
  // One selector, so the bar is built once per store update: each item, then its key.
  const bar = useHive(useShallow((s) => barItems(s).flatMap((item) => [item, barKey(s, item)])));
  const items = bar.filter((x): x is BarItem => typeof x !== "string");
  const keys = bar.filter((x): x is string => typeof x === "string");
  const drag = useReorder("tabs", moveTab, true);
  const viewTabs = useHive(useShallow(placeViewTabs));
  const prompts = useHive(useShallow(placePrompts));
  // What shows, left to right: the terminals in their host, each file in its view.
  const panes = useHive(useShallow(shownPanes));
  const file = panes.some((pane) => typeof pane === "string");
  const strip = useShownTabInSight(useHive(shownPane));
  const selected = useHive(selectedPlace);
  const percent = useHive((s) => s.splitPercent);
  const [menu, setMenu] = useState<TabMenu | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const ofPrompt = (p: PromptTab) => {
    const key = promptKey(p);
    return { key, element: <PromptTabItem key={key} prompt={p} /> };
  };
  // Every tab of the strip, in its order, with what its id is made of (`tabId`).
  const shown = [
    ...items.flatMap((item, i) => {
      const moved = drag(keys[i] as string);
      if ("path" in item) {
        const key = fileKey(item);
        return [{ key, element: <FileTab key={key} file={item} onMenu={setMenu} drag={moved} /> }];
      }
      const key = String(item.id);
      const element = <TerminalTab key={key} tab={item} onMenu={setMenu} drag={moved} />;
      return [{ key, element }, ...prompts.filter((p) => p.terminal === item.id).map(ofPrompt)];
    }),
    // Its terminal's tab closed: what was typed is still here (38.11).
    ...prompts
      .filter((p) => !items.some((item) => "id" in item && item.id === p.terminal))
      .map(ofPrompt),
    ...viewTabs.map((tab) => {
      const key = viewTabKey(tab);
      return { key, element: <PluginTab key={key} tab={tab} /> };
    }),
  ];
  return (
    // A press or a key in a tab or pane (a terminal typed in, a file edited) is the user's: the
    // launch restore ends (28.27). Not focus: panes are focused from code too.
    <section
      className="terminals"
      aria-label="Terminals"
      onPointerDownCapture={endRestore}
      onKeyDownCapture={endRestore}
    >
      {/* A drop on the bar's empty part, past the last tab, moves a tab to the end. "+" stays in
          view while the tabs scroll. */}
      <div className="bar" {...drag.end(keys.at(-1))}>
        {/* Only tabs may be in a tablist, and each has its × beside it: it owns them by their ids
            (39.14), laid over the bar with nothing to see or press. */}
        <div
          role="tablist"
          className="tablist"
          aria-label="Open terminals and files"
          aria-owns={shown.map((tab) => tabId(tab.key)).join(" ")}
        />
        <div ref={strip} className="tabs">
          {shown.map((tab) => tab.element)}
        </div>
        <NewTabButton worktree={selected} />
      </div>
      {menu &&
        (typeof menu.tab === "number" ? (
          <TerminalTabMenu tab={menu.tab} at={menu} onClose={closeMenu} />
        ) : (
          <FileTabMenu at={menu} onClose={closeMenu} />
        ))}
      <div className="terminal-body" style={{ "--split": percent / 100 } as CSSProperties}>
        {empty && tabs.length === 0 && !file && <EmptyState />}
        {!empty && selected !== null && tabs.length === 0 && !file && (
          <NoTerminals worktree={selected} />
        )}
        <TerminalHost
          hidden={tabs.length === 0 || !panes.some((pane) => typeof pane === "number")}
          half={
            panes.length > 1 && file ? (typeof panes[0] === "number" ? "left" : "right") : undefined
          }
        />
        {panes.map((pane) => {
          if (typeof pane !== "string") return null;
          if (pane.startsWith("prompt:")) return <PromptPane key={pane} />;
          if (pane.startsWith("view:")) return <PluginTabPane key={pane} id={pane} />;
          const side = panes.length > 1 ? (pane === panes[0] ? "left" : "right") : undefined;
          return <FilePane key={pane} id={pane} side={side} onMenu={setMenu} />;
        })}
        {panes.length > 1 && <ResizeHandle side="split" />}
      </div>
    </section>
  );
}

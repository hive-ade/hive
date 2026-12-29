import {
  HourglassIcon,
  PlusIcon as NewChatIcon,
  RepeatIcon,
  TerminalWindowIcon,
} from "@phosphor-icons/react";
import {
  type KeyboardEvent,
  type MouseEvent,
  memo,
  type ReactNode,
  useEffect,
  useRef,
  useSyncExternalStore,
} from "react";
import { useShallow } from "zustand/react/shallow";
import { placeOf } from "../agentPlaces";
import { sessionOf } from "../hosts";
import { useKeymap, useShortcut, withKeys } from "../keymap";
import { LIMITS } from "../persist";
import type {
  Agent,
  AgentState,
  AgentStatus,
  AgentUsage,
  BackgroundCommand,
  NoteTarget,
  Project,
  PromptCache,
  SharedTerminal,
  Stuck,
  Subagent,
  Worktree,
  WorktreeStatus,
} from "../protocol";
import { reminderLine, reminderNote } from "../remind";
import { useReorder } from "../reorder";
import {
  accountLine,
  activateTab,
  type HiveState,
  inAgentOrder,
  linkDown,
  mayChange,
  mayOwn,
  mostUrgent,
  moveAgent,
  muted,
  noteOn,
  openAgentMenu,
  openMenu,
  openModal,
  openProjectMenu,
  select,
  spaceProjects,
  stepAgent,
  toggleCollapsed,
  useHive,
} from "../store";
import { stuckLine, stuckLines, stuckLong } from "../stuck";
import { openClaude, showOpenFailure, watchTerminal } from "../terminals";
import { transport } from "../transport";
import { cacheMinutes, cacheNote, runsWith } from "../usage";
import { ConflictMark, uncheckedText } from "./Conflicts";
import { HostDown } from "./Hosts";
import {
  BranchIcon,
  ChevronIcon,
  FolderIcon,
  GroupIcon,
  PlainFolderIcon,
  PlusIcon,
  RefreshIcon,
} from "./icons";
import { TerminalPresence, WorktreePresence } from "./Presence";
import { PullBadge, usePullBadges } from "./PullsView";
import { Counts } from "./RightPanel";
import { RunBadge, useRunBadges } from "./RunsView";
import { ResizeHandle } from "./resize";
import { SpaceSwitcher } from "./SpaceSwitcher";
import { STATE_LABEL, StateCell, useArrival } from "./StateCell";

/**
 * Arrow keys in the tree (#35): up/down move between rows, left/right collapse and expand a
 * project; Enter selects (the rows are buttons).
 */
function moveInTree(event: KeyboardEvent<HTMLElement>): void {
  // An agent row took Alt+↑/↓ to reorder itself (8.2).
  if (event.defaultPrevented) return;
  const rows = [...event.currentTarget.querySelectorAll<HTMLElement>(".row-main")];
  const row = rows.indexOf(document.activeElement as HTMLElement);
  if (row < 0) return;
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    rows[row + (event.key === "ArrowDown" ? 1 : -1)]?.focus();
  } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
    const chevron = rows[row].parentElement?.querySelector<HTMLElement>("button.chevron");
    const open = chevron?.getAttribute("aria-expanded") === "true";
    if (open === (event.key === "ArrowLeft")) chevron?.click();
  } else {
    return;
  }
  event.preventDefault();
}

/**
 * A row's "+" shows on keyboard focus (7.13) by CSS, which hides it the moment the row's last
 * badge lets the focus go: a Tab onto it then fell to the page (34.1). The row (this ref) keeps
 * it shown (`data-plus`) while the focus goes to it, and lets it go when the focus leaves it.
 */
function keepPlus(row: HTMLDivElement | null) {
  if (!row) return;
  const left = (e: globalThis.FocusEvent) => {
    const to = e.relatedTarget;
    const plus = to instanceof HTMLElement && to.matches(".new-chat") && row.contains(to);
    row.toggleAttribute("data-plus", plus);
  };
  row.addEventListener("focusout", left);
  return () => row.removeEventListener("focusout", left);
}

/**
 * A collapsed node's most urgent state inside (rule 1), by the service's urgency. It arrives
 * (33.23) when a call makes it show another state, never when an agent already behind it calls.
 */
function Rollup({ agents }: { agents: (a: Agent) => boolean }) {
  const top = useHive(
    useShallow((s) => {
      const inside = Object.values(s.agents).filter(agents);
      const status = mostUrgent(s, inside);
      // The agent whose state it shows: its call is the one that may make it arrive.
      const agent = inside.find((a) => s.agentStates[a.id] === status);
      return { status, call: agent && s.agentCalls[agent.id] };
    }),
  );
  const calls = useArrival(top.status?.state, top.call);
  return (
    top.status && (
      <StateCell
        key={calls}
        state={top.status.state}
        muted={muted(top.status)}
        note={reminderNote(top.status)}
        arrive={calls > 0}
      />
    )
  );
}

// ponytail: plain list, add TanStack Virtual when trees get long.
export function Sidebar() {
  // Its tooltips name the keymap's chords (28.7).
  useKeymap();
  const all = useHive(useShallow(spaceProjects));
  const width = useHive((s) => s.sidebarWidth);
  // The shown host's link is down (26.18): its last tree, dimmed.
  const dimmed = useHive((s) => linkDown(s, s.host));
  // A group (14.1) is no repository: no pull requests or runs of its own.
  const ids = all.filter((p) => !p.group).map((p) => p.id);
  usePullBadges(ids);
  useRunBadges(ids);
  // A group's repositories show under it.
  const list = all.filter((p) => !p.parent);
  const inside = (group: Project) => all.filter((p) => p.parent === group.id);
  // Projects are the owner's to add (29.13c, spike §3's role table).
  const own = useHive(mayOwn);
  // With no service the tree says what it waits for (34.1).
  const connected = useHive((s) => s.connection.status === "connected");
  return (
    <nav
      className="sidebar"
      aria-label="Projects"
      onKeyDown={moveInTree}
      style={{ width, minWidth: LIMITS.sidebar.min }}
    >
      <ResizeHandle side="sidebar" />
      <div className="bar">
        <SpaceSwitcher />
        <div className="sidebar-actions">
          <button
            type="button"
            className="ghost icon"
            title="Refresh worktrees"
            onClick={() => void transport.listProjects()}
          >
            <RefreshIcon />
          </button>
          {own && (
            <button
              type="button"
              className="ghost"
              title={withKeys("Add project", "add-project")}
              onClick={() => openModal("add-project")}
            >
              <PlusIcon />
              <span>Project</span>
            </button>
          )}
        </div>
      </div>
      <HostDown />
      <div className="sidebar-tree" data-dimmed={dimmed || undefined}>
        {list.length === 0 ? (
          <EmptyTree connected={connected} own={own} />
        ) : (
          <ul>
            {list.map((p) => (
              <ProjectNode key={p.id} project={p} inside={inside(p)} />
            ))}
          </ul>
        )}
      </div>
    </nav>
  );
}

/**
 * The tree with no project (34.1): what to do about it, the key of the header's "+ Project" for
 * the owner; with no service, that the projects come with it.
 */
function EmptyTree({ connected, own }: { connected: boolean; own: boolean }) {
  const key = useShortcut("add-project");
  if (!connected) return <div className="hint">Projects show once the service connects</div>;
  return (
    <div className="hint tree-empty">
      <span className="tree-empty-title">No projects</span>
      {own && <span>Add a repository with Project{key && <kbd>{key}</kbd>}</span>}
    </div>
  );
}

/**
 * A project and its worktrees; or a group (14.1): its own agents (in its folder, its one
 * worktree), then its repositories (`inside`), one level in.
 */
function ProjectNode({
  project,
  inside = [],
  inGroup = false,
}: {
  project: Project;
  inside?: Project[];
  inGroup?: boolean;
}) {
  const open = useHive((s) => !s.collapsed[project.id]);
  const selection = useHive((s) => s.selection);
  // A subagent's own worktree has no row, only its line's tooltip (9.35); the service leaves
  // out those where an agent or a terminal of the human's is. The same worktree objects while
  // that holds, so a hook event re-renders no row (9.23).
  const shown = useHive(
    useShallow((s) => project.worktrees.filter((w) => !s.subagentWorktrees.includes(w.id))),
  );
  // Collapsed, it shows the most urgent state of every agent inside, its repositories' too.
  const places = new Set([project, ...inside].flatMap((p) => p.worktrees.map((w) => w.id)));
  // A Viewer opens no chat (29.13c).
  const change = useHive(mayChange);
  return (
    <li className={inGroup ? "in-group" : undefined}>
      <div
        ref={keepPlus}
        className={
          project.folder
            ? "tree-row project group folder"
            : project.group
              ? "tree-row project group"
              : "tree-row project"
        }
        title={project.path}
        data-selected={selection === project.id}
      >
        <button
          type="button"
          className="chevron"
          aria-label={`${open ? "Collapse" : "Expand"} ${project.name}`}
          aria-expanded={open}
          onClick={() => toggleCollapsed(project.id)}
        >
          <ChevronIcon open={open} />
        </button>
        <button
          type="button"
          className="row-main"
          aria-current={selection === project.id}
          aria-haspopup="menu"
          onClick={() => select(project.id)}
          onContextMenu={(e) => openProjectMenu({ project: project.id, ...menuAt(e) })}
        >
          {project.folder ? <PlainFolderIcon /> : project.group ? <GroupIcon /> : <FolderIcon />}
          <span className="label">{project.name}</span>
          {!open && <Rollup agents={(a) => places.has(a.worktree ?? "")} />}
        </button>
        {project.group && change && (
          <button
            type="button"
            className="new-chat"
            title="New chat: a terminal running claude"
            aria-label={`New chat in ${project.name}`}
            onClick={() => showOpenFailure(openClaude(project.path))}
          >
            <NewChatIcon size={12} weight="bold" aria-hidden="true" />
          </button>
        )}
      </div>
      {open && (
        <ul>
          {project.error && (
            <li className="tree-error" title={project.error}>
              {project.error}
            </li>
          )}
          {project.group ? (
            <>
              <AgentRows place={project.id} />
              {inside.map((p) => (
                <ProjectNode key={p.id} project={p} inGroup />
              ))}
            </>
          ) : (
            // A review (27.4) shows under the worktree it reviews.
            shown
              .filter((w) => !shown.some((r) => r.id === w.review_of))
              .map((w) => <WorktreeNode key={w.id} worktree={w} />)
          )}
        </ul>
      )}
    </li>
  );
}

/** The agents the service placed in `place` (a worktree, or a group's folder), in the user's order. */
const useAgentsIn = (place: string) =>
  useHive(
    useShallow((s) =>
      inAgentOrder(
        Object.values(s.agents).filter((a) => a.worktree === place),
        s.agentOrder,
      ),
    ),
  );

/** A group's own agents (14.1), each movable among them as a worktree's are (8.2). */
function AgentRows({ place }: { place: string }) {
  const agents = useAgentsIn(place);
  const drag = useReorder(`agents:${place}`, moveAgent);
  return agents.map((a) => <AgentRow key={a.id} agent={a} drag={drag(a.id)} />);
}

/** Where a row's context menu opens: at the pointer, or under the row for the menu key. */
export function menuAt(e: MouseEvent<HTMLElement>): { x: number; y: number } {
  e.preventDefault();
  // The keyboard's menu key gives no pointer position.
  const row = e.currentTarget.getBoundingClientRect();
  const keyboard = e.clientX === 0 && e.clientY === 0;
  return { x: keyboard ? row.left + 24 : e.clientX, y: keyboard ? row.bottom : e.clientY };
}

const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** The service's status of a worktree as small badges, each explained by its tooltip. */
function Health({ status: s }: { status: WorktreeStatus }) {
  return (
    <span className="health">
      {!!s.ahead && (
        <span title={`${plural(s.ahead, "commit")} not on the main worktree's branch`}>
          ↑{s.ahead}
        </span>
      )}
      {!!s.behind && (
        <span title={`${plural(s.behind, "commit")} on the main worktree's branch not here`}>
          ↓{s.behind}
        </span>
      )}
      {s.added > 0 || s.removed > 0 ? (
        <span
          className="health-lines"
          title={`${plural(s.changes, "changed file")}, +${s.added} −${s.removed} lines`}
        >
          <Counts added={s.added} removed={s.removed} />
        </span>
      ) : (
        // Changes with no lines (binary or empty files) still show, as their file count.
        s.changes > 0 && <span title={plural(s.changes, "changed file")}>●{s.changes}</span>
      )}
      {s.merged && <span title="Every commit is on the main worktree's branch">merged</span>}
    </span>
  );
}

/** The shown reviews of the worktree `id` (27.4), as the service marks them. */
const reviewsOf = (s: HiveState, id: string) =>
  Object.values(s.projects ?? {})
    .flatMap((p) => p.worktrees)
    .filter((r) => r.review_of === id && !s.subagentWorktrees.includes(r.id));

/**
 * A worktree, its agents and the reviews of it (27.4), a review marked with the name of the
 * worktree it reviews (`reviewed`); it collapses only when it has agents or reviews, as in the
 * prototype. It renders again only when its worktree, its reviews, its agents or their order
 * change, not on another worktree's hook event (9.23).
 */
const WorktreeNode = memo(function WorktreeNode({
  worktree: w,
  reviewed,
}: {
  worktree: Worktree;
  reviewed?: string;
}) {
  const agents = useAgentsIn(w.id);
  const reviews = useHive(useShallow((s) => reviewsOf(s, w.id)));
  const shared = useHive(useShallow((s) => sharedIn(s.sharedTerminals, w.path)));
  const open = useHive((s) => !s.collapsed[`worktree:${w.id}`]);
  const selected = useHive((s) => s.selection === w.id);
  // Agents move only among their worktree's: the service places each by its cwd (8.2).
  const drag = useReorder(`agents:${w.id}`, moveAgent);
  // A Viewer opens no chat (29.13c).
  const change = useHive(mayChange);
  const note = useNoteLine({ kind: "worktree", path: w.path });
  const unchecked = useHive((s) => uncheckedText(s.conflicts[w.path]));
  return (
    <li className={reviewed ? "in-review" : undefined}>
      <div
        ref={keepPlus}
        className="tree-row worktree"
        title={[w.path, note, unchecked].filter(Boolean).join("\n")}
        data-selected={selected}
      >
        {/* One fixed box with or without agents, so every worktree's icon lines up (7.13). */}
        <span className="chevron-box">
          {agents.length + reviews.length + shared.length > 0 && (
            <button
              type="button"
              className="chevron"
              aria-label={`${open ? "Collapse" : "Expand"} ${w.name}`}
              aria-expanded={open}
              onClick={() => toggleCollapsed(`worktree:${w.id}`)}
            >
              <ChevronIcon open={open} />
            </button>
          )}
        </span>
        <button
          type="button"
          className="row-main"
          aria-current={selected}
          aria-haspopup="menu"
          onClick={() => select(w.id)}
          onContextMenu={(e) => openMenu({ worktree: w.id, ...menuAt(e) })}
        >
          <BranchIcon />
          <span className="label">{w.name}</span>
          {reviewed && (
            <span className="badge review-badge" title={`A review of ${reviewed}`}>
              review
            </span>
          )}
        </button>
        <WorktreePresence path={w.path} />
        {w.status && <Health status={w.status} />}
        <ConflictMark worktree={w.id} />
        <PullBadge worktree={w.id} />
        <RunBadge worktree={w.id} />
        {/* After the badges, in the row's right column of indicators (7.13). */}
        {!open && (
          <Rollup agents={(a) => a.worktree === w.id || reviews.some((r) => r.id === a.worktree)} />
        )}
        {change && (
          <button
            type="button"
            className="new-chat"
            title="New chat: a terminal running claude"
            aria-label={`New chat in ${w.name}`}
            onClick={() => showOpenFailure(openClaude(w.path))}
          >
            <NewChatIcon size={12} weight="bold" aria-hidden="true" />
          </button>
        )}
      </div>
      {open && (
        <ul>
          {agents.map((a) => (
            <AgentRow key={a.id} agent={a} drag={drag(a.id)} />
          ))}
          {reviews.map((r) => (
            <WorktreeNode key={r.id} worktree={r} reviewed={w.name} />
          ))}
          {shared.map((t) => (
            <SharedTerminalRow key={t.id} terminal={t} />
          ))}
        </ul>
      )}
    </li>
  );
});

/** The terminals of a shared service in the worktree `path` (29.14a), by id. */
export function sharedIn(terminals: SharedTerminal[], path: string): SharedTerminal[] {
  return terminals.filter((t) => t.worktree === path);
}

/**
 * A shared service's terminal under its worktree (29.14a), tagged with who opened it: a click
 * watches it read-only in a tab of its own.
 */
function SharedTerminalRow({ terminal: t }: { terminal: SharedTerminal }) {
  return (
    <li>
      <div className="tree-row shared-terminal" title={t.cwd}>
        <button
          type="button"
          className="row-main"
          title={`Watch terminal ${t.id}, opened by ${t.opener}, read-only`}
          onClick={() => showOpenFailure(watchTerminal(t))}
        >
          <TerminalWindowIcon className="shared-terminal-icon" size={14} aria-hidden="true" />
          <span className="label">Terminal {t.id}</span>{" "}
          <span className="badge opener-badge">{t.opener}</span>
        </button>
      </div>
    </li>
  );
}

/** How long a state has lasted, from its start and now (ms): "12s", "3m", "1h". */
export function elapsed(since: number, now: number): string {
  const seconds = Math.max(0, Math.floor((now - since) / 1000));
  if (seconds < 60) return `${seconds}s`;
  if (seconds < 3600) return `${Math.floor(seconds / 60)}m`;
  return `${Math.floor(seconds / 3600)}h`;
}

/**
 * One clock for every row: a single 1 s timer, running while any row shows a time and the
 * window is visible (D18.11); shown again, the rows catch up at once.
 */
const clock = {
  now: Date.now(),
  rows: new Set<() => void>(),
  timer: 0 as unknown,
  unwatch: () => {},
};
function tick() {
  clock.now = Date.now();
  for (const r of clock.rows) r();
}
function startClock() {
  tick();
  clock.timer = setInterval(tick, 1000);
}
function onTick(row: () => void) {
  if (clock.rows.size === 0) {
    if (useHive.getState().visible) startClock();
    clock.unwatch = useHive.subscribe((s, prev) => {
      if (s.visible === prev.visible) return;
      if (s.visible) startClock();
      else clearInterval(clock.timer as number);
    });
  }
  clock.rows.add(row);
  return () => {
    clock.rows.delete(row);
    if (clock.rows.size > 0) return;
    clock.unwatch();
    clearInterval(clock.timer as number);
  };
}
/** No clock: for a row with nothing to count. */
const noTick = () => () => {};
/** The time since `since`, as `elapsed` reads it: a row renders only when its text changes. */
export const useElapsed = (since: number) =>
  useSyncExternalStore(onTick, () => elapsed(since, clock.now));

/** The clock's time (ms), read again each second while `runs`: for a picture that grows (37.8). */
export const useClock = (runs: boolean): number =>
  useSyncExternalStore(runs ? onTick : noTick, () => clock.now);

/** What the tooltip of an agent's row or tab says of it and its subagents looking stuck (37.6). */
export const useStuckLines = (status: AgentStatus | undefined): string =>
  useSyncExternalStore(stuckLong(status) ? onTick : noTick, () => stuckLines(status, clock.now));

/**
 * The quiet sign of an agent, or a subagent, that looks stuck (37.6): it repeats a call, or is long
 * in one. Its words are its tooltip and what screen readers say; no colour, since it asks nothing.
 */
function StuckSign({ stuck }: { stuck: Stuck }) {
  const long = stuck.kind === "long";
  const words = useSyncExternalStore(long ? onTick : noTick, () => stuckLine(stuck, clock.now));
  const Icon = long ? HourglassIcon : RepeatIcon;
  return (
    <span className="stuck-sign" role="img" aria-label={words} title={words}>
      <Icon size={12} aria-hidden="true" />
    </span>
  );
}

/** The time in the state: the last thing on the state's line, never cut (#52, 33.2 §5.1). */
function Since({ since }: { since: number }) {
  return <span className="state-time">{useElapsed(since)}</span>;
}

/**
 * What an agent waiting for you says of its prompt cache (36.17): how long it still lasts, or that
 * a large one went cold, before you prompt it; counted on the rows' clock.
 */
function useCacheNote(cache: PromptCache | undefined, state: AgentState | undefined) {
  const shown = state?.startsWith("waiting_") ? cache : undefined;
  const minutes = useSyncExternalStore(shown ? onTick : noTick, () =>
    shown ? cacheMinutes(shown, clock.now) : null,
  );
  return shown ? cacheNote(shown, minutes) : null;
}

/**
 * An agent's two lines beside its cell (33.2 §5.1, approved with the tree): who it is (the title,
 * then the share of its context used), and its state (the name, what it is doing, its prompt cache
 * while it waits for you, for how long). The time and the context share never shrink: the activity
 * gives way first, then the cache, left out whole, then the state's name; on the first line, the
 * title. The cell names the state for screen readers; it arrives on a call (`arrive`, keyed by its
 * parent).
 */
function StateLines({
  state,
  doing,
  usage,
  cache,
  title,
  quiet,
  note,
  calls,
}: {
  state: AgentState;
  doing?: AgentStatus;
  usage?: AgentUsage;
  cache?: string;
  title: ReactNode;
  quiet?: boolean;
  note?: string;
  calls: number;
}) {
  const activity = doing?.activity && <span className="state-activity">{doing.activity}</span>;
  return (
    <>
      <StateCell key={calls} state={state} muted={quiet} note={note} arrive={calls > 0} />
      <span className="agent-lines">
        <span className="label" data-muted={quiet || undefined}>
          {title}
        </span>
        {usage && (
          <span className="state-ctx" title={`${usage.context_tokens} context tokens`}>
            ctx {Math.floor((usage.context_tokens * 100) / usage.context_limit)}%
          </span>
        )}
        <span className="state-line">
          <span
            className="state-label"
            data-state={state}
            data-muted={quiet || undefined}
            aria-hidden="true"
          >
            {STATE_LABEL[state]}
          </span>
          {cache ? (
            <span className="state-fit">
              {activity}
              <span className="state-cache">{cache}</span>
            </span>
          ) : (
            activity
          )}
          {doing?.stuck && <StuckSign stuck={doing.stuck} />}
          {doing && <Since since={doing.since_ms} />}
        </span>
      </span>
    </>
  );
}

/** The number of the place an agent is in (36.16), quiet before its name; a long name never cuts it. */
function PlaceNumber({ place }: { place: number }) {
  const keys = useShortcut(`go-to-place-${place}`);
  return (
    <span className="agent-place" title={`Place ${place}${keys && ` (${keys})`}`}>
      <span aria-hidden="true">{place}</span>
      <span className="sr-only">{`Place ${place}, `}</span>
    </span>
  );
}

/** The user's note on `target` of the shown host (36.12), as a line of its row's tooltip. */
function useNoteLine(target: NoteTarget): string | undefined {
  const note = useHive((s) => noteOn(s, s.host, target));
  return note && `Note: ${note}`;
}

/**
 * An agent, under the worktree the service placed it in, with its live subagents as quiet lines
 * (9.35); clicking the agent shows its terminal. States are the service's (#37); until the first
 * `agent_state` arrives the agent shows as idle, as `SessionStart` leaves it.
 */
function AgentRow({
  agent,
  drag,
}: {
  agent: Agent;
  drag: ReturnType<ReturnType<typeof useReorder>>;
}) {
  const tab = useHive((s) => s.tabs.find((t) => t.id === agent.terminal));
  const picked = useHive((s) => s.selection === agent.id);
  const shown = useHive((s) => s.activeTab === agent.terminal) || picked;
  const status = useHive((s) => s.agentStates[agent.id]);
  const usage = useHive((s) => s.agentUsage[agent.id]);
  const cache = useCacheNote(
    useHive((s) => s.agentCaches[agent.id]),
    status?.state,
  );
  // Its cell arrives on each of the service's calls (33.23).
  const call = useHive((s) => s.agentCalls[agent.id]);
  const calls = useArrival(status?.state, call);
  // The session's name, as on its tab; until it has one, "Claude".
  const name = useHive((s) => s.agentTitles[agent.id] ?? "Claude");
  const badge = useHive((s) => s.terminals[agent.terminal]?.badge);
  const shared = useHive((s) => s.terminals[agent.terminal]?.shared);
  const account = useHive((s) => accountLine(s, agent.terminal));
  const noted = useNoteLine({ kind: "session", id: sessionOf(agent.id) });
  const stuck = useStuckLines(status);
  const show = () => tab && activateTab(tab);
  const note = reminderNote(status);
  const place = useHive((s) => placeOf(s, agent.id));
  const row = useRef<HTMLDivElement>(null);
  // F8 picks an agent that may be out of view.
  useEffect(() => {
    if (picked) row.current?.scrollIntoView({ block: "nearest" });
  }, [picked]);
  return (
    <li>
      <div
        ref={row}
        className="tree-row agent"
        title={
          [agent.cwd, account, noted, runsWith(usage), stuck, cache?.title, reminderLine(status)]
            .filter(Boolean)
            .join("\n") || undefined
        }
        data-selected={shown}
        {...drag}
      >
        <button
          type="button"
          className="row-main"
          aria-current={shown}
          aria-haspopup="menu"
          onClick={show}
          onContextMenu={(e) => openAgentMenu({ agent: agent.id, ...menuAt(e) })}
          onKeyDown={(e) => {
            // Alt+↑/↓ moves the agent among its worktree's, as dragging does (8.2).
            const step = { ArrowUp: -1, ArrowDown: 1 }[e.key] as -1 | 1 | undefined;
            if (!e.altKey || !step) return;
            e.preventDefault();
            const button = e.currentTarget;
            stepAgent(agent.id, step);
            // Reordering may move this row's element, which loses the focus.
            setTimeout(() => button.focus());
          }}
        >
          <StateLines
            state={status?.state ?? "idle"}
            doing={status}
            usage={usage}
            cache={cache?.text}
            title={
              <>
                {place !== null && <PlaceNumber place={place} />}
                {name}
              </>
            }
            quiet={muted(status)}
            note={note}
            calls={calls}
          />
          {badge && (
            <span className="tab-badge label-badge" title="Set with hive badge">
              {badge}
            </span>
          )}
          <TerminalPresence id={shared} />
        </button>
      </div>
      {status && (status.subagents.length > 0 || !!status.background?.length) && (
        <ul>
          {status.subagents.map((sub) => (
            <SubagentLine key={sub.id} sub={sub} />
          ))}
          {status.background?.map((command) => (
            <BackgroundLine key={command.id} command={command} subagents={status.subagents} />
          ))}
        </ul>
      )}
    </li>
  );
}

/**
 * A live subagent (9.35): one quiet line under its agent with its state's cell, its teammate
 * name or else its type, what it is doing and the time in its state. Nothing to click, select or focus. Its own worktree has
 * no row (the service's `subagent_worktrees`); its path is in the line's tooltip, with the model
 * and the effort it runs with (36.18).
 */
function SubagentLine({ sub }: { sub: Subagent }) {
  const time = useElapsed(sub.since_ms);
  return (
    <li
      className="subagent-line"
      title={[sub.worktree, runsWith(sub)].filter(Boolean).join("\n") || undefined}
    >
      <StateCell state={sub.state} />
      <span className="subagent-type">{sub.teammate_name ?? sub.agent_type ?? "subagent"}</span>
      {sub.activity && <span className="subagent-activity">{sub.activity}</span>}
      {sub.stuck && <StuckSign stuck={sub.stuck} />}
      <span className="subagent-time">{time}</span>
    </li>
  );
}

/**
 * One of the agent's background commands (28.8): a quiet line after its subagents with a terminal
 * icon, the subagent that started it (its teammate name or type, "subagent" once it left), the
 * command's description (else its command line, else its kind) and how long it has run; the full
 * command line is its tooltip. Ended, it stays 10 s (the service's) with its result, red when the
 * service says it failed, struck only when it was stopped (a finished command is no cancelled one,
 * 34.1). Nothing to click: Hive only observes, the user stops it in Claude Code.
 */
function BackgroundLine({
  command,
  subagents,
}: {
  command: BackgroundCommand;
  subagents: Subagent[];
}) {
  const time = useElapsed(command.since_ms);
  const sub = subagents.find((s) => s.id === command.by);
  const by = command.by && (sub?.teammate_name ?? sub?.agent_type ?? "subagent");
  const kind = command.kind === "monitor" ? "Monitor" : "Background command";
  const ended = command.ended;
  return (
    <li
      className="subagent-line background-line"
      title={command.command || undefined}
      data-ended={ended?.status}
      data-failed={ended?.alert === "failed" || undefined}
    >
      <TerminalWindowIcon className="background-icon" size={12} aria-hidden="true" />
      {by && <span className="subagent-type">{by}</span>}
      <span className="subagent-activity">{command.description || command.command || kind}</span>
      <span className="subagent-time">{ended ? endedText(ended) : time}</span>
    </li>
  );
}

/**
 * A background command's result on its line: "done" (a known success), "stopped", "ended" (no
 * result known), "failed" or "exit 3".
 */
function endedText(ended: NonNullable<BackgroundCommand["ended"]>): string {
  if (ended.alert === "failed") return ended.exit ? `exit ${ended.exit}` : "failed";
  return { completed: "done", failed: "failed", stopped: "stopped", unknown: "ended" }[
    ended.status
  ];
}

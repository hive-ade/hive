import {
  AtIcon,
  BellIcon,
  BellRingingIcon,
  ClockCounterClockwiseIcon,
  GaugeIcon,
  GitMergeIcon,
  GitPullRequestIcon,
} from "@phosphor-icons/react";
import { type ReactNode, useEffect, useId, useMemo, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { awayLines, awayText, pullKey } from "../away";
import { useShortcut } from "../keymap";
import { goToMention, mentionText, spaceName } from "../notify";
import type { Agent, AgentStatus, Stop } from "../protocol";
import { goToAgent } from "../shortcuts";
import { stopRows, stopText, useHeldOrder } from "../stops";
import {
  type AgentAlert,
  type Alerted,
  activateTab,
  everyHost,
  everyMention,
  findWorktree,
  hostView,
  markInboxRead,
  openAgentMenu,
  openModal,
  pendingAgents,
  type RemoveOffer,
  showHost,
  unreadMentions,
  unseenPending,
  useHive,
  waitingSince,
} from "../store";
import { transport } from "../transport";
import { isMac, titleBarDoubleClick, watchFullscreen, windowAction } from "../window";
import { ICON, MaximizeIcon, MinimizeIcon, TerminalIcon, WindowCloseIcon } from "./icons";
import { LayoutSlot } from "./LayoutSlot";
import { TitlePresence } from "./Presence";
import { menuAt, useElapsed } from "./Sidebar";
import { STATE_LABEL, StateCell, useArrival } from "./StateCell";
import { StopGroup } from "./StopGroup";
import { UpdateSlot } from "./UpdateSlot";
import { ContextMenu } from "./WorktreeMenu";

// On Windows the window has no native decorations; this bar drags it and holds the window
// buttons. On macOS it lies under the native traffic lights (`tauri.macos.conf.json`, centred
// in the bar), which replace the buttons and get room on the left, except in full screen,
// where they are hidden. Its whole empty part drags the window (Tauri's drag region: the bar
// itself and anything inside the brand); its buttons do not.
// ponytail: no "project / worktree" breadcrumb yet; it shows the active tab once tabs exist (1.7).
export function TitleBar() {
  const mac = isMac();
  const [fullscreen, setFullscreen] = useState(false);
  useEffect(() => watchFullscreen(setFullscreen), []);
  const [bar, setBar] = useState<HTMLElement | null>(null);
  useEffect(() => {
    if (!mac || !bar) return;
    bar.addEventListener("mouseup", doubleClick);
    return () => bar.removeEventListener("mouseup", doubleClick);
  }, [mac, bar]);
  return (
    <header
      ref={setBar}
      className="titlebar"
      data-mac={mac || undefined}
      data-fullscreen={fullscreen || undefined}
      data-tauri-drag-region
    >
      <div className="titlebar-brand" data-tauri-drag-region="deep">
        <span>Hive</span>
      </div>
      <LayoutSlot slot="titlebar.left" items={TITLE_ITEMS} />
      <div className="titlebar-space" data-tauri-drag-region />
      <LayoutSlot slot="titlebar.right" items={TITLE_ITEMS} />
      {!mac && <WindowControls />}
    </header>
  );
}

/** The title bar's elements a layout may hide or move (31.2e), by id. */
const TITLE_ITEMS: Record<string, () => ReactNode> = {
  "titlebar.presence": TitlePresence,
  "titlebar.update": UpdateSlot,
  "titlebar.pending": PendingBell,
};

/**
 * macOS: a double click on the empty bar follows the system's setting (`titleBarDoubleClick`)
 * instead of Tauri's drag region, which always zooms on the second mouse-up: that mouse-up is
 * stopped here, before it reaches Tauri's listener on the document.
 */
function doubleClick(e: MouseEvent) {
  const target = e.target as Element;
  if (e.button !== 0 || e.detail !== 2 || target.closest("button, [role='menu']")) return;
  e.stopPropagation();
  void titleBarDoubleClick();
}

function WindowControls() {
  return (
    <div className="window-controls">
      <button type="button" title="Minimize" onClick={() => windowAction("minimize")}>
        <MinimizeIcon />
      </button>
      <button type="button" title="Maximize" onClick={() => windowAction("toggleMaximize")}>
        <MaximizeIcon />
      </button>
      <button type="button" title="Close" className="close" onClick={() => windowAction("close")}>
        <WindowCloseIcon />
      </button>
    </div>
  );
}

/**
 * The bell, with the number of pending agents not seen yet (8.5) and unread mentions (29.17). A
 * click opens the inbox (6.5) and marks every alert read and the pending agents seen, clearing
 * the count; an agent counts again on a new alert. F8 (⇧⌘J on macOS) still goes to the next
 * pending agent. The bell is amber only while an agent waits (33.2 §5.1: amber is an agent that
 * needs you, not a mention); the count arrives, as a call, when a call takes it from none
 * (33.23).
 */
function PendingBell() {
  const agents = useHive(unseenPending);
  const count = agents + useHive(unreadMentions);
  const seq = useHive((s) => s.callSeq);
  const calls = useArrival(count > 0 ? "some" : "none", seq);
  // The bell itself, once rendered: the inbox hangs under it.
  const [bell, setBell] = useState<HTMLButtonElement | null>(null);
  const [open, setOpen] = useState(false);
  const [close] = useState(() => () => setOpen(false));
  const label = count === 0 ? "Notifications" : `${count} pending: notifications`;
  const next = useShortcut("next-pending");
  const toggle = () => {
    if (!open) {
      markInboxRead();
      readMentions();
    }
    setOpen(!open);
  };
  return (
    <>
      <button
        ref={setBell}
        type="button"
        className="pending-bell"
        data-pending={count > 0}
        data-waiting={agents > 0 || undefined}
        title={next ? `${label} (${next}: next pending)` : label}
        aria-label={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={toggle}
      >
        <BellIcon size={16} weight={count > 0 ? "fill" : "regular"} aria-hidden="true" />
        {count > 0 && (
          <span key={calls} className="pending-count" data-arrive={calls > 0 || undefined}>
            {count}
          </span>
        )}
      </button>
      {open && bell && <Inbox bell={bell} onClose={close} />}
    </>
  );
}

/** Opening the inbox reads every mention of the user (29.17): each host's service is told. */
function readMentions(): void {
  for (const { host, mention } of everyMention(useHive.getState())) {
    if (!mention.read) void transport.readMention(mention.id, host);
  }
}

/**
 * The bell's dropdown, a menu (arrows move, Enter goes to the agent, Esc closes it): the pending
 * agents first, each with what it asks (36.10; read here, answered in its terminal; → or a right
 * click: that agent's menu, 36.9), then the mentions of the user
 * (29.17), then the summary of the last absence (36.13), then the alerts raised, the newest first.
 * Agents that stopped together are one row, among the pending and among the alerts, which opens to
 * their own (36.11).
 */
function Inbox({ bell, onClose }: { bell: HTMLButtonElement; onClose: () => void }) {
  const pending = useHive(useShallow(pendingAgents));
  const inbox = useHive((s) => s.inbox);
  // Turned off, the summary shown goes too.
  const away = useHive((s) => (s.settings.notifications.away_minutes > 0 ? s.away : null));
  const byHost = useHive((s) => s.mentions);
  const mentions = useMemo(() => everyMention({ mentions: byHost }), [byHost]);
  // Every host's (26.18): their keys never clash (`agentKey`).
  const agents = useHive(useShallow((s) => everyHost(s).agents));
  const tabs = useHive((s) => s.tabs);
  const states = useHive(useShallow((s) => everyHost(s).agentStates));
  const titles = useHive(useShallow((s) => everyHost(s).agentTitles));
  // Each item names its agent's space when there are several (6.14).
  const spaces = useHive(useShallow((s) => pending.map((a) => spaceName(s, a.id))));
  // While the list is open its rows keep their places (36.11), whatever the order becomes.
  const order = useHeldOrder(pending.map((a) => ({ id: a.id, stop: states[a.id]?.stop })));
  const rows = order.flatMap((id) => pending.find((a) => a.id === id) ?? []);
  // Placed once: a new position would move the focus back to the first item on every tick.
  const [at] = useState(() => {
    const box = bell.getBoundingClientRect();
    return { x: box.right, y: box.bottom + 4 };
  });
  const go = (agent: Agent | undefined) => () => {
    onClose();
    if (agent) goToAgent(agent);
  };
  // Keep it pending or be reminded of it (36.9): the agent's own menu takes the list's place, and
  // gives the focus back to the bell.
  const actions = (agent: Agent, at: { x: number; y: number }) => {
    onClose();
    openAgentMenu({ agent: agent.id, ...at });
  };
  // On a shared Hive (29.16): alerted for every shared agent, or only for my agents.
  const shared = useHive((s) =>
    Object.values(s.links).some((link) => link.state === "connected" && link.shared),
  );
  const every = useHive((s) => s.alertEvery);
  const next = useShortcut("next-pending");
  const back = useShortcut("go-back");
  // A row that comes while the list is open comes with its call: its cell arrives (33.23).
  const calls = useHive((s) => s.agentCalls);
  const [opened] = useState(() => useHive.getState().callSeq);
  // Not items, so read with the menu: what is pending and the key, or that there is nothing.
  const id = useId();
  // `item`: its row's own name in the list, which may have the agent twice (36.13).
  const pendingRow = (a: Agent, item = a.id) => {
    const status = states[a.id];
    const call = calls[a.id] ?? 0;
    return (
      <PendingRow
        key={a.id}
        item={item}
        title={titles[a.id] ?? "Claude"}
        space={spaces[pending.indexOf(a)]}
        status={status}
        cell={<StateCell key={call} state={status?.state ?? "idle"} arrive={call > opened} />}
        onGo={go(a)}
        onActions={(at) => actions(a, at)}
      />
    );
  };
  const agentItem = (
    item: (AgentAlert | Alerted<{ agent: null; state: null }>) & { id?: number },
  ) => {
    // A usage alert (17.23) is about no agent: choosing it only closes the inbox.
    const usage = item.agent === null;
    const agent = usage ? undefined : agents[item.agent];
    return (
      <button
        key={item.id ?? item.agent}
        type="button"
        role="menuitem"
        disabled={!(agent || usage)}
        title={agent || usage ? undefined : "This agent has ended"}
        onClick={go(agent)}
      >
        {item.state === null ? (
          <GaugeIcon
            className="usage-alert-icon"
            size={14}
            weight="bold"
            role="img"
            aria-label="Usage"
          />
        ) : (
          <StateCell state={item.state} />
        )}
        <span className="label">{item.text}</span>
        <span className="inbox-meta">
          {item.space && `${item.space} · `}
          <Ago at={item.at} />
        </span>
      </button>
    );
  };
  /** Past alerts of agents that stopped together (36.11), as one row. */
  const stoppedRow = (row: { key: string; agents: number; stop: Stop; items: Alerted[] }) => (
    <StopGroup
      key={row.key}
      text={stopText(row.agents, row.stop)}
      icon={<StateCell state="error" />}
      time={
        <span className="inbox-meta">
          <Ago at={row.items[0]?.at ?? 0} />
        </span>
      }
    >
      {row.items.map((item) => ("agent" in item ? agentItem(item) : null))}
    </StopGroup>
  );
  // While the user was away (36.13): each line as the list has it elsewhere, the ones that wait
  // read live. One that says nothing any more is not shown.
  const lines = away && awayLines(away, pending);
  const summary = lines ? awayText(lines) : "";
  const awayRows = away && lines && summary && (
    <StopGroup
      key={away.at}
      text="While you were away"
      note={summary}
      icon={<ClockCounterClockwiseIcon {...ICON} />}
      time={
        <span className="inbox-meta">
          <Ago at={away.at} />
        </span>
      }
    >
      {lines.waiting.flatMap((id) =>
        rows.filter((a) => a.id === id).map((a) => pendingRow(a, `away ${id}`)),
      )}
      {stopRows(lines.failed, stopOf).map((row) =>
        "key" in row ? stoppedRow(row) : agentItem(row.item),
      )}
      {lines.finished.map((item) => agentItem(item))}
      {lines.pulls.map((item) => (
        <OfferItem key={pullKey(item)} item={item} onClose={onClose} />
      ))}
    </StopGroup>
  );
  const empty = pending.length + mentions.length + inbox.length === 0 && !awayRows;
  return (
    <ContextMenu
      at={at}
      label="Notifications"
      onClose={onClose}
      anchor={bell}
      className="inbox"
      describedBy={empty ? `${id}-head ${id}-note` : `${id}-head`}
    >
      {/* What is pending now, the key that goes to the next one (33.2 §5.3), and the one back to
          where the user was (36.14). */}
      <div className="inbox-head" id={`${id}-head`}>
        <span>{pending.length > 0 ? `${pending.length} pending` : "Nothing pending"}</span>
        <span className="inbox-keys">
          {next && (
            <span className="inbox-next">
              next pending <kbd>{next}</kbd>
            </span>
          )}{" "}
          {back && (
            <span className="inbox-next">
              go back <kbd>{back}</kbd>
            </span>
          )}
        </span>
      </div>
      {stopRows(rows, (a) => {
        const stop = states[a.id]?.stop;
        return stop ? { agent: a.id, stop } : null;
      }).map((row) => {
        if ("item" in row) return pendingRow(row.item);
        const status = row.items.map((a) => states[a.id]);
        const since = Math.min(
          ...status.map((s) => (s ? waitingSince(s) : Number.POSITIVE_INFINITY)),
        );
        // One told to wait for you since (36.11) is still stopped: the group is as its worst.
        const failed = status.some((s) => s?.state === "error");
        return (
          <StopGroup
            key={row.key}
            text={stopText(row.agents, row.stop)}
            icon={<StateCell state={failed ? "error" : "waiting_you"} />}
            time={<Since at={since} />}
          >
            {row.items.map((a) => pendingRow(a))}
          </StopGroup>
        );
      })}
      {pending.length > 0 && mentions.length > 0 && <hr />}
      {mentions.map(({ host, mention: m }) => (
        <button
          key={`${host ?? ""}\n${m.id}`}
          type="button"
          role="menuitem"
          data-unread={!m.read || undefined}
          onClick={() => {
            onClose();
            goToMention(host, m.worktree, m.file, m.line);
          }}
        >
          <AtIcon className="inbox-mention" size={14} weight="bold" aria-hidden="true" />
          <span className={m.read ? "label" : "label mention-unread"}>{mentionText(m)}</span>
          <span className="inbox-meta">
            {host && `${host} · `}
            <Ago at={m.ms} />
          </span>
        </button>
      ))}
      {pending.length + mentions.length > 0 && (awayRows || inbox.length > 0) && <hr />}
      {awayRows}
      {stopRows(inbox, stopOf).map((row) => {
        if ("key" in row) return stoppedRow(row);
        const { item } = row;
        if ("ruled" in item) return <RuledItem key={item.id} item={item} onGo={go} />;
        if ("offer" in item) return <OfferItem key={item.id} item={item} onClose={onClose} />;
        if ("summary" in item) {
          return (
            <button
              key={item.id}
              type="button"
              role="menuitem"
              onClick={() => {
                onClose();
                showHost(item.host ?? null);
              }}
            >
              <StateCell state="waiting_you" />
              <span className="label">{item.text}</span>
              <span className="inbox-meta">
                <Ago at={item.at} />
              </span>
            </button>
          );
        }
        if ("terminal" in item) {
          const tab = tabs.find((t) => t.id === item.terminal);
          return (
            <button
              key={item.id}
              type="button"
              role="menuitem"
              disabled={!tab}
              title={tab ? undefined : "This terminal is closed"}
              onClick={() => {
                onClose();
                if (tab) activateTab(tab);
              }}
            >
              <span className="inbox-terminal" data-failed={item.failed || undefined}>
                <TerminalIcon />
              </span>
              <span className="label">{item.text}</span>
              <span className="inbox-meta">
                <Ago at={item.at} />
              </span>
            </button>
          );
        }
        return agentItem(item);
      })}
      {empty && (
        <p className="menu-note" id={`${id}-note`}>
          No notifications
        </p>
      )}
      {shared && (
        <>
          <hr />
          <button
            type="button"
            role="menuitemcheckbox"
            aria-checked={every}
            title="Off: only the agents of the terminals you drive, and of the person you follow"
            onClick={() => useHive.setState({ alertEvery: !every })}
          >
            <span className="label">Alert me for every shared agent</span>
            {/* Said in words, so it reads as a choice when off too. */}
            <span className="inbox-meta" aria-hidden="true">
              {every ? "on" : "off"}
            </span>
          </button>
        </>
      )}
    </ContextMenu>
  );
}

/**
 * A pending agent in the bell: its name, how long it has waited and what it asks (36.10). Choosing
 * it goes to the agent (`onGo`); → or a right click opens its menu at a place (`onActions`, 36.9).
 */
function PendingRow(props: {
  item: string;
  title: string;
  space: string | undefined;
  status: AgentStatus | undefined;
  cell: ReactNode;
  onGo: () => void;
  onActions: (at: { x: number; y: number }) => void;
}) {
  const { status, onActions } = props;
  return (
    <button
      type="button"
      role="menuitem"
      className="inbox-pending"
      data-item={props.item}
      aria-haspopup="menu"
      aria-keyshortcuts="ArrowRight"
      onClick={props.onGo}
      onContextMenu={(e) => onActions(menuAt(e))}
      onKeyDown={(e) => {
        if (e.key !== "ArrowRight") return;
        e.preventDefault();
        const row = e.currentTarget.getBoundingClientRect();
        onActions({ x: row.left + 24, y: row.bottom });
      }}
    >
      {props.cell}
      <span className="inbox-lines">
        <span className="inbox-line">
          <span className="label">{props.title}</span>
          <span className="inbox-meta">
            {[props.space, STATE_LABEL[status?.state ?? "idle"]].filter(Boolean).join(" · ")}
          </span>
          {status && <Since at={waitingSince(status)} />}
        </span>
        {/* The tooltip is the line's, not the row's: a screen reader reads it once. */}
        {status?.asks && (
          <span className="inbox-asks" title={status.asks}>
            {status.asks}
          </span>
        )}
      </span>
    </button>
  );
}

/** An agent that met one of the user's own rules (37.9): choosing it goes there while it runs. */
function RuledItem({
  item,
  onGo,
}: {
  item: Alerted<{ ruled: string }>;
  onGo: (agent: Agent | undefined) => () => void;
}) {
  const agent = useHive((s) => everyHost(s).agents[item.ruled]);
  return (
    <button
      type="button"
      role="menuitem"
      disabled={!agent}
      title={agent ? undefined : "This agent has ended"}
      onClick={onGo(agent)}
    >
      <BellRingingIcon className="inbox-ruled" {...ICON} weight="bold" />
      <span className="label">{item.text}</span>
      <span className="inbox-meta">
        {item.space && `${item.space} · `}
        <Ago at={item.at} />
      </span>
    </button>
  );
}

/** The stop an alert is of (36.11), if it is an agent's that stopped with others. */
const stopOf = (item: Alerted) =>
  "agent" in item && item.agent !== null && item.stop
    ? { agent: item.agent, stop: item.stop }
    : null;

/** How long ago an inbox item came: only this text renders on a tick, not the whole inbox. */
function Ago({ at }: { at: number }) {
  return <>{`${useElapsed(at)} ago`}</>;
}

/** How long a pending agent has waited, as its row in the tree says it. */
function Since({ at }: { at: number }) {
  return <span className="inbox-since">{useElapsed(at)}</span>;
}

/**
 * An offer to remove a worktree whose pull request merged or closed (17.27): a click opens the
 * usual remove dialog (its archive script and health as from the worktree's menu); nothing is
 * removed until the user confirms there. Disabled once the worktree is gone.
 */
function OfferItem({
  item,
  onClose,
}: {
  item: Alerted<{ offer: RemoveOffer }>;
  onClose: () => void;
}) {
  const { worktree, title, state } = item.offer;
  // Its host's worktree (26.18), shown there.
  const host = item.host ?? null;
  const there = useHive((s) => findWorktree(hostView(s, host).projects, worktree) !== undefined);
  const Icon = state === "merged" ? GitMergeIcon : GitPullRequestIcon;
  return (
    <button
      type="button"
      role="menuitem"
      disabled={!there}
      title={there ? `${title}\nRemove the worktree…` : "This worktree is gone"}
      onClick={() => {
        onClose();
        showHost(host);
        openModal("remove-worktree", null, worktree);
      }}
    >
      <Icon {...ICON} />
      <span className="label">{item.text}</span>
      <span className="inbox-meta">
        {item.space && `${item.space} · `}
        <Ago at={item.at} />
      </span>
    </button>
  );
}

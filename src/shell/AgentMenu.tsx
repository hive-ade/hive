import { BellRingingIcon, BellSlashIcon, ClockIcon } from "@phosphor-icons/react";
import type { AgentMark } from "../protocol";
import { markAgent, REMIND_CHOICES, reminderTime, rests } from "../remind";
import { everyHost, openAgentMenu, useHive } from "../store";
import { ICON } from "./icons";
import { ContextMenu } from "./WorktreeMenu";

const closeMenu = () => openAgentMenu(null);

/**
 * What a menu offers for an agent that waits (36.9): keep it pending or stop, be reminded of it,
 * or cancel its reminder. Nothing while it works; `divided` puts a line after them, for a menu
 * with more. The service does each (#37).
 */
export function RemindItems(props: { agent: string; onClose: () => void; divided?: boolean }) {
  const { agent, onClose } = props;
  const status = useHive((s) => everyHost(s).agentStates[agent]);
  if (!rests(status)) return null;
  const item = (mark: () => AgentMark) => () => {
    onClose();
    markAgent(agent, mark());
  };
  const { kept, remind_at } = status;
  return (
    <>
      <button
        type="button"
        role="menuitem"
        title={kept ? undefined : "It counts as pending, seen or not, until its state changes"}
        onClick={item(() => ({ kind: kept ? "clear" : "keep" }))}
      >
        {kept ? <BellSlashIcon {...ICON} /> : <BellRingingIcon {...ICON} />}
        {kept ? "Stop keeping pending" : "Keep pending"}
      </button>
      {REMIND_CHOICES.map(({ label, at }) => (
        <button
          key={label}
          type="button"
          role="menuitem"
          title={`Not pending until then: ${reminderTime(at(new Date()))}`}
          onClick={item(() => ({ kind: "remind", at_ms: at(new Date()) }))}
        >
          <ClockIcon {...ICON} />
          {label}
        </button>
      ))}
      {remind_at !== undefined && (
        <button type="button" role="menuitem" onClick={item(() => ({ kind: "clear" }))}>
          <BellSlashIcon {...ICON} />
          Cancel reminder
          <span className="menu-item-note">{reminderTime(remind_at)}</span>
        </button>
      )}
      {props.divided && <hr />}
    </>
  );
}

/** An agent's menu (36.9): a right click on its row in the tree, or its row in the bell's list. */
export function AgentMenu() {
  const menu = useHive((s) => s.agentMenu);
  const runs = useHive((s) => !!menu && !!everyHost(s).agents[menu.agent]);
  const name = useHive((s) => (menu && everyHost(s).agentTitles[menu.agent]) || "Claude");
  const waits = useHive((s) => !!menu && rests(everyHost(s).agentStates[menu.agent]));
  if (!menu || !runs) return null;
  return (
    <ContextMenu
      at={menu}
      label={`Agent ${name}`}
      onClose={closeMenu}
      describedBy={waits ? undefined : "agent-menu-note"}
    >
      <RemindItems agent={menu.agent} onClose={closeMenu} />
      {!waits && (
        <p className="menu-note" id="agent-menu-note">
          Not waiting for you: nothing to be reminded of
        </p>
      )}
    </ContextMenu>
  );
}

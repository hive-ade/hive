import { agentIn, placeOf, putInPlace } from "../agentPlaces";
import { agentHost } from "../hosts";
import { useShortcut } from "../keymap";
import { PLACE_NUMBERS } from "../persist";
import type { AgentMark } from "../protocol";
import { markAgent, REMIND_CHOICES, reminderTime, rests } from "../remind";
import { openResources } from "../resources";
import { everyHost, mayOwn, openAgentMenu, openTimeline, useHive } from "../store";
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
          {label}
        </button>
      ))}
      {remind_at !== undefined && (
        <button type="button" role="menuitem" onClick={item(() => ({ kind: "clear" }))}>
          Cancel reminder
          <span className="menu-item-note">{reminderTime(remind_at)}</span>
        </button>
      )}
      {props.divided && <hr />}
    </>
  );
}

/** One numbered place in the menu: checked while the agent is in it, naming another one there. */
function PlaceItem(props: { agent: string; place: number; onClose: () => void }) {
  const { agent, place, onClose } = props;
  const held = useHive((s) => {
    const there = agentIn(s, place);
    return there && (everyHost(s).agentTitles[there.id] ?? "Claude");
  });
  const mine = useHive((s) => placeOf(s, agent) === place);
  const keys = useShortcut(`put-in-place-${place}`);
  const name = held && !mine ? `Place ${place}, now ${held}` : `Place ${place}`;
  return (
    <button
      type="button"
      role="menuitemcheckbox"
      aria-checked={mine}
      aria-label={name}
      title={keys ? `${name} (${keys})` : name}
      data-held={!!held || undefined}
      onClick={() => {
        onClose();
        putInPlace(agent, place);
      }}
    >
      {place}
    </button>
  );
}

/** The nine numbered places (36.16) on one line; ← and → move along it, as ↑ and ↓ do. */
function PlaceItems({ agent, onClose }: { agent: string; onClose: () => void }) {
  return (
    // biome-ignore lint/a11y/useSemanticElements: a menu's group of items, not a form's fieldset.
    <div
      role="group"
      aria-label="Numbered place"
      className="menu-places"
      onKeyDown={(e) => {
        const step = { ArrowLeft: "previousElementSibling", ArrowRight: "nextElementSibling" }[
          e.key
        ] as "previousElementSibling" | "nextElementSibling" | undefined;
        const to = step && document.activeElement?.[step];
        if (to instanceof HTMLButtonElement) to.focus();
      }}
    >
      <span aria-hidden="true">Place</span>
      {PLACE_NUMBERS.map((n) => (
        <PlaceItem key={n} agent={agent} place={n} onClose={onClose} />
      ))}
    </div>
  );
}

/** An agent's menu (36.9): a right click on its row in the tree, or its row in the bell's list. */
export function AgentMenu() {
  const menu = useHive((s) => s.agentMenu);
  const runs = useHive((s) => !!menu && !!everyHost(s).agents[menu.agent]);
  const name = useHive((s) => (menu && everyHost(s).agentTitles[menu.agent]) || "Claude");
  const state = useHive((s) => (menu && everyHost(s).agentStates[menu.agent]?.state) || "idle");
  const waits = useHive((s) => !!menu && rests(everyHost(s).agentStates[menu.agent]));
  // Only an agent in a tab of this app can be gone to (36.16).
  const places = useHive((s) => {
    const terminal = menu && everyHost(s).agents[menu.agent]?.terminal;
    return s.tabs.some((t) => t.id === terminal);
  });
  // What it did (37.8) and the owner's processes (37.7) are never a teammate's to see.
  const owned = useHive((s) => !!menu && mayOwn({ host: agentHost(menu.agent), links: s.links }));
  if (!menu || !runs) return null;
  return (
    <ContextMenu
      at={menu}
      label={`Agent ${name}`}
      onClose={closeMenu}
      subject={{ name, state }}
      describedBy={waits ? undefined : "agent-menu-note"}
    >
      <RemindItems agent={menu.agent} onClose={closeMenu} />
      {!waits && (
        <p className="menu-note" id="agent-menu-note">
          Not waiting for you: nothing to be reminded of
        </p>
      )}
      {places && (
        <>
          <hr />
          <PlaceItems agent={menu.agent} onClose={closeMenu} />
        </>
      )}
      {owned && (
        <>
          <hr />
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              closeMenu();
              openTimeline(menu.agent);
            }}
          >
            Timeline…
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              closeMenu();
              openResources(agentHost(menu.agent), menu.agent);
            }}
          >
            CPU and memory…
          </button>
        </>
      )}
    </ContextMenu>
  );
}

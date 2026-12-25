import { WarningIcon } from "@phosphor-icons/react";
import { useShallow } from "zustand/react/shallow";
import { actOn, runPluginCommand, statusPlace, viewId, viewKey } from "../pluginViews";
import type { ShownView, TreeNode, ViewNode, ViewRow } from "../protocol";
import { ask, useHive } from "../store";
import { ICON } from "./icons";
import { Markdown } from "./Markdown";
import { PanelHead } from "./panelParts";
import { PluginIcon, stateColor } from "./pluginIcons";

// A plugin's view (31.2h, `docs/spike/plugins.md` §5.4, Q3): its tree as the service checked it,
// drawn with Hive's own elements and tokens, never the plugin's HTML, styles or code. Texts are
// React text; Markdown is the app's renderer without raw HTML and with `https` links only; an
// icon is one of Hive's; a state is a theme colour. A click on a button acts through the service.

/** A row's state colour: a dot, its meaning carried by the row's text. */
function StateDot({ state }: { state: string | null }) {
  if (!state) return null;
  return (
    <span className="plugin-state" aria-hidden="true" style={{ background: stateColor(state) }} />
  );
}

/** A row: its icon, label, detail and badge, and its buttons, named with the row's label. */
function Row({ row, place }: { row: ViewRow; place: ShownView }) {
  return (
    <div className="plugin-row">
      <StateDot state={row.state} />
      <PluginIcon name={row.icon} />
      <span className="plugin-row-label">{row.label}</span>
      {row.detail && <span className="plugin-row-detail">{row.detail}</span>}
      {row.badge && <span className="plugin-badge">{row.badge}</span>}
      {row.actions.length > 0 && (
        <span className="plugin-row-actions">
          {row.actions.map((action) => (
            <button
              key={action.id}
              type="button"
              className="secondary"
              aria-label={`${action.label} ${row.label}`}
              onClick={() => actOn(place, action.id)}
            >
              {action.label}
            </button>
          ))}
        </span>
      )}
    </div>
  );
}

/** Hive's buttons by a plugin button's style. */
const BUTTON_CLASS = {
  normal: "secondary plugin-button",
  primary: "primary plugin-button",
  danger: "primary danger plugin-button",
} as const;

/**
 * A button's click: its action; a danger one only once the user confirms it (the plugin's
 * action may destroy something, and Hive cannot undo it).
 */
function press(place: ShownView, button: Extract<ViewNode, { kind: "button" }>) {
  if (button.style !== "danger") return actOn(place, button.action);
  ask({
    title: `${button.label}?`,
    text: `This runs the plugin's action "${button.label}". Hive cannot undo it.`,
    action: button.label,
    run: () => actOn(place, button.action),
  });
}

/** A node and its children. */
function Node({ node, place }: { node: TreeNode; place: ShownView }) {
  const children = node.children.map((child, i) => (
    // A render is replaced whole: a node's place is its key.
    // biome-ignore lint/suspicious/noArrayIndexKey: nodes have no id of their own
    <Node key={i} node={child} place={place} />
  ));
  switch (node.kind) {
    case "section":
      return (
        <section className="plugin-section" aria-label={node.title}>
          <PanelHead title={node.title} />
          {children}
        </section>
      );
    case "list":
      return (
        <ul className="plugin-view-list">
          {node.children.map((child, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: nodes have no id of their own
            <li key={i} className="plugin-item">
              <Node node={child} place={place} />
            </li>
          ))}
        </ul>
      );
    case "row":
      return <Row row={node} place={place} />;
    case "table":
      return (
        <div className="plugin-table">
          <table>
            <thead>
              <tr>
                {node.columns.map((column, i) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: columns may repeat
                  <th key={i} scope="col">
                    {column}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {node.rows.map((cells, i) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: rows may repeat
                <tr key={i}>
                  {node.columns.map((_, j) => (
                    // biome-ignore lint/suspicious/noArrayIndexKey: a cell is its column
                    <td key={j}>{cells[j] ?? ""}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    case "text":
      return <p className="plugin-text">{node.text}</p>;
    case "markdown":
      return <Markdown text={node.text} plugin />;
    case "button":
      return (
        <button
          type="button"
          className={BUTTON_CLASS[node.style]}
          onClick={() => press(place, node)}
        >
          {node.label}
        </button>
      );
    case "empty":
      return <p className="plugin-empty">{node.message}</p>;
    case "progress":
      return (
        <div className="plugin-progress">
          <span>{node.label}</span>
          {/* Without a value it cannot say how far: the busy sweep, never an empty track (0 %). */}
          <span className="plugin-progress-bar" data-busy={node.value === null || undefined}>
            <progress
              aria-label={node.label}
              max={100}
              {...(node.value === null ? {} : { value: node.value })}
            >
              {node.value === null ? "" : `${node.value}%`}
            </progress>
          </span>
        </div>
      );
  }
}

/**
 * Why a view shows nothing of its own: the plugin's error, a crash, a limit passed; as every
 * failure of the panel shows (35.2: it was a yellow box with an icon).
 */
export function ViewError({ message }: { message: string }) {
  return (
    <p className="panel-error" role="alert">
      {message}
    </p>
  );
}

/**
 * A plugin's view at `place`: why its last action failed (until it renders again), then what the
 * service last sent of it, "Loading…" until the first.
 */
export function PluginView({ place }: { place: ShownView }) {
  const content = useHive((s) => s.pluginViews[viewKey(place)]);
  const failed = useHive((s) => s.pluginActionErrors[viewId(place.plugin, place.view)]);
  return (
    <div className="plugin-view">
      {failed && <ViewError message={failed} />}
      {content === undefined ? (
        <p className="hint" role="status">
          Loading…
        </p>
      ) : content.kind === "error" ? (
        <ViewError message={content.message} />
      ) : content.kind === "tree" ? (
        content.nodes.map((node, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: nodes have no id of their own
          <Node key={i} node={node} place={place} />
        ))
      ) : (
        // A status item's content in a view: the service never sends it so; its text then.
        <p className="plugin-text">{content.item.text}</p>
      )}
    </div>
  );
}

/**
 * A plugin's status item `id` (`<plugin>.<id>`, 31.2h) in the status bar: its state's colour, its
 * icon and text (or its icon alone, named by its tooltip), its tooltip; a button running its command when it has one. Why it shows
 * nothing is a warning mark whose tooltip says it. Nothing until the service rendered it, or
 * once its plugin is not in use.
 */
export function PluginStatusItem({ id }: { id: string }) {
  const place = useHive(useShallow((s) => statusPlace(s, id)));
  // Its last content anywhere while its place renders (a new worktree): no blink.
  const content = useHive((s) =>
    place ? (s.pluginViews[viewKey(place)] ?? s.pluginStatusLast[id]) : undefined,
  );
  if (!place || !content || content.kind === "tree") return null;
  if (content.kind === "error")
    return (
      <span
        className="plugin-status"
        role="img"
        aria-label={content.message}
        title={content.message}
      >
        <WarningIcon {...ICON} />
      </span>
    );
  const { item } = content;
  // The state's colour as a dot, the text in the bar's own colour (a state colour as text may
  // not reach WCAG AA on the bar).
  const inside = (
    <>
      <StateDot state={item.state} />
      <PluginIcon name={item.icon} />
      {item.text && <span className="plugin-status-text">{item.text}</span>}
    </>
  );
  const tip = item.tooltip ?? undefined;
  // Icon only (the service sends one only with a tooltip): its tooltip is its name.
  const name = item.text ? undefined : tip;
  const command = item.command;
  if (command)
    return (
      <button
        type="button"
        className="plugin-status"
        title={tip}
        aria-label={name}
        onClick={() => runPluginCommand(place.plugin, command)}
      >
        {inside}
      </button>
    );
  return name ? (
    <span className="plugin-status" title={tip} role="img" aria-label={name}>
      {inside}
    </span>
  ) : (
    <span className="plugin-status" title={tip}>
      {inside}
    </span>
  );
}

import { type ReactNode, useState } from "react";
import type { AgentState, AgentStatus } from "../protocol";
import { ICON } from "./icons";

/** Row labels for each state (docs/ui-reference.md glossary). */
export const STATE_LABEL: Record<AgentState, string> = {
  waiting_permission: "waiting for permission",
  waiting_plan: "waiting for plan approval",
  waiting_answer: "waiting for your answer",
  error: "error",
  waiting_you: "waiting for you",
  working: "working",
  with_subagents: "running subagents",
  idle: "idle",
  ended: "ended",
};

// The state cell (33.20, `docs/review/design/identity.md` §5.1, approved by the human on
// 2026-12-20 and frozen): the logo's six-sided cell, with mass as the variable — the more ink, the
// more the agent is blocked on you. The drawings are `identity/src/dir/r/10-states.js`'s, on a
// 16-unit grid; the stroke widths, colours and motion are `src/styles.css`'s (`.state-icon`).

/** The cell's six walls, an outline (idle, working, running subagents, waiting for you). */
const WALLS =
  "M7.50,1.94A1.00,1.00 0 0 1 8.50,1.94L13.00,4.54A1.00,1.00 0 0 1 13.50,5.40L13.50,10.60A1.00,1.00 0 0 1 13.00,11.46L8.50,14.06A1.00,1.00 0 0 1 7.50,14.06L3.00,11.46A1.00,1.00 0 0 1 2.50,10.60L2.50,5.40A1.00,1.00 0 0 1 3.00,4.54Z";
/** Working's solid core. */
const CORE =
  "M7.72,5.06A0.55,0.55 0 0 1 8.28,5.06L10.41,6.29A0.55,0.55 0 0 1 10.68,6.77L10.68,9.23A0.55,0.55 0 0 1 10.41,9.71L8.28,10.94A0.55,0.55 0 0 1 7.72,10.94L5.59,9.71A0.55,0.55 0 0 1 5.32,9.23L5.32,6.77A0.55,0.55 0 0 1 5.59,6.29Z";
/** Running subagents' three small cores. */
const CORES = [
  "M7.83,4.00A0.35,0.35 0 0 1 8.18,4.00L9.38,4.70A0.35,0.35 0 0 1 9.56,5.00L9.56,6.40A0.35,0.35 0 0 1 9.38,6.70L8.18,7.40A0.35,0.35 0 0 1 7.83,7.40L6.62,6.70A0.35,0.35 0 0 1 6.44,6.40L6.44,5.00A0.35,0.35 0 0 1 6.62,4.70Z",
  "M9.82,7.45A0.35,0.35 0 0 1 10.17,7.45L11.38,8.15A0.35,0.35 0 0 1 11.55,8.45L11.55,9.85A0.35,0.35 0 0 1 11.38,10.15L10.17,10.85A0.35,0.35 0 0 1 9.82,10.85L8.61,10.15A0.35,0.35 0 0 1 8.43,9.85L8.43,8.45A0.35,0.35 0 0 1 8.61,8.15Z",
  "M5.83,7.45A0.35,0.35 0 0 1 6.18,7.45L7.39,8.15A0.35,0.35 0 0 1 7.57,8.45L7.57,9.85A0.35,0.35 0 0 1 7.39,10.15L6.18,10.85A0.35,0.35 0 0 1 5.83,10.85L4.62,10.15A0.35,0.35 0 0 1 4.45,9.85L4.45,8.45A0.35,0.35 0 0 1 4.62,8.15Z",
];
/** Waiting for you: the cell's lower half, filled. */
const HALF = "M2.50,8.35H13.50V11.18L8.00,14.35L2.50,11.18Z";
/** The solid cell of the three requests (permission, plan, answer), a little larger than WALLS. */
const SOLID =
  "M7.42,1.48A1.15,1.15 0 0 1 8.57,1.48L13.36,4.24A1.15,1.15 0 0 1 13.93,5.24L13.93,10.76A1.15,1.15 0 0 1 13.36,11.76L8.57,14.52A1.15,1.15 0 0 1 7.42,14.52L2.64,11.76A1.15,1.15 0 0 1 2.07,10.76L2.07,5.24A1.15,1.15 0 0 1 2.64,4.24Z";
/** Error: the cell broken in four by a cross. */
const SHARDS = [
  "M7.65,0.95A0.70,0.70 0 0 1 8.35,0.95L10.86,2.40A0.70,0.70 0 0 1 11.01,3.51L8.49,6.02A0.70,0.70 0 0 1 7.51,6.02L4.99,3.51A0.70,0.70 0 0 1 5.14,2.40Z",
  "M6.02,7.51A0.70,0.70 0 0 1 6.02,8.49L2.76,11.75A0.56,0.56 0 0 1 2.09,11.84L2.07,11.83A0.70,0.70 0 0 1 1.72,11.22L1.72,4.78A0.70,0.70 0 0 1 2.07,4.17L2.09,4.16A0.56,0.56 0 0 1 2.76,4.25Z",
  "M13.24,4.25A0.56,0.56 0 0 1 13.91,4.16L13.93,4.17A0.70,0.70 0 0 1 14.28,4.78L14.28,11.22A0.70,0.70 0 0 1 13.93,11.83L13.91,11.84A0.56,0.56 0 0 1 13.24,11.75L9.98,8.49A0.70,0.70 0 0 1 9.98,7.51Z",
  "M11.01,12.49A0.70,0.70 0 0 1 10.86,13.60L8.35,15.05A0.70,0.70 0 0 1 7.65,15.05L5.14,13.60A0.70,0.70 0 0 1 4.99,12.49L7.51,9.98A0.70,0.70 0 0 1 8.49,9.98Z",
];

const walls = (thin?: boolean) => (
  <path className={thin ? "cell-walls cell-thin" : "cell-walls"} d={WALLS} />
);
const solid = <path className="cell-solid" d={SOLID} />;

/** Each state's drawing. */
const DRAWING: Record<AgentState, ReactNode> = {
  idle: walls(true),
  working: (
    <>
      {walls()}
      <path className="cell-core" d={CORE} />
    </>
  ),
  with_subagents: (
    <>
      {walls()}
      {CORES.map((d) => (
        <path key={d} className="cell-core" d={d} />
      ))}
    </>
  ),
  waiting_you: (
    <>
      <path className="cell-fill" d={HALF} />
      {walls()}
    </>
  ),
  waiting_permission: (
    <>
      {solid}
      <rect className="cell-ink" x="4.55" y="6.95" width="6.9" height="2.1" rx=".5" />
    </>
  ),
  waiting_plan: (
    <>
      {solid}
      <rect className="cell-ink" x="4.7" y="5.25" width="6.6" height="1.9" rx=".45" />
      <rect className="cell-ink" x="4.7" y="8.85" width="4.1" height="1.9" rx=".45" />
    </>
  ),
  waiting_answer: (
    <>
      {solid}
      <path className="cell-ink-line" d="M6.05,6.3a1.95,1.95 0 1 1 2.95,1.68c-.68.4-1,.78-1,1.42" />
      <circle className="cell-ink" cx="8" cy="11.75" r="1.05" />
    </>
  ),
  error: (
    <>
      {SHARDS.map((d) => (
        <path key={d} className="cell-shard" d={d} />
      ))}
    </>
  ),
  ended: <path className="cell-dash" d="M4.4,8H11.6" />,
};

/** What a state the app does not know draws and is named: the idle cell, neutral (#37: the
 * service names the states; an unknown one from a newer or broken service shows as nothing). */
const UNKNOWN = { drawing: walls(true), label: "Unknown state" };

/**
 * Whether an agent's cell arrives now (33.23, `docs/review/design/motion.md` §2.5): only for a
 * status that carries the service's `alert` and came after the cell was first drawn — never on a
 * first render, a mount or a reconnect's snapshot (#37: the service decides, never a state name).
 * The cell is keyed on its state, so each alerted change draws a new cell that arrives once.
 */
export function useArrival(status: AgentStatus | null | undefined): boolean {
  const [first] = useState(status);
  return !!status && status !== first && status.alert !== null;
}

/**
 * An agent's state as its cell, named for screen readers. A `muted` one (a waiting for you
 * already seen, 15.6) is drawn in the muted text colour and named so; one that `arrive`s (a call,
 * `useArrival`) grows in once.
 */
export function StateCell({
  state,
  muted,
  arrive,
}: {
  state: AgentState;
  muted?: boolean;
  arrive?: boolean;
}) {
  const known = Object.hasOwn(DRAWING, state);
  const name = known ? STATE_LABEL[state] : UNKNOWN.label;
  const label = muted ? `${name}, seen` : name;
  return (
    <svg
      className="state-icon"
      width={ICON.size}
      height={ICON.size}
      viewBox="0 0 16 16"
      fill="none"
      role="img"
      aria-label={label}
      data-state={known ? state : "unknown"}
      data-muted={muted || undefined}
      data-arrive={arrive || undefined}
    >
      <title>{label}</title>
      {known ? DRAWING[state] : UNKNOWN.drawing}
    </svg>
  );
}

/** The empty screen's legend (33.20, identity.md §5.3): each state's cell, name and meaning, in
 * groups — the four that wait for you, error, at work, idle, ended. */
const LEGEND: [AgentState, string][][] = [
  [
    ["waiting_permission", "asks before it uses a tool"],
    ["waiting_plan", "has a plan for you to approve"],
    ["waiting_answer", "asked you a question"],
    ["waiting_you", "finished its turn"],
  ],
  [["error", "stopped on a failure"]],
  [
    ["working", "in the middle of a turn"],
    ["with_subagents", "its subagents are at work"],
  ],
  [["idle", "session open, nothing asked yet"]],
  [["ended", "session closed"]],
];

/** The nine states, each with its cell, its name and what it means. */
export function StateLegend() {
  return (
    <section className="state-legend" aria-labelledby="state-legend-title">
      <h3 id="state-legend-title">Agent states</h3>
      {LEGEND.map((group) => (
        <ul key={group[0]?.[0]}>
          {group.map(([state, meaning]) => (
            <li key={state} className="state-legend-row">
              <span className="state-legend-cell" aria-hidden="true">
                <StateCell state={state} />
              </span>
              <span className="state-legend-name">{STATE_LABEL[state]}</span>
              <span className="state-legend-meaning">{meaning}</span>
            </li>
          ))}
        </ul>
      ))}
    </section>
  );
}

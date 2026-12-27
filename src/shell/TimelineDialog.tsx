import {
  type CSSProperties,
  type KeyboardEvent,
  type PointerEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import { agentHost, sessionOf } from "../hosts";
import type { Bar, BarState, Lane, Timeline, TurnLanes } from "../protocol";
import { type TimelineView, useHive } from "../store";
import {
  barAt,
  barLasted,
  barName,
  barTime,
  FIRST,
  grown,
  grows,
  HOW,
  how,
  known,
  laneName,
  lasted,
  MIN_AXIS,
  marks,
  moved,
  type Place,
  rows,
  TURN,
  turnLabel,
  waits,
} from "../timeline";
import { transport } from "../transport";
import { Dialog } from "../ui/Dialog";
import { Segments } from "../ui/Segments";
import { Select } from "../ui/Select";
import { useClock } from "./Sidebar";

/** Numbers for the style sheet to place by: it does the arithmetic, so what grows moves alone. */
const at = (of: Record<string, number>) => of as CSSProperties;

/** A turn, `now` ms into it, on an axis of `length` ms; it began at `from`, on the user's clock. */
type Shown = { of: TurnLanes; from: number; now: number; length: number; since: number };

const Track = ({ lane }: { lane: Lane }) => (
  <span className="timeline-track" data-waits={waits(lane.kind) || undefined}>
    {lane.bars.map((bar, i) => (
      <i
        // biome-ignore lint/suspicious/noArrayIndexKey: a lane only grows at its end.
        key={i}
        data-how={bar.how}
        style={at(
          bar.end === null
            ? { "--bar-start": bar.start }
            : { "--bar-start": bar.start, "--bar-end": bar.end },
        )}
      />
    ))}
  </span>
);

/** What `bar` is, in one line: the chart's, for the pointer and the keyboard alike. */
const told = (lane: Lane, bar: Bar, { from, now }: Shown) =>
  [barName(lane, bar), barTime(bar, from), barLasted(bar, now), how(lane, bar)].join(" · ");

/**
 * The lanes on their axis. The keyboard has one stop in it, a slider over the plot that goes from
 * bar to bar; the pointer takes the nearest one, so a call of a millisecond is within reach.
 */
function Chart(shown: Shown) {
  const { of, now, length, since } = shown;
  const { lanes } = of;
  const list = useRef<HTMLUListElement>(null);
  /** Where the keyboard is, or was, and the pointer: of this turn only. */
  const [keyed, setKeyed] = useState<{ n: number; place: Place } | null>(null);
  const [pointed, setPointed] = useState<{ n: number; place: Place } | null>(null);
  const place = [pointed, keyed].find((one) => one?.n === of.n)?.place;
  const lane = place && lanes[place.lane];
  const bar = place && lane?.bars[place.bar];
  const line = lane && bar ? told(lane, bar, shown) : null;

  const go = (place: Place) => {
    setPointed(null);
    setKeyed({ n: of.n, place });
    list.current?.children[place.lane]?.scrollIntoView({ block: "nearest" });
  };
  const under = (e: PointerEvent<HTMLElement>): Place | undefined => {
    const box = e.currentTarget.getBoundingClientRect();
    const lane = Math.floor(((e.clientY - box.top) / box.height) * lanes.length);
    const ms = length / box.width;
    // Within the reach of a finger's width of it.
    const bar = lanes[lane] && barAt(lanes[lane], (e.clientX - box.left) * ms, now, REACH_PX * ms);
    return bar === undefined ? undefined : { lane, bar };
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const to = moved(lanes, keyed?.n === of.n ? keyed.place : FIRST, e.key);
    if (!to) return;
    e.preventDefault();
    go(to);
  };

  return (
    <>
      <div className="timeline-scroll" style={at({ "--axis": length, "--now": now })}>
        <div className="timeline-axis" aria-hidden="true">
          <span className="timeline-marks">
            {marks(length).map((ms) => (
              <i key={ms} style={at({ "--bar-start": ms })}>
                {ms < length * 0.92 && (ms === 0 ? "0" : lasted(ms))}
              </i>
            ))}
          </span>
          <span>Time</span>
          <span>Calls</span>
        </div>
        <div className="timeline-plot">
          <ul ref={list} aria-label="Totals">
            {lanes.map((lane, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: lanes only come after the others.
              <li key={i}>
                <span className="timeline-name" title={laneName(lane)}>
                  {laneName(lane)}
                  {lane.kind === "subagent" && lane.name && <small> subagent</small>}
                </span>
                <Track lane={lane} />
                <span>{known(lane) ? lasted(grown(lane.total, since)) : "—"}</span>
                <span>
                  {lane.calls > 0 && lane.calls}
                  {lane.calls > 0 && <span className="sr-only"> calls</span>}
                </span>
              </li>
            ))}
          </ul>
          <div
            role="slider"
            tabIndex={0}
            className="timeline-reach"
            aria-label="What the turn was made of"
            aria-valuemin={1}
            aria-valuemax={Math.max(1, lane?.bars.length ?? 1)}
            aria-valuenow={(place?.bar ?? 0) + 1}
            aria-valuetext={line ?? "Nothing"}
            onFocus={() =>
              setKeyed((last) => (last?.n === of.n ? last : { n: of.n, place: FIRST }))
            }
            onKeyDown={onKeyDown}
            onPointerMove={(e) => {
              const place = under(e);
              setPointed(place ? { n: of.n, place } : null);
            }}
            onPointerLeave={() => setPointed(null)}
            onPointerDown={(e) => {
              const place = under(e);
              if (place) setKeyed({ n: of.n, place });
            }}
          >
            {bar && (
              <i
                className="timeline-cursor"
                style={at({
                  "--lane": place.lane,
                  "--bar-start": bar.start,
                  "--bar-end": bar.end ?? now,
                })}
              />
            )}
          </div>
        </div>
        {lanes.length === 0 && <p className="field-help">No tool, no subagent, no question.</p>}
      </div>
      <p className="timeline-line" title={line ?? undefined}>
        {line ?? <span>Point at a bar, or use the arrow keys, for its exact times</span>}
      </p>
      <Legend lanes={lanes} />
    </>
  );
}

/** How far from a bar the pointer still takes it. */
const REACH_PX = 8;

/** What the bars' looks mean, of those the turn has. */
function Legend({ lanes }: { lanes: Lane[] }) {
  const all = (waiting: boolean) =>
    lanes.filter((lane) => waits(lane.kind) === waiting).flatMap((lane) => lane.bars);
  const has = new Set(all(false).map((bar) => bar.how));
  const kinds = (Object.keys(HOW) as BarState[]).filter((how) => has.has(how));
  const asked = all(true).length > 0;
  if (kinds.length + (asked ? 1 : 0) < 2) return null;
  return (
    <ul className="timeline-legend" aria-label="What the bars mean">
      {kinds.map((how) => (
        <li key={how}>
          <span className="timeline-track">
            <i data-how={how} />
          </span>
          {LEGEND[how]}
        </li>
      ))}
      {asked && (
        <li>
          <span className="timeline-track" data-waits>
            <i data-how="ok" />
          </span>
          waiting for you
        </li>
      )}
    </ul>
  );
}
const LEGEND: Record<BarState, string> = {
  ...HOW,
  asking: "asked, not known to run yet",
  unfinished: "end not reported, in no total",
};

/** The picture as a table: every bar by its start. */
function Rows({ of, from, now }: Shown) {
  return (
    // biome-ignore lint/a11y/noNoninteractiveTabindex: the keyboard scrolls it.
    <section className="timeline-scroll" aria-label="Turn" tabIndex={0}>
      <table className="timeline-table" aria-label="What the turn was made of">
        <thead>
          <tr>
            <th scope="col">When</th>
            <th scope="col">What</th>
            <th scope="col">Lasted</th>
            <th scope="col">How it went</th>
          </tr>
        </thead>
        <tbody>
          {rows(of.lanes).map(({ lane, bar, key }) => (
            <tr key={key}>
              <td>{barTime(bar, from)}</td>
              <th scope="row" title={barName(lane, bar)}>
                {barName(lane, bar)}
              </th>
              <td>{barLasted(bar, now)}</td>
              <td>{how(lane, bar)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}

type Look = "chart" | "table";
const LOOKS: { value: Look; label: string }[] = [
  { value: "chart", label: "Chart" },
  { value: "table", label: "Table" },
];

/** The turns to choose from, and the one shown. */
function Turns({ view, sent }: { view: TimelineView; sent: Timeline }) {
  const [look, setLook] = useState<Look>("chart");
  const { turns, shown } = sent;
  const newest = turns[0];
  const own = turns.find((turn) => turn.n === shown?.n);
  const growing = view.ended === null && grows(shown, newest?.how);
  const clock = useClock(growing);
  if (!newest) {
    return (
      <p>
        {sent.earlier
          ? "Its turns are no longer kept."
          : "No turn yet: it begins with the next prompt."}
      </p>
    );
  }

  const since = Math.max(0, (view.ended ?? clock) - view.at);
  const picked = String(view.turn ?? newest.n);
  const options = turns.map((turn) => ({ value: String(turn.n), label: turnLabel(turn, since) }));
  if (!options.some((o) => o.value === picked)) {
    options.push({ value: picked, label: "A turn that is no longer kept" });
  }
  const pick = (n: string) =>
    useHive.setState({ timeline: { ...view, turn: n === String(newest.n) ? null : Number(n) } });
  const goes = grows(shown, own?.how);
  const now = own ? sent.at_ms - own.start_ms + since : 0;
  const length = shown ? grown({ ms: shown.ms, running: goes }, since) : 0;
  return (
    <>
      <div className="timeline-pick">
        <Select aria-label="Turn" value={picked} options={options} onChange={pick} />
        <span className="sr-only" id="timeline-look">
          Shown as
        </span>
        <Segments aria-labelledby="timeline-look" value={look} options={LOOKS} onChange={setLook} />
      </div>
      {shown && own ? (
        <>
          <p className="timeline-facts">
            <span>
              Took <b>{lasted(grown({ ms: own.ms, running: own.how === "running" }, since))}</b>,{" "}
              {TURN[own.how]}
            </span>
            {(shown.waited.ms > 0 || shown.waited.running) && (
              <span>
                Waited for you <b>{lasted(grown(shown.waited, since))}</b>
              </span>
            )}
          </p>
          {look === "chart" ? (
            <Chart
              of={shown}
              from={own.start_ms}
              now={now}
              since={since}
              length={Math.max(goes ? MIN_AXIS : 1, length)}
            />
          ) : (
            <Rows of={shown} from={own.start_ms} now={now} since={since} length={length} />
          )}
          {!own.prompted && (
            <p className="field-help">No prompt began this turn: a background task did.</p>
          )}
          {own.how !== "running" && shown.ms > own.ms && (
            <p className="field-help">A subagent went on after the turn ended.</p>
          )}
          {shown.partial && (
            <p className="field-help">
              The first things in this turn are no longer kept: the totals are of the rest.
            </p>
          )}
        </>
      ) : (
        <p>This turn is no longer kept. Choose another one.</p>
      )}
      {sent.earlier && <p className="field-help">Earlier turns are no longer kept.</p>}
    </>
  );
}

/**
 * What an agent did in its turns, and when (37.8): lanes of tools, subagents, compactions and
 * dialogs on a time axis. No conversation: which tools, never what they were called with. The
 * service sends it only while this is open.
 */
export function TimelineDialog() {
  const view = useHive((s) => s.timeline);
  const host = view && agentHost(view.agent);
  const linked = useHive((s) => !host || s.links[host]?.state === "connected");
  const [failed, setFailed] = useState<string | null>(null);
  const ended = view?.ended != null;
  const { agent, turn } = view ?? { agent: null, turn: null };
  useEffect(() => {
    if (agent === null || !linked || ended) return;
    setFailed(null);
    const asked = transport.watchTimeline(sessionOf(agent), turn, agentHost(agent));
    asked.catch((why) => setFailed(String(why)));
  }, [agent, turn, linked, ended]);
  // Not on each turn chosen: the next request takes the last one's place.
  useEffect(() => {
    if (agent === null) return;
    return () => void transport.unwatchTimeline(agentHost(agent)).catch(() => {});
  }, [agent]);
  if (!view) return null;
  const { name, sent } = view;
  return (
    <Dialog className="timeline">
      <Dialog.Header subject={host ? `${name} on ${host}` : name}>Timeline</Dialog.Header>
      <Dialog.Body>
        {ended && (
          <p className="field-help" role="status">
            The agent ended: this is what it did until then.
          </p>
        )}
        {!linked && !ended ? (
          <p role="status">Not connected to {host}. This shows again once it is.</p>
        ) : failed !== null ? (
          <p role="alert">Cannot read the agent's turns: {failed}</p>
        ) : sent ? (
          <Turns view={view} sent={sent} />
        ) : (
          !ended && <p role="status">Reading the agent's turns…</p>
        )}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel>Close</Dialog.Cancel>
      </Dialog.Footer>
    </Dialog>
  );
}

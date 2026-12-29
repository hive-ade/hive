import { CaretDownIcon, CaretRightIcon } from "@phosphor-icons/react";
import { type KeyboardEvent, type PointerEvent, useEffect, useState } from "react";
import type { UsageHistory, UsageModel, UsageProject, UsageTokens } from "../protocol";
import { hostKey, useHive } from "../store";
import { transport } from "../transport";
import { Dialog, UNFOLDS, useUnfolded } from "../ui/Dialog";
import { Segments } from "../ui/Segments";
import { tokens } from "../usage";
import {
  areOf,
  dayOf,
  exact,
  MEASURES,
  type Measure,
  measured,
  midnights,
  totalOf,
  unknownDays,
  weekday,
} from "../usageDays";

// Usage history (37.10): what Claude Code used in the shown host's projects, by day, project and
// worktree. The service counts it from the session logs (#37); tokens only, never money.

const RANGES = [7, 30, 90].map((n) => ({ value: `${n}`, label: `${n} days` }));

/** A count, short, whole on hover and for a screen reader. */
function Count({ n }: { n: number }) {
  return (
    <span title={exact(n)}>
      <span aria-hidden="true">{tokens(n)}</span>
      <span className="sr-only">{exact(n)}</span>
    </span>
  );
}

/**
 * One bar a day of `of`, and the day chosen written above them: under the pointer, or with the
 * arrow keys (one stop for the keyboard, as a slider), today at first. A day that ended before
 * anything was known is not one of no use.
 */
function Bars({ usage, of, label }: { usage: UsageHistory; of: Measure; label: string }) {
  const { days, since_ms } = usage;
  const last = days.length - 1;
  const [chosen, setChosen] = useState(last);
  const at = Math.min(chosen, last);
  const values = days.map((d) => measured(d.tokens, of));
  const most = Math.max(0, ...values);
  const unknown = unknownDays(days, since_ms);
  const day = days[at];
  const [first, end] = [days[0], days[last]];
  if (!day || !first || !end) return null;
  const value = at < unknown ? "Not known" : `${exact(values[at] ?? 0)} tokens`;
  const move = (e: KeyboardEvent) => {
    const to = {
      ArrowLeft: at - 1,
      ArrowDown: at - 1,
      ArrowRight: at + 1,
      ArrowUp: at + 1,
      Home: 0,
      End: last,
    }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    setChosen(Math.max(0, Math.min(last, to)));
  };
  const point = (e: PointerEvent<HTMLElement>) => {
    const box = e.currentTarget.getBoundingClientRect();
    const i = Math.floor(((e.clientX - box.left) / box.width) * days.length);
    setChosen(Math.max(0, Math.min(last, i)));
  };
  return (
    <div className="usage-chart">
      <div className="usage-readout">
        <span>{weekday(day.from_ms)}</span>
        <b>{value}</b>
        <span className="usage-most" title={exact(most)}>
          Highest {tokens(most)}
        </span>
      </div>
      <div
        className="usage-bars"
        role="slider"
        tabIndex={0}
        aria-label={`${label} by day`}
        aria-valuemin={0}
        aria-valuemax={last}
        aria-valuenow={at}
        aria-valuetext={`${weekday(day.from_ms)}: ${value}`}
        onKeyDown={move}
        onPointerMove={point}
        onPointerDown={point}
      >
        {days.map((d, i) => (
          <span
            key={d.from_ms}
            data-chosen={i === at || undefined}
            data-unknown={i < unknown || undefined}
          >
            <i
              data-none={values[i] === 0 || undefined}
              style={{ height: `${((values[i] ?? 0) / (most || 1)) * 100}%` }}
            />
          </span>
        ))}
      </div>
      <div className="usage-axis" aria-hidden="true">
        <span>{dayOf(first.from_ms)}</span>
        <span>{dayOf(end.from_ms)}</span>
      </div>
    </div>
  );
}

const Cells = ({ of: used }: { of: UsageTokens }) =>
  MEASURES.map(({ of }) => (
    <td key={of}>
      <Count n={measured(used, of)} />
    </td>
  ));

/** What each model used, in a line under its row. */
function Models({ models }: { models: UsageModel[] }) {
  return (
    <tr className="usage-models">
      <td colSpan={MEASURES.length + 1}>
        <ul aria-label="Models">
          {models.map(({ model, tokens }) => (
            <li key={model}>
              {model ?? "other models"} <Count n={measured(tokens, "total")} />
            </li>
          ))}
        </ul>
      </td>
    </tr>
  );
}

/** A project's row, unfolding to its models and its worktrees with theirs. */
function ProjectRows({ project }: { project: UsageProject }) {
  const [open, setOpen] = useState(false);
  const rows = useUnfolded<HTMLTableSectionElement>(open);
  const Caret = open ? CaretDownIcon : CaretRightIcon;
  return (
    <tbody ref={rows}>
      <tr className="usage-project">
        <th scope="row">
          <button type="button" aria-expanded={open} onClick={() => setOpen(!open)}>
            <Caret aria-hidden="true" />
            <span title={project.id}>{project.name}</span>
          </button>
        </th>
        <Cells of={project.tokens} />
      </tr>
      {open && <Models models={project.models} />}
      {open &&
        project.worktrees.flatMap((w) => [
          <tr key={w.path} className="usage-worktree">
            <th scope="row">
              <div>
                <span title={w.path}>{w.name}</span>
                {w.removed && <i>removed</i>}
              </div>
            </th>
            <Cells of={w.tokens} />
          </tr>,
          <Models key={`${w.path}\n`} models={w.models} />,
        ])}
      {open && project.others && (
        <tr className="usage-worktree">
          <th scope="row">
            <div>
              <i>{exact(project.others.count)} more worktrees</i>
            </div>
          </th>
          <Cells of={project.others.tokens} />
        </tr>
      )}
    </tbody>
  );
}

/** What was used over `range`: its figures (each one also what the bars draw), days and projects. */
function Used({ usage, range }: { usage: UsageHistory; range: string }) {
  const [of, setOf] = useState<Measure>("total");
  if (usage.projects.length === 0) {
    // While counting, nothing found yet is no answer.
    return usage.counting ? null : (
      <p className="field-help">
        No tokens in the last {range} days in the projects Hive follows
        {!usage.all_accounts && usage.accounts > 1 ? ` as ${usage.account}` : ""}.
      </p>
    );
  }
  const label = MEASURES.find((m) => m.of === of)?.label ?? "";
  return (
    <>
      <fieldset className="usage-figures" aria-label="Shown by day">
        {MEASURES.map((m) => (
          <button type="button" key={m.of} aria-pressed={m.of === of} onClick={() => setOf(m.of)}>
            <span>{m.label}</span>
            <Count n={totalOf(usage.days, m.of)} />
          </button>
        ))}
      </fieldset>
      {/* Another range begins at its last day. */}
      <Bars key={range} usage={usage} of={of} label={label} />
      <table className="usage-table">
        <thead>
          <tr>
            <th scope="col">Project</th>
            {MEASURES.map((m) => (
              <th scope="col" key={m.of}>
                {m.label}
              </th>
            ))}
          </tr>
        </thead>
        {usage.projects.map((p) => (
          <ProjectRows key={p.id} project={p} />
        ))}
      </table>
    </>
  );
}

/** What the numbers are of, and what they cannot be. */
function Scope({ usage }: { usage: UsageHistory }) {
  const whose = usage.all_accounts ? "All accounts" : `${usage.account} account`;
  const old = unknownDays(usage.days, usage.since_ms) > 0;
  const last = (usage.days.at(-1)?.from_ms ?? 0) + 1;
  return (
    <>
      {usage.missing_ms !== null && (
        <p className="field-help">
          Some usage up to {dayOf(Math.min(usage.missing_ms, last))} may be missing: these numbers
          are partial.
        </p>
      )}
      <p className="field-help">
        {whose}, in every space, in the projects Hive follows: what the session logs still there at
        Hive's first count said, and all since. Claude Code deletes old logs
        {old ? ", so the hatched days are not known" : ""}.
      </p>
    </>
  );
}

export function UsageDialog() {
  const [days, setDays] = useState(() => midnights(30, new Date()));
  const [all, setAll] = useState(false);
  const [failed, setFailed] = useState<string | null>(null);
  const usage = useHive((s) => s.usageHistory);
  // What another opening was answered: of another day or account, maybe.
  const [before] = useState(usage);
  const host = useHive((s) => s.host);
  // Asked again once a dropped link is back: the service forgot the question.
  const link = useHive((s) => s.links[hostKey(s.host)]?.state);
  const range = `${days.length - 1}`;
  // biome-ignore lint/correctness/useExhaustiveDependencies: `host` and `link` ask again
  useEffect(() => {
    let left = false;
    const asked = transport.getUsageHistory(days, all);
    asked.then(
      () => left || setFailed(null),
      (err) => left || setFailed(`${err}`),
    );
    return () => {
      left = true;
    };
  }, [days, all, host, link]);
  // The last answer stays until this question's comes, unless it was another one's.
  const asked = usage !== before && usage?.all_accounts === all && areOf(usage.days, days);
  const answered = asked ? usage : null;
  const error = failed ?? answered?.error;
  const counting = answered?.counting;
  const accounts = usage?.accounts ?? 1;
  return (
    <Dialog className={`usage ${UNFOLDS}`} focus='.segmented [aria-pressed="true"]'>
      <Dialog.Header subject={host ?? undefined}>Usage history</Dialog.Header>
      <Dialog.Body className="usage-body">
        <div className="usage-choices">
          <span className="sr-only" id="usage-range">
            Days
          </span>
          <Segments
            aria-labelledby="usage-range"
            value={range}
            options={RANGES}
            onChange={(count) => setDays(midnights(Number(count), new Date()))}
          />
          {accounts > 1 && (
            <>
              <span className="sr-only" id="usage-account">
                Claude account
              </span>
              <Segments
                aria-labelledby="usage-account"
                value={all ? "all" : "one"}
                options={[
                  { value: "one", label: usage?.account ?? "" },
                  { value: "all", label: "All accounts" },
                ]}
                onChange={(value) => setAll(value === "all")}
              />
            </>
          )}
        </div>
        {error && (
          <p className="field-error" role="alert">
            {error}
          </p>
        )}
        {/* One place, there from the start, so a screen reader hears it begin and end. */}
        <div className={counting || !(answered || failed) ? "usage-counting" : "sr-only"}>
          <span id="usage-counting" role="status">
            {counting
              ? "Counting the session logs: the numbers grow until it is done."
              : answered
                ? "Counted"
                : failed
                  ? ""
                  : "Counting…"}
          </span>
          {counting && (
            <progress aria-labelledby="usage-counting" max={counting.total} value={counting.done} />
          )}
        </div>
        {answered && <Scope usage={answered} />}
        {answered && <Used usage={answered} range={range} />}
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel>Close</Dialog.Cancel>
      </Dialog.Footer>
    </Dialog>
  );
}

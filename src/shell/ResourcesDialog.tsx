import { useEffect, useRef, useState } from "react";
import { agentKey } from "../hosts";
import type { LeftProcess, ProcessUse, Resources, TerminalUse } from "../protocol";
import { cpuText, memoryText, processKey } from "../resources";
import { ask, everyHost, findWorktree, hostView, owner, useHive } from "../store";
import { transport } from "../transport";
import { CANCEL, Dialog } from "../ui/Dialog";
import { ChevronIcon } from "./icons";
import { StateCell } from "./StateCell";

/** What the memory numbers are, and what adding them up counts twice. */
const MEMORY_NOTE: Record<Resources["memory"], string> = {
  footprint:
    "100% CPU is one core. Memory is each process's footprint, as in Activity Monitor; little of what processes share is counted twice.",
  resident:
    "100% CPU is one core. Memory is each process's resident memory: what processes share is counted in each of them, so a sum is more than ending them would free.",
};

/** The worktree `id` of `host` as "project / worktree"; the folder `cwd` when it is in none. */
function usePlace(host: string | null, id: string | null, cwd: string | null): string {
  return useHive((s) => {
    const { projects } = hostView(s, host);
    const [project, worktree] = [owner(projects, id), findWorktree(projects, id)];
    if (!project || !worktree) return cwd ?? "";
    return worktree.main ? project.name : `${project.name} / ${worktree.name}`;
  });
}

const Use = ({ of }: { of: Pick<ProcessUse, "cpu" | "memory"> }) => (
  <>
    <td data-measuring={of.cpu === null || undefined}>{cpuText(of.cpu)}</td>
    <td>{memoryText(of.memory)}</td>
  </>
);

const ProcessName = ({ of }: { of: ProcessUse }) => (
  <span className="process-name" title={`${of.name} (process ${of.pid})`}>
    <span>{of.name}</span> <small>{of.pid}</small>
  </span>
);

/** An open terminal: its agent, where it is and its sums, unfolding to its processes. */
function Terminal(props: { host: string | null; of: TerminalUse; unfolded: boolean }) {
  const { host, of } = props;
  const [open, setOpen] = useState(props.unfolded);
  const row = useRef<HTMLTableSectionElement>(null);
  const key = of.agent && agentKey(host, of.agent.id);
  const state = useHive((s) => (key ? everyHost(s).agentStates[key]?.state : undefined));
  const place = usePlace(host, of.worktree, of.cwd);
  const name = of.agent ? (of.agent.title ?? "Claude") : "Terminal";
  // The one it was opened for is in view, however many are above it.
  useEffect(() => {
    if (props.unfolded) row.current?.scrollIntoView({ block: "nearest" });
  }, [props.unfolded]);
  return (
    <tbody ref={row}>
      <tr className="terminal-use">
        <th scope="row">
          <button type="button" aria-expanded={open} onClick={() => setOpen(!open)}>
            <ChevronIcon open={open} />
            {of.agent && <StateCell state={state ?? "idle"} />}
            <span className="terminal-use-name">
              <span title={name}>{name}</span>
              <small title={place}>
                {place}
                {of.opener !== null && `, opened by ${of.opener}`}
              </small>
            </span>
          </button>
        </th>
        <Use of={of} />
      </tr>
      {open &&
        of.processes.map((p) => (
          <tr key={processKey(p)} className="process-use">
            <th scope="row">
              <ProcessName of={p} />
            </th>
            <Use of={p} />
          </tr>
        ))}
      {open && of.more > 0 && (
        <tr className="process-use">
          <td colSpan={3}>and {of.more} more, counted above</td>
        </tr>
      )}
    </tbody>
  );
}

/** What ending `of` does, where it runs being `place`. */
function endText(of: LeftProcess, place: string): string {
  const below = of.below_more > 0 ? [...of.below, `${of.below_more} more`] : of.below;
  const names = new Intl.ListFormat("en").format(below);
  return [
    `${of.name} (process ${of.pid}) was left running by a closed terminal${place && ` in ${place}`}. It may have been started on purpose, and other programs may be using it.`,
    "It is asked to quit, and stopped if it has not after two seconds. What it has not saved is lost.",
    ...(names ? [`What it started may stop with it: ${names}.`] : []),
  ].join(" ");
}

/** A process a closed terminal left behind, which the user may end. */
function Left(props: { host: string | null; of: LeftProcess }) {
  const { host, of } = props;
  const key = processKey(of);
  const place = usePlace(host, of.worktree, of.cwd);
  /** Undefined: not asked to end; null: ending; else why it was not ended. */
  const ending = useHive((s) => s.resources?.ending[key]);
  const mark = (why: string | null) =>
    useHive.setState(({ resources }) =>
      resources ? { resources: { ...resources, ending: { ...resources.ending, [key]: why } } } : {},
    );
  const end = () => {
    mark(null);
    transport.endProcess(of.pid, of.started, host).catch((why) => mark(String(why)));
  };
  return (
    <tbody>
      <tr className="process-use">
        <th scope="row">
          <ProcessName of={of} />
          {place && (
            <small className="process-place" title={place}>
              {place}
            </small>
          )}
        </th>
        <Use of={of} />
        <td>
          {ending === null ? (
            <span role="status">Ending…</span>
          ) : (
            <button
              type="button"
              className="secondary"
              aria-label={`End ${of.name} (process ${of.pid})`}
              onClick={() =>
                ask({
                  title: `End ${of.name}?`,
                  text: endText(of, place),
                  action: "End",
                  back: "resources",
                  run: end,
                })
              }
            >
              End
            </button>
          )}
        </td>
      </tr>
      {ending && (
        <tr>
          <td colSpan={4} className="field-error" role="alert">
            Not ended: {ending}
          </td>
        </tr>
      )}
    </tbody>
  );
}

function Measured({
  host,
  agent,
  sent,
}: {
  host: string | null;
  agent: string | null;
  sent: Resources;
}) {
  if (!sent.available) {
    return <p>Hive cannot read what processes use on Windows.</p>;
  }
  return (
    <>
      {sent.terminals.length === 0 ? (
        <p>No terminal is open.</p>
      ) : (
        <table className="resources-table" aria-label="Open terminals">
          <thead>
            <tr>
              <th scope="col">Terminal</th>
              <th scope="col">CPU</th>
              <th scope="col">Memory</th>
            </tr>
          </thead>
          {sent.terminals.map((t) => (
            <Terminal
              key={t.id}
              host={host}
              of={t}
              unfolded={!!t.agent && agentKey(host, t.agent.id) === agent}
            />
          ))}
        </table>
      )}
      <h3>Left behind by closed terminals</h3>
      {sent.left.length === 0 ? (
        <p className="field-help">Nothing.</p>
      ) : (
        <table className="resources-table" aria-label="Left behind by closed terminals">
          <thead>
            <tr>
              <th scope="col">Process</th>
              <th scope="col">CPU</th>
              <th scope="col">Memory</th>
              <th scope="col">
                <span className="sr-only">End</span>
              </th>
            </tr>
          </thead>
          {sent.left.map((p) => (
            <Left key={processKey(p)} host={host} of={p} />
          ))}
        </table>
      )}
      {sent.left_more > 0 && <p className="field-help">and {sent.left_more} more</p>}
      <p className="field-help">{MEMORY_NOTE[sent.memory]}</p>
    </>
  );
}

/**
 * What each terminal's processes take of the machine, and those closed terminals left behind
 * (37.7). The service reads them only while this is open: it asks as it opens, and again once its
 * host's link is back.
 */
export function ResourcesDialog() {
  const view = useHive((s) => s.resources);
  const host = view?.host ?? null;
  const linked = useHive((s) => host === null || s.links[host]?.state === "connected");
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    if (!linked) return;
    // What it showed before is not now's.
    useHive.setState(({ resources }) =>
      resources ? { resources: { ...resources, sent: null, ending: {} } } : {},
    );
    setFailed(null);
    transport.watchResources(host).catch((why) => setFailed(String(why)));
    return () => void transport.unwatchResources(host).catch(() => {});
  }, [host, linked]);
  // An ended process, or a terminal that closed, takes its button with it: the keyboard stays in
  // the dialog. Only then: a button clicked in WebKit has no focus, and nor has the dialog.
  const focused = useRef<HTMLElement | null>(null);
  const asked = useHive((s) => s.modal === "confirm");
  const { sent, ending } = view ?? {};
  // biome-ignore lint/correctness/useExhaustiveDependencies: checked each time a row may have gone.
  useEffect(() => {
    if (asked || !focused.current || focused.current.isConnected) return;
    focused.current = null;
    document.querySelector<HTMLElement>(`.resources ${CANCEL}`)?.focus();
  }, [asked, sent, ending]);
  if (!view) return null;
  return (
    <Dialog className="resources">
      <Dialog.Header subject={host}>CPU and memory</Dialog.Header>
      <Dialog.Body>
        <div
          role="none"
          className="resources-body"
          onFocus={(e) => {
            focused.current = e.target;
          }}
          // Moved on, it is no more there: but asked about it is, and with the whole window left.
          onBlur={(e) => {
            if (!asked && document.activeElement !== e.target) focused.current = null;
          }}
        >
          {!linked ? (
            <p role="status">Not connected to {host}. This shows again once it is.</p>
          ) : failed !== null ? (
            <p role="alert">Cannot read what the terminals use: {failed}</p>
          ) : view.sent ? (
            <Measured host={host} agent={view.agent} sent={view.sent} />
          ) : (
            <p role="status">Reading the processes…</p>
          )}
        </div>
      </Dialog.Body>
      <Dialog.Footer>
        <Dialog.Cancel>Close</Dialog.Cancel>
      </Dialog.Footer>
    </Dialog>
  );
}

import { CrosshairIcon, PlayIcon, StopIcon, TerminalWindowIcon } from "@phosphor-icons/react";
import { useEffect, useRef, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import type { Project, Script, ScriptSource, Worktree } from "../protocol";
import { runningScripts, runScript, stopScript } from "../scripts";
import { activateTab, askToPoint, mayChange, onRemote, openModal, useHive } from "../store";
import { showOpenFailure } from "../terminals";
import { transport } from "../transport";
import { Select } from "../ui/Select";
import { ElementLayer, elementNoteKey } from "./ElementLayer";
import { RefreshIcon } from "./icons";
import { PreviewFrame } from "./PreviewFrame";
import { PanelHead } from "./panelParts";
import { dropKept, useKept, viewKey } from "./panelPlace";

const ICON = { size: 14, "aria-hidden": true } as const;

/** The groups, in the order the service lists them. */
const SOURCES: { source: ScriptSource; label: string }[] = [
  { source: "settings", label: "Settings" },
  { source: "package_json", label: "package.json" },
  { source: "taskfile", label: "Taskfile" },
  { source: "makefile", label: "Makefile" },
];

/** Ports each worktree gets, from `HIVE_PORT` on (`hive::scripts::BLOCK`). */
const BLOCK = 10;

/**
 * The right panel's Scripts tab (23.4): the shown worktree's port block, the scripts started
 * here that still run (show their terminal, stop with Ctrl+C), then every script by source; a
 * click types one into a new terminal in the worktree. The list is asked for when shown and
 * follows the service's changes. Preview (24.4) shows instead the dev server at a port of the
 * block, `$PORT` first.
 */
export function ScriptsView({ project, worktree }: { project: Project; worktree: Worktree }) {
  const path = worktree.path;
  const listed = useHive((s) => s.scripts[path]);
  const shown = useHive(
    useShallow((s) => ({ scriptRuns: s.scriptRuns, tabs: s.tabs, terminals: s.terminals })),
  );
  const running = runningScripts(shown, path);
  // A Viewer of a joined Hive is never sent its scripts (the owner's settings, run by a
  // Collaborator only, spike §3): not asked.
  const change = useHive(mayChange);
  useEffect(() => {
    if (change) void transport.listScripts(path);
  }, [path, change]);
  const run = (script: Script) => showOpenFailure(runScript(path, script));
  const show = (id: number) => {
    const tab = useHive.getState().tabs.find((t) => t.id === id);
    if (tab) activateTab(tab);
  };
  const settings = () => openModal("settings", project.id);
  const groups = SOURCES.map((g) => ({
    ...g,
    scripts: (listed?.scripts ?? []).filter((s) => s.source === g.source),
  })).filter((g) => g.scripts.length > 0);
  const port = listed?.port ?? null;
  // A remote's dev server is on its host, not this Mac's localhost (26.18): no preview.
  const remote = useHive(onRemote);
  // The previewed port's place in the block (24.4), and a count of reloads asked.
  const host = useHive((s) => s.host);
  const [preview, setPreview] = useKept<number | null>(
    viewKey("scripts-preview", host, path),
    null,
  );
  const [loads, setLoads] = useState(0);
  // The worktree whose page's elements the user points at (38.14); the palette asks for it too.
  const [pointing, setPointing] = useState<string | null>(null);
  const previewed = port !== null && preview !== null && !remote;
  if (pointing !== null && (pointing !== path || !previewed)) setPointing(null);
  // Asked before the ports are listed, it waits for them.
  const asked = useHive((s) => s.pointAsked === path) && port !== null;
  useEffect(() => {
    if (!asked) return;
    setPreview((at) => at ?? 0);
    setPointing(path);
    askToPoint(null);
  }, [asked, path, setPreview]);
  return (
    <div className="scripts">
      {port !== null && (
        <div className="scripts-ports" title="Every terminal Hive opens in this worktree has these">
          {/* The facts wrap among themselves; Preview keeps the first line's end. */}
          <span className="scripts-ports-facts">
            <span>
              Ports {port}–{port + BLOCK - 1}
            </span>
            <code className="scripts-code">$PORT {port}</code>
            <code className="scripts-code">$HIVE_PORT {port}</code>
          </span>
          {!remote && (
            <button
              type="button"
              className="ghost text scripts-preview-toggle"
              aria-pressed={preview !== null}
              title={preview === null ? "Preview the dev server" : "Show the scripts"}
              onClick={() => setPreview(preview === null ? 0 : null)}
            >
              Preview
            </button>
          )}
        </div>
      )}
      {previewed ? (
        <DevServer
          worktree={path}
          pointing={pointing === path}
          onPoint={(on) => {
            setPointing(on ? path : null);
            // Sent or given up, not the view gone from under it.
            if (!on) dropKept(elementNoteKey(host, path));
          }}
          port={port}
          at={preview}
          onPick={setPreview}
          loads={loads}
          onReload={() => setLoads(loads + 1)}
        />
      ) : (
        <>
          {running.length > 0 && (
            <section className="scripts-group" aria-label="Running">
              <PanelHead title="Running" count={running.length} />
              <ul>
                {running.map((r) => (
                  <li key={r.id} className="script running">
                    <span className="script-dot" aria-hidden="true" />
                    <span className="script-name">{r.name}</span>
                    <span className="script-command">{r.command}</span>
                    <button
                      type="button"
                      className="ghost icon"
                      title={`Show the terminal of ${r.name}`}
                      onClick={() => show(r.id)}
                    >
                      <TerminalWindowIcon {...ICON} />
                    </button>
                    {change && (
                      <button
                        type="button"
                        className="ghost icon"
                        title={`Stop ${r.name} (sends Ctrl+C)`}
                        onClick={() => stopScript(r.id)}
                      >
                        <StopIcon {...ICON} />
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            </section>
          )}
          {!change && <div className="hint">A Viewer of this Hive runs no scripts.</div>}
          {!listed && change && <div className="hint">Loading…</div>}
          {listed && groups.length === 0 && (
            <div className="hint scripts-empty">
              <span>
                No scripts. Add this project's own in Settings, or a{" "}
                <code className="scripts-code">package.json</code>,{" "}
                <code className="scripts-code">Taskfile.yml</code> or{" "}
                <code className="scripts-code">Makefile</code> to the repository.
              </span>
              <button type="button" className="secondary" onClick={settings}>
                Open Settings
              </button>
            </div>
          )}
          {groups.map((g) => (
            <section key={g.source} className="scripts-group" aria-label={g.label}>
              <PanelHead title={g.label} count={g.scripts.length} />
              <ul>
                {g.scripts.map((script) => (
                  <li key={script.name} className="script">
                    <button
                      type="button"
                      className="script-main"
                      title={`Run in a new terminal: ${script.command}`}
                      onClick={() => run(script)}
                    >
                      <PlayIcon {...ICON} className="script-play" />
                      <span className="script-name">{script.name}</span>
                      <span className="script-command">{script.command}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          ))}
          {listed?.problems.map((p) => (
            <p key={p} className="scripts-problem">
              {p}
            </p>
          ))}
          {listed && groups.length > 0 && (
            <div className="hint">
              Nothing runs until you click it.{" "}
              <button type="button" className="link" onClick={settings}>
                Edit this project's scripts in Settings
              </button>
            </div>
          )}
        </>
      )}
    </div>
  );
}

/**
 * A worktree's dev server (24.4) at `localhost`, the port `at` of the block from `port`, in a
 * frame sandboxed to its own origin (no top navigation, no popup), which the navigation guard
 * admits only at a block's port (`dev_server_url`) and which never reaches the app's IPC.
 */
function DevServer(props: {
  worktree: string;
  pointing: boolean;
  onPoint: (on: boolean) => void;
  port: number;
  at: number;
  onPick: (at: number) => void;
  loads: number;
  onReload: () => void;
}) {
  const { worktree, pointing, onPoint } = props;
  const shown = props.port + props.at;
  const load = `${shown} ${props.loads}`;
  const frame = useRef<HTMLIFrameElement>(null);
  // The load whose page took the keyboard from the pointing user: closed meanwhile.
  const [taken, setTaken] = useState<string | null>(null);
  if (taken !== null && (!pointing || taken !== load)) setTaken(null);
  // Its elements can be shown to an agent (38.14), on macOS. A teammate's Hive has no preview:
  // it is another machine's.
  const picker = useHive((s) => s.elementPicker);
  const options = Array.from({ length: BLOCK }, (_, i) => ({
    value: String(i),
    label: `localhost:${props.port + i}${i === 0 ? " ($PORT)" : ""}`,
  }));
  return (
    <div className="scripts-preview">
      <div className="scripts-preview-bar">
        <Select
          aria-label="Port"
          value={String(props.at)}
          options={options}
          onChange={(at) => props.onPick(Number(at))}
        />
        <button
          type="button"
          className="ghost icon"
          title="Reload the preview"
          aria-label="Reload the preview"
          onClick={props.onReload}
        >
          <RefreshIcon />
        </button>
        {picker !== null && (
          <button
            type="button"
            className="ghost icon"
            title={
              picker ? "Point at an element" : "Pointing at an element needs macOS 14 or later"
            }
            aria-label="Point at an element"
            aria-pressed={pointing}
            disabled={!picker}
            // The focus stays where it was, to go back there once the user leaves.
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => onPoint(!pointing)}
          >
            <CrosshairIcon {...ICON} />
          </button>
        )}
        {/* The frame cannot tell a page from nothing listening: true of both. */}
        {!pointing && (
          <span className="scripts-preview-note">Blank if no server answers on this port.</span>
        )}
      </div>
      <div className="scripts-preview-page">
        {taken === null && (
          <PreviewFrame
            key={props.loads}
            frame={frame}
            pointing={pointing}
            className="page-frame"
            title={`Dev server at localhost:${shown}`}
            src={`http://localhost:${shown}/`}
            sandbox="allow-scripts allow-same-origin allow-forms"
            // No key or click goes to it while the user points; what it takes itself, the layer
            // takes back.
            inert={pointing}
          />
        )}
        {pointing && (
          <ElementLayer
            key={load}
            worktree={worktree}
            port={shown}
            frame={frame}
            taken={taken !== null}
            onTaken={() => setTaken(load)}
            onLeave={() => onPoint(false)}
          />
        )}
      </div>
    </div>
  );
}

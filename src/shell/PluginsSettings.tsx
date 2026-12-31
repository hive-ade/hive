import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import type { PluginFrom, PluginInfo, PluginProblem, PluginUpdate } from "../protocol";
import { ask, openModal, useHive } from "../store";
import { transport } from "../transport";
import { CodeProjects } from "./CodeProjects";
import { FolderField } from "./FolderField";

// Settings → Plugins (31.2i, `docs/spike/plugins.md` §6, §7): every plugin the service lists,
// with its switch, its permissions (each a switch), its problems and its log, Remove, and the
// installs: from a folder, from a Git URL, and the check for updates. The service checks,
// fetches and installs; the UI sends what the user picked and shows the answers.

/** Asks the service for the install dialog of `from`; the answer opens it. */
export function installPlugin(from: PluginFrom): void {
  useHive.setState((s) => ({ plugins: { ...s.plugins, waiting: "install", error: null } }));
  transport.installPlugin(from).catch(() => stopWaiting());
}

/** A request whose answer will not come (the command failed, already shown). */
const stopWaiting = () => useHive.setState((s) => ({ plugins: { ...s.plugins, waiting: null } }));

/** Asks each Git plugin for a newer tag (also the palette's "Plugins: Check for updates"). */
export function checkUpdates(): void {
  useHive.setState((s) => ({ plugins: { ...s.plugins, waiting: "updates", error: null } }));
  transport.checkPluginUpdates().catch(() => stopWaiting());
}

/** Asks before removing plugin `plugin` (8.20); its folder goes, never a dev plugin's own. */
export function askRemovePlugin(plugin: PluginInfo): void {
  const dev = plugin.source?.kind === "dev";
  const kept = dev
    ? "Its folder stays where it is: only Hive forgets it."
    : "Its folder in ~/.hive/plugins and its data are deleted.";
  ask({
    title: "Remove plugin?",
    text: `Remove ${plugin.name} and what you granted it? ${kept}`,
    action: "Remove",
    run: () => void transport.removePlugin(plugin.id),
    back: "settings",
  });
}

/** Where a plugin came from, in words. */
export function sourceText(plugin: PluginInfo): string {
  const source = plugin.source;
  if (source === null) {
    return "Copied into ~/.hive/plugins by hand, so Hive does not run it: install it from its folder, or remove it";
  }
  if (source.kind === "folder") return `From ${source.path}`;
  if (source.kind === "dev") return `Loaded from ${source.path}`;
  if (source.kind === "list") return "From Hive's list";
  return `From ${source.url} at ${source.ref}`;
}

/** The section. */
export function PluginsSettings() {
  const view = useHive((s) => s.plugins);
  const waitingReview = useHive(
    (s) => s.plugins.reviews.length > 0 && s.modal !== "plugin-install",
  );
  const [adding, setAdding] = useState<"folder" | "git" | null>(null);
  const folderProblems = view.problems.filter((p) => p.plugin === "");
  return (
    <section className="field settings-group plugins" aria-label="Plugins">
      <p className="field-help">
        A plugin adds languages, themes, commands, views or layout changes. It gets only the
        permissions you grant it, each shown here and revocable.
      </p>
      <div className="plugin-actions">
        <button type="button" className="secondary" onClick={() => setAdding("folder")}>
          Install from folder…
        </button>
        <button type="button" className="secondary" onClick={() => setAdding("git")}>
          Install from Git…
        </button>
        <button
          type="button"
          className="secondary"
          disabled={view.waiting === "updates"}
          onClick={checkUpdates}
        >
          {view.waiting === "updates" ? "Checking…" : "Check for updates"}
        </button>
      </div>
      {adding === "folder" && <FolderInstall close={() => setAdding(null)} />}
      {adding === "git" && <GitInstall close={() => setAdding(null)} />}
      {/* Always here, empty until then: a status added with its text is not announced. */}
      <div className="said-region" role="status">
        {view.waiting === "install" && (
          <p className="field-help">Fetching and checking the plugin…</p>
        )}
      </div>
      {waitingReview && (
        <p className="field-help plugin-waiting">
          An install waits for your answer.{" "}
          <button type="button" className="link" onClick={() => openModal("plugin-install")}>
            Review it
          </button>
        </p>
      )}
      {view.error && (
        <span className="field-error" role="alert">
          {view.error}
        </span>
      )}
      <Updates updates={view.updates} problems={view.updateProblems} />
      {folderProblems.length > 0 && (
        <ul className="plugin-problems" aria-label="Problems of the plugins folder">
          {folderProblems.map((p) => (
            <li key={p.message}>{p.message}</li>
          ))}
        </ul>
      )}
      {view.plugins.length === 0 ? (
        <p className="field-help">No plugins installed.</p>
      ) : (
        <ul className="plugin-list">
          {view.plugins.map((plugin) => (
            <PluginRow
              key={plugin.id}
              plugin={plugin}
              problems={view.problems}
              update={view.updates?.find((u) => u.id === plugin.id) ?? null}
            />
          ))}
        </ul>
      )}
      <CodeProjects />
    </section>
  );
}

/** "Install from folder…": a folder typed or browsed. */
function FolderInstall({ close }: { close: () => void }) {
  const [path, setPath] = useState("");
  return (
    <form
      className="plugin-form"
      onSubmit={(e) => {
        e.preventDefault();
        installPlugin({ kind: "folder", path: path.trim() });
        close();
      }}
    >
      <label htmlFor="plugin-folder">Plugin folder</label>
      <FolderField
        id="plugin-folder"
        value={path}
        onChange={setPath}
        placeholder="The folder holding hive-plugin.json"
        hidden
      />
      <div className="plugin-form-buttons">
        <button type="button" className="secondary" onClick={close}>
          Cancel
        </button>
        <button type="submit" className="primary" disabled={path.trim() === ""}>
          Check…
        </button>
      </div>
    </form>
  );
}

/** "Install from Git…": an `https://` URL and, optionally, a tag. */
function GitInstall({ close }: { close: () => void }) {
  const [url, setUrl] = useState("");
  const [tag, setTag] = useState("");
  return (
    <form
      className="plugin-form"
      onSubmit={(e) => {
        e.preventDefault();
        installPlugin({ kind: "git", url: url.trim(), ref: tag.trim() || null });
        close();
      }}
    >
      <label htmlFor="plugin-url">Git URL</label>
      <input
        id="plugin-url"
        type="url"
        value={url}
        placeholder="https://github.com/owner/plugin"
        spellCheck={false}
        autoComplete="off"
        onChange={(e) => setUrl(e.target.value)}
      />
      <label htmlFor="plugin-tag">Tag</label>
      <input
        id="plugin-tag"
        value={tag}
        placeholder="The highest version tag (v1.2.3) when empty"
        spellCheck={false}
        autoComplete="off"
        onChange={(e) => setTag(e.target.value)}
      />
      <div className="plugin-form-buttons">
        <button type="button" className="secondary" onClick={close}>
          Cancel
        </button>
        <button type="submit" className="primary" disabled={url.trim() === ""}>
          Fetch…
        </button>
      </div>
    </form>
  );
}

/** What the last check for updates found. */
function Updates(props: { updates: PluginUpdate[] | null; problems: string[] }) {
  const { updates, problems } = props;
  const found = updates !== null;
  return (
    <div className="said-region plugin-updates" role="status">
      {found && updates.length === 0 && problems.length === 0 && (
        <p className="field-help">Every plugin installed from Git is up to date.</p>
      )}
      {found &&
        problems.map((problem) => (
          <p className="field-error" key={problem}>
            {problem}
          </p>
        ))}
    </div>
  );
}

/** One plugin: what it is, its switch, permissions, problems and log, and its actions. */
function PluginRow(props: {
  plugin: PluginInfo;
  problems: PluginProblem[];
  update: PluginUpdate | null;
}) {
  const { plugin, update } = props;
  const problems = props.problems.filter((p) => p.plugin === plugin.id);
  // Its grammars the app stopped (31.2b): too slow, or a pattern the worker could not use.
  const stops = useHive(useShallow((s) => s.grammarStops.filter((x) => x.plugin === plugin.id)));
  const installed = plugin.source !== null;

  const titleId = `plugin-${plugin.id}`;
  return (
    <li className="plugin" aria-labelledby={titleId}>
      <div className="plugin-head">
        <span id={titleId} className="plugin-name">
          {plugin.name}
        </span>
        {plugin.version && <span className="plugin-version">{plugin.version}</span>}
        {plugin.source?.kind === "dev" && <span className="badge">dev</span>}
        {!plugin.usable && <span className="badge">cannot be used</span>}
        {plugin.stopped !== null && <span className="badge">turned off</span>}
        {plugin.withdrawn !== null && <span className="badge">withdrawn</span>}
        <label className="checkbox plugin-switch">
          <input
            type="checkbox"
            checked={plugin.enabled}
            // One withdrawn (39.12f) can only be removed.
            disabled={!installed || plugin.withdrawn !== null}
            onChange={() => void transport.enablePlugin(plugin.id, !plugin.enabled)}
          />
          On
        </label>
      </div>
      {plugin.description && <p className="plugin-description">{plugin.description}</p>}
      <p className="field-help">
        {sourceText(plugin)} · Adds {plugin.adds}
      </p>
      {plugin.asks.length > 0 && (
        <fieldset className="plugin-permissions">
          <legend>Permissions</legend>
          {plugin.asks.map(({ permission, text, granted }) => (
            <label className="checkbox" key={permission}>
              <input
                type="checkbox"
                checked={granted === "whole"}
                // Some of its hosts or programs granted: neither on nor off; a click grants all.
                ref={(box) => {
                  if (box) box.indeterminate = granted === "part";
                }}
                disabled={!installed}
                onChange={() =>
                  void transport.grantPlugin(plugin.id, permission, granted !== "whole")
                }
              />
              {text}
              {granted === "part" && <span className="plugin-partly"> (partly granted)</span>}
            </label>
          ))}
        </fieldset>
      )}
      {problems.length + stops.length > 0 ||
      plugin.stopped !== null ||
      plugin.withdrawn !== null ? (
        <ul className="plugin-problems" aria-label={`Problems of ${plugin.name}`}>
          {plugin.withdrawn !== null && <li>{plugin.withdrawn}</li>}
          {plugin.stopped !== null && <li>Hive turned its code off: {plugin.stopped}</li>}
          {problems.map((p) => (
            <li key={p.message}>{p.message}</li>
          ))}
          {stops.map((stop) => (
            <li key={stop.key}>{stop.message}</li>
          ))}
        </ul>
      ) : null}
      {plugin.contributes.code && <PluginLog id={plugin.id} />}
      <div className="plugin-buttons">
        {plugin.stopped !== null && plugin.withdrawn === null && installed && (
          <button
            type="button"
            className="secondary"
            onClick={() => void transport.enablePlugin(plugin.id, true)}
          >
            Turn on again
          </button>
        )}
        {update && (
          <button
            type="button"
            className="secondary"
            onClick={() => installPlugin({ kind: "git", url: update.url, ref: update.ref })}
          >
            Update to {update.ref}…
          </button>
        )}
        <button type="button" className="secondary" onClick={() => askRemovePlugin(plugin)}>
          Remove…
        </button>
      </div>
    </li>
  );
}

/**
 * The plugin's log (its code's output, spike §4.2, kept by the service: 31.2f), asked for each
 * time it opens; the service already made its control characters spaces.
 */
function PluginLog({ id }: { id: string }) {
  const text = useHive((s) => s.plugins.logs[id] ?? "");
  return (
    <details
      className="plugin-log"
      onToggle={(e) => {
        if (e.currentTarget.open) void transport.getPluginLog(id);
      }}
    >
      <summary>Log</summary>
      {text === "" ? (
        <p className="field-help">No log yet: the plugin's code has not run.</p>
      ) : (
        <pre className="code-log-text">{text}</pre>
      )}
    </details>
  );
}

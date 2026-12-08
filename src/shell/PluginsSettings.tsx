import { useState } from "react";
import type {
  PluginFrom,
  PluginInfo,
  PluginPermission,
  PluginPermissions,
  PluginProblem,
  PluginUpdate,
} from "../protocol";
import { ask, openModal, useHive } from "../store";
import { transport } from "../transport";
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

/** Asks each Git plugin for a newer tag. */
function checkUpdates(): void {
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

/** Each permission kind a plugin may ask for, in the install dialog's words. */
export function permissionLines(p: PluginPermissions): { kind: PluginPermission; text: string }[] {
  const and = (items: string[]) =>
    items.length > 1 ? `${items.slice(0, -1).join(", ")} and ${items.at(-1)}` : items.join("");
  const lines: { kind: PluginPermission; text: string | null }[] = [
    { kind: "files", text: p.files ? "Read files in your projects' worktrees" : null },
    { kind: "network", text: p.network.length > 0 ? `Connect to ${and(p.network)}` : null },
    { kind: "process", text: p.process.length > 0 ? `Run ${and(p.process)}` : null },
    { kind: "agents", text: p.agents ? "See your agents' states, titles and activity" : null },
    { kind: "notify", text: p.notify ? "Show notifications" : null },
  ];
  return lines.filter((line): line is { kind: PluginPermission; text: string } => !!line.text);
}

/** Whether `granted` holds permission `kind`. */
const holds = (granted: PluginPermissions, kind: PluginPermission) => {
  const value = granted[kind];
  return Array.isArray(value) ? value.length > 0 : value;
};

/** Where a plugin came from, in words. */
export function sourceText(plugin: PluginInfo): string {
  const source = plugin.source;
  if (source === null) return "Copied into ~/.hive/plugins by hand: not installed by Hive";
  if (source.kind === "folder") return `From ${source.path}`;
  if (source.kind === "dev") return `Loaded from ${source.path}`;
  return `From ${source.url} at ${source.ref}`;
}

/** What a plugin adds, from its counts. */
export function addsText(c: PluginInfo["contributes"]): string {
  const counted: [number, string][] = [
    [c.grammars, "grammar"],
    [c.themes, "theme"],
    [c.servers, "language server"],
    [c.commands, "command"],
    [c.views, "view"],
    [c.status, "status item"],
    [c.layout, "layout change"],
    [c.settings, "setting"],
  ];
  const parts = counted
    .filter(([n]) => n > 0)
    .map(([n, what]) => `${n} ${what}${n === 1 ? "" : "s"}`);
  if (c.code) parts.push("code");
  return parts.length > 0 ? parts.join(", ") : "nothing";
}

/** The section. */
export function PluginsSettings() {
  const view = useHive((s) => s.plugins);
  const waitingReview = useHive((s) => s.plugins.review !== null && s.modal !== "plugin-install");
  const [adding, setAdding] = useState<"folder" | "git" | null>(null);
  const folderProblems = view.problems.filter((p) => p.plugin === "");
  return (
    <section className="field settings-group plugins" aria-labelledby="plugins-title">
      <h3 id="plugins-title">Plugins</h3>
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
      {view.waiting === "install" && (
        <p className="field-help" role="status">
          Fetching and checking the plugin…
        </p>
      )}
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
        <button type="submit" disabled={path.trim() === ""}>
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
        <button type="submit" disabled={url.trim() === ""}>
          Fetch…
        </button>
      </div>
    </form>
  );
}

/** What the last check for updates found. */
function Updates(props: { updates: PluginUpdate[] | null; problems: string[] }) {
  const { updates, problems } = props;
  if (updates === null) return null;
  return (
    <div className="plugin-updates" role="status">
      {updates.length === 0 && problems.length === 0 && (
        <p className="field-help">Every plugin installed from Git is up to date.</p>
      )}
      {problems.map((problem) => (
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
  const installed = plugin.source !== null;
  const asked = permissionLines(plugin.permissions);
  const titleId = `plugin-${plugin.id}`;
  return (
    <li className="plugin" aria-labelledby={titleId}>
      <div className="plugin-head">
        <span id={titleId} className="plugin-name">
          {plugin.name}
        </span>
        {plugin.version && <span className="plugin-version">{plugin.version}</span>}
        {plugin.source?.kind === "dev" && <span className="badge">dev</span>}
        {!plugin.usable && <span className="badge badge-error">can't be used</span>}
        <label className="checkbox plugin-switch">
          <input
            type="checkbox"
            checked={plugin.enabled}
            disabled={!installed}
            onChange={() => void transport.enablePlugin(plugin.id, !plugin.enabled)}
          />
          On
        </label>
      </div>
      {plugin.description && <p className="plugin-description">{plugin.description}</p>}
      <p className="field-help">
        {sourceText(plugin)} · Adds {addsText(plugin.contributes)}
      </p>
      {asked.length > 0 && (
        <fieldset className="plugin-permissions">
          <legend>Permissions</legend>
          {asked.map(({ kind, text }) => (
            <label className="checkbox" key={kind}>
              <input
                type="checkbox"
                checked={holds(plugin.granted, kind)}
                disabled={!installed}
                onChange={() =>
                  void transport.grantPlugin(plugin.id, kind, !holds(plugin.granted, kind))
                }
              />
              {text}
            </label>
          ))}
        </fieldset>
      )}
      {problems.length > 0 && (
        <ul className="plugin-problems" aria-label={`Problems of ${plugin.name}`}>
          {problems.map((p) => (
            <li key={p.message}>{p.message}</li>
          ))}
        </ul>
      )}
      {plugin.contributes.code && <PluginLog />}
      <div className="plugin-buttons">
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
 * The plugin's log (its code's output, spike §4.2). The plugin process and its log ring are
 * 31.2f's: until it sends them, this says there is none.
 */
function PluginLog() {
  return (
    <details className="plugin-log">
      <summary>Log</summary>
      <p className="field-help">No log yet: the plugin's code has not run.</p>
    </details>
  );
}

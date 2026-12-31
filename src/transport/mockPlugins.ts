import type { Layout } from "../layout";
import type {
  PluginAsk,
  PluginFrom,
  PluginGrammar,
  PluginInfo,
  PluginPermission,
  PluginPermissions,
  PluginProblem,
  PluginReview,
  ResolvedTheme,
  ServiceMessage,
  ThemeInfo,
} from "../protocol";
import exampleFixture from "./mockExample.json";
import { DOCKER_COMMANDS, DOCKER_STATUS, DOCKER_VIEWS } from "./mockViews";

// The mock service's plugins (31.2i): what `hive::plugins` would list and answer, so Settings →
// Plugins and the install dialog can be driven without a service. Three installed (`dusk` a
// theme from a folder, `docker` code from Git with one permission revoked, `broken` copied by
// hand and unusable); a folder whose path has `bad` in it has a problem, `/missing` is not
// there; a folder named `example-prisma-dusk` is Hive's example plugin (31.2k); a Git URL other
// than `https://` is refused; `docker`'s own URL offers v1.1.0, which asks for one more host. As
// the service, it words what each plugin adds and asks (`plugins::adds`, `plugins::asks`).

/**
 * Hive's example plugin (31.2k, `plugins/example-prisma-dusk`) as the service lists it and sends
 * what it adds once in use: its Prisma grammar as checked, its theme listed and resolved, and the
 * layout with its one change (`mockExample.json`, written by `hive::plugins`' tests from the
 * plugin's own folder, never by hand). Its `source` is where the mock installs it from.
 */
export const MOCK_EXAMPLE = exampleFixture as unknown as {
  plugin: PluginInfo;
  grammars: PluginGrammar[];
  theme: { info: ThemeInfo; resolved: ResolvedTheme };
  layout: Layout;
};

/** The folder name the mock installs the example plugin from, wherever it is. */
const EXAMPLE_FOLDER = "example-prisma-dusk";

/** A plugin as the mock keeps it: what the service would word is worded when listed. */
type Kept = Omit<PluginInfo, "adds" | "asks">;

const NONE: PluginPermissions = {
  files: false,
  network: [],
  process: [],
  agents: false,
  notify: false,
};

const COUNTS = {
  grammars: 0,
  themes: 0,
  servers: 0,
  commands: 0,
  views: 0,
  status: 0,
  layout: 0,
  settings: 0,
  code: false,
};

const DOCKER_URL = "https://github.com/hive-ade/example-docker";

const INSTALLED: Kept[] = [
  {
    id: "broken",
    name: "broken",
    version: "",
    description: "",
    source: null,
    enabled: false,
    usable: false,
    permissions: NONE,
    granted: NONE,
    contributes: COUNTS,
    commands: [],
    stopped: null,
    withdrawn: null,
    listed: false,
    views: [],
    status: [],
  },
  {
    id: "docker",
    name: "Docker",
    version: "1.0.0",
    description: "The worktree's Compose containers.",
    source: { kind: "git", url: DOCKER_URL, ref: "v1.0.0", commit: "4f2a9c1" },
    enabled: true,
    usable: true,
    permissions: { ...NONE, process: ["docker"], notify: true },
    granted: { ...NONE, process: ["docker"] },
    contributes: { ...COUNTS, commands: 2, views: 2, status: 1, code: true },
    commands: DOCKER_COMMANDS,
    stopped: null,
    withdrawn: null,
    listed: false,
    views: DOCKER_VIEWS,
    status: DOCKER_STATUS,
  },
  {
    id: "dusk",
    name: "Dusk",
    version: "1.0.0",
    description: "A warm dark theme.",
    source: { kind: "folder", path: "/home/mock/plugins/dusk" },
    enabled: true,
    usable: true,
    permissions: NONE,
    granted: NONE,
    contributes: { ...COUNTS, themes: 1 },
    commands: [],
    stopped: null,
    withdrawn: null,
    listed: false,
    views: [],
    status: [],
  },
];

/** What `docker`'s code wrote to its log, as `get_plugin_log` answers it. */
export const MOCK_PLUGIN_LOG =
  "[info] listing the Compose containers of /home/mock/shop\n[warn] docker compose ps took 2.1 s\n";

const PROBLEMS: PluginProblem[] = [
  { plugin: "broken", message: "hive-plugin.json: there is none" },
];

/** `a`, `a and b`, `a, b and c`. */
const and = (items: string[]) =>
  items.length > 1 ? `${items.slice(0, -1).join(", ")} and ${items.at(-1)}` : items.join("");

/** A few of the programs the service knows run anything (`plugins::RUNS_ANYTHING`). */
const RUNS_ANYTHING = ["bash", "docker", "node", "python", "sh"];

/** The words for a `process` grant of `programs`, as `plugins::runs`. */
function runs(programs: string[]): string {
  const all = and(programs);
  const anything = programs.filter((program) => RUNS_ANYTHING.includes(program));
  if (anything.length === 0) {
    const who = programs.length === 1 ? all : "they";
    return `Run ${all} with any arguments: the plugin can do whatever ${who} can, including running other commands`;
  }
  const warning =
    anything.length === 1
      ? `${anything[0]} runs any program or code it is given`
      : `${anything.length === programs.length ? "they" : and(anything)} run any program or code they are given`;
  return `Run ${all} with any arguments: ${warning}, so the plugin can do anything you can`;
}

/** Each kind `p` holds, in the install dialog's words, as `plugins::kinds`. */
function kinds(p: PluginPermissions): [PluginPermission, string][] {
  const all: [PluginPermission, string | null][] = [
    ["files", p.files ? "Read files in your projects' worktrees" : null],
    ["network", p.network.length > 0 ? `Connect to ${and(p.network)}` : null],
    ["process", p.process.length > 0 ? runs(p.process) : null],
    ["agents", p.agents ? "See your agents' states, titles and activity" : null],
    ["notify", p.notify ? "Show notifications" : null],
  ];
  return all.filter((kind): kind is [PluginPermission, string] => kind[1] !== null);
}

/** What the install dialog says a permission does, as `plugins::describe`. */
export function asksOf(p: PluginPermissions): string[] {
  return kinds(p).map(([, text]) => text);
}

/** Each kind `asked` holds with how much of it `granted` holds, as `plugins::asks`. */
export function asksOfGranted(asked: PluginPermissions, granted: PluginPermissions): PluginAsk[] {
  return kinds(asked).map(([permission, text]) => {
    const want = asked[permission];
    const have = granted[permission];
    const share =
      Array.isArray(want) && Array.isArray(have)
        ? have.length === 0
          ? "nothing"
          : have.length >= want.length
            ? "whole"
            : "part"
        : have
          ? "whole"
          : "nothing";
    return { permission, text, granted: share };
  });
}

/** What a plugin adds, as `plugins::adds`. */
export function addsOf(c: PluginInfo["contributes"]): string {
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

/** `kept` as the service lists it. */
const listed = (kept: Kept): PluginInfo => ({
  ...kept,
  adds: addsOf(kept.contributes),
  asks: asksOfGranted(kept.permissions, kept.granted),
});

/** A plugin as a review offers it, then as it is listed once installed. */
type Offer = { review: PluginReview; info: Kept };

/** The plugins of the mock service, and its answers to the plugin requests. */
export function mockPlugins(given?: Kept[]) {
  let plugins: Kept[] = (given ?? INSTALLED).map((p) => ({ ...p }));
  let problems = given ? [] : PROBLEMS;
  const offers = new Map<number, Offer>();
  let next = 1;
  const list = (): ServiceMessage => ({ type: "plugins", plugins: plugins.map(listed) });
  const failed = (message: string): ServiceMessage => ({ type: "plugin_failed", message });
  const changed = (id: string, change: (p: Kept) => Kept): ServiceMessage[] => {
    const found = plugins.find((p) => p.id === id);
    if (!found?.source)
      return [failed(`${id} was not installed by Hive: install it from its folder`)];
    plugins = plugins.map((p) => (p.id === id ? change(p) : p));
    return [list()];
  };
  /** The review of `info`, kept as an offer when it has no problem. */
  const offer = (info: Kept, bad: string[], update: PluginReview["update"]) => {
    const review: PluginReview = {
      review: next++,
      id: info.id,
      name: info.name,
      version: info.version,
      description: info.description,
      source: info.source as PluginReview["source"],
      adds: addsOf(info.contributes),
      asks: asksOf(info.permissions),
      problems: bad,
      update,
    };
    if (bad.length === 0) offers.set(review.review, { review, info });
    return { type: "plugin_review", review } as ServiceMessage;
  };
  return {
    /** What a new app is sent after the themes. */
    messages: (): ServiceMessage[] => [list(), { type: "plugin_problems", problems }],
    /** Whether plugin `id` is in use (switched on, usable, not stopped), as `Catalog::enabled`. */
    inUse: (id: string) =>
      plugins.some(
        (p) => p.id === id && p.enabled && p.usable && p.stopped === null && p.withdrawn === null,
      ),
    install(from: PluginFrom): ServiceMessage[] {
      if (from.kind === "git") {
        if (!from.url.startsWith("https://"))
          return [failed(`${from.url}: only https:// Git URLs are installed`)];
        const tag = from.ref ?? "v1.1.0";
        if (from.url === DOCKER_URL) {
          const docker = plugins.find((p) => p.id === "docker") as Kept;
          const asks = { ...docker.permissions, network: ["hub.docker.com"] };
          const info: Kept = {
            ...docker,
            version: tag.replace(/^v/, ""),
            source: { kind: "git", url: from.url, ref: tag, commit: "9b1e07d" },
            permissions: asks,
          };
          const update = {
            version: docker.version,
            asks: ["Connect to hub.docker.com"],
            drops: [],
            off: [],
          };
          return [offer(info, [], update)];
        }
        const name = from.url.split("/").at(-1) ?? "plugin";
        const source = { kind: "git" as const, url: from.url, ref: tag, commit: "0c4d2e8" };
        return [offer(newPlugin(name, source), [], null)];
      }
      if (from.path === "/missing") return [failed(`${from.path}: No such file or directory`)];
      const name = from.path.split("/").at(-1) || "plugin";
      if (name === EXAMPLE_FOLDER) {
        const { adds: _adds, asks: _asks, ...example } = MOCK_EXAMPLE.plugin;
        return [offer({ ...example, source: { kind: "folder", path: from.path } }, [], null)];
      }
      const bad = from.path.includes("bad")
        ? ["grammars/prisma.json: there is none, and hive-plugin.json names it"]
        : [];
      return [offer(newPlugin(name, { kind: "folder", path: from.path }), bad, null)];
    },
    confirm(review: number): ServiceMessage[] {
      const found = offers.get(review);
      offers.delete(review);
      if (!found) return [failed("This install is no longer waiting: start it again")];
      const { info } = found;
      const before = plugins.find((p) => p.id === info.id);
      const granted = before
        ? { ...before.granted, network: info.permissions.network }
        : info.permissions;
      const installed = { ...info, enabled: before?.enabled ?? true, granted };
      plugins = [...plugins.filter((p) => p.id !== info.id), installed].sort((a, b) =>
        a.id.localeCompare(b.id),
      );
      return [list()];
    },
    cancel(review: number) {
      offers.delete(review);
    },
    remove(id: string): ServiceMessage[] {
      if (!plugins.some((p) => p.id === id)) return [failed(`No plugin ${id}`)];
      plugins = plugins.filter((p) => p.id !== id);
      problems = problems.filter((p) => p.plugin !== id);
      return [list(), { type: "plugin_problems", problems }];
    },
    // Turned on again, one Hive turned off for its crashes may run (`Hosts::reset`).
    enable: (id: string, enabled: boolean) =>
      changed(id, (p) => ({ ...p, enabled, stopped: enabled ? null : p.stopped })),
    grant: (id: string, permission: PluginPermission, granted: boolean) =>
      changed(id, (p) => {
        const asked = p.permissions[permission];
        const empty = Array.isArray(asked) ? [] : false;
        return { ...p, granted: { ...p.granted, [permission]: granted ? asked : empty } };
      }),
    log: (id: string): ServiceMessage[] => [
      { type: "plugin_log", id, text: id === "docker" ? MOCK_PLUGIN_LOG : "" },
    ],
    updates(): ServiceMessage[] {
      const docker = plugins.find((p) => p.id === "docker" && p.version === "1.0.0");
      const updates = docker ? [{ id: "docker", url: DOCKER_URL, ref: "v1.1.0" }] : [];
      return [{ type: "plugin_updates", updates, problems: [] }];
    },
  };
}

/** A data-only plugin named `name` from `source`, asking nothing. */
function newPlugin(name: string, source: PluginInfo["source"]): Kept {
  return {
    id: name.toLowerCase().replace(/[^a-z0-9-]/g, "-"),
    name,
    version: "1.0.0",
    description: "",
    source,
    enabled: true,
    usable: true,
    permissions: NONE,
    granted: NONE,
    contributes: { ...COUNTS, grammars: 1, themes: 1 },
    commands: [],
    stopped: null,
    withdrawn: null,
    listed: false,
    views: [],
    status: [],
  };
}

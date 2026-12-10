import type {
  PluginCommand,
  PluginStatusInfo,
  PluginViewInfo,
  ServiceMessage,
  ShownView,
  StatusItem,
  TreeNode,
  ViewContent,
  ViewNode,
} from "../protocol";

// The mock `docker` plugin's views and status item (31.2h), as its code would render them and the
// service would check and send them: a panel of the worktree's Compose containers, a tab of
// their logs (opened by a command, which the app opens itself), and a status item with the
// running count whose click runs `restart`. Its actions change the containers and render the
// views again; `fail` fails, as a plugin's own error would.

/** Docker's commands: one its code runs, one that only opens its tab view. */
export const DOCKER_COMMANDS: PluginCommand[] = [
  { id: "restart", label: "Restart containers", view: null },
  { id: "show-logs", label: "Show logs", view: "logs" },
];

/** Docker's views: the rail's panel, and the logs' tab. */
export const DOCKER_VIEWS: PluginViewInfo[] = [
  { id: "containers", label: "Containers", icon: "box", place: "panel" },
  { id: "logs", label: "Logs", icon: "terminal", place: "tab" },
];

/** Docker's status item, on the status bar's right. */
export const DOCKER_STATUS: PluginStatusInfo[] = [{ id: "running", side: "right" }];

/** What its failing action says, as the service words a plugin's own error. */
export const DOCKER_FAILURE = "Docker: docker compose rm: permission denied";

type Container = { name: string; port: string; running: boolean };

/** `node` with `children`. */
const tree = (node: ViewNode, children: TreeNode[] = []): TreeNode => ({ ...node, children });

/** The fake service's side of docker's views: `later` sends, `inUse` says whether it may run. */
export function mockViews(later: (m: ServiceMessage) => void, inUse: () => boolean) {
  let containers: Container[] = [
    { name: "web", port: "8080", running: true },
    { name: "db", port: "5432", running: true },
    { name: "worker", port: "", running: false },
  ];
  let said: string | null = null;
  let shown: ShownView[] = [];
  const key = (p: ShownView) => JSON.stringify([p.plugin, p.view, p.host, p.worktree]);

  const row = (c: Container): TreeNode =>
    tree({
      kind: "row",
      label: c.name,
      detail: c.running ? "Up 2 hours" : "Exited (1) 5 minutes ago",
      icon: "box",
      badge: c.port || null,
      state: c.running ? "state.idle" : "state.error",
      actions: c.running
        ? [
            { id: `restart:${c.name}`, label: "Restart" },
            { id: `stop:${c.name}`, label: "Stop" },
          ]
        : [{ id: `start:${c.name}`, label: "Start" }],
    });

  const panel = (worktree: string | null): TreeNode[] => [
    tree({ kind: "section", title: `Compose: ${worktree?.split("/").at(-1) ?? "none"}` }, [
      tree({ kind: "list" }, containers.map(row)),
    ]),
    ...(said ? [tree({ kind: "text", text: said })] : []),
    tree({
      kind: "table",
      columns: ["Container", "Port"],
      rows: containers.map((c) => [c.name, c.port]),
    }),
    tree({
      kind: "markdown",
      text: "Read the **Compose** [docs](https://docs.docker.com/compose/).",
    }),
    tree({ kind: "progress", label: "Pulling images", value: 40 }),
    tree({ kind: "progress", label: "Waiting for the registry", value: null }),
    tree({ kind: "button", label: "Pull images", action: "pull", style: "primary" }),
    tree({ kind: "button", label: "Refresh", action: "refresh", style: "normal" }),
    tree({ kind: "button", label: "Remove stopped", action: "fail", style: "danger" }),
    tree({ kind: "section", title: "Volumes" }, [tree({ kind: "empty", message: "No volumes" })]),
  ];

  const logs = (): TreeNode[] => [
    tree({ kind: "section", title: "web" }, [
      tree({ kind: "text", text: "listening on :8080\nGET / 200 3 ms" }),
    ]),
  ];

  const status = (): StatusItem => {
    const up = containers.filter((c) => c.running).length;
    return {
      text: `${up} up`,
      icon: "box",
      tooltip: `${up} of ${containers.length} Compose containers running: click to restart them`,
      state: up === containers.length ? "state.idle" : "state.permission",
      command: "restart",
    };
  };

  const content = (p: ShownView): ViewContent => {
    if (p.plugin !== "docker" || !inUse())
      return {
        kind: "error",
        message: `No plugin in use has the view ${JSON.stringify(`${p.plugin}.${p.view}`)}`,
      };
    if (p.view === "containers") return { kind: "tree", nodes: panel(p.worktree) };
    if (p.view === "logs") return { kind: "tree", nodes: logs() };
    return { kind: "status", item: status() };
  };

  const send = (p: ShownView) => later({ type: "plugin_view", place: p, content: content(p) });
  /** Every place shown, rendered again (the containers changed). */
  const again = () => {
    for (const p of shown) send(p);
  };

  return {
    /** `show_plugin_views`: each place newly shown is rendered. */
    show(now: ShownView[]) {
      const before = new Set(shown.map(key));
      shown = now;
      for (const p of now) if (!before.has(key(p))) send(p);
    },
    /** `plugin_action`: the containers change, every view renders again; `fail` fails. */
    act(plugin: string, view: string, action: string) {
      if (action === "fail") {
        later({ type: "plugin_action_failed", plugin, view, message: DOCKER_FAILURE });
        return;
      }
      const [verb, name] = action.split(":");
      const set = (running: boolean) => {
        containers = containers.map((c) => (c.name === name ? { ...c, running } : c));
      };
      if (verb === "stop") set(false);
      if (verb === "start" || verb === "restart") set(true);
      said = verb === "pull" ? "Pulled 3 images" : name ? `${verb}: ${name}` : said;
      again();
    },
    /** Docker's `restart` (its status item's click): every container runs again. */
    restart() {
      containers = containers.map((c) => ({ ...c, running: true }));
      said = "Restarted every container";
      again();
    },
  };
}

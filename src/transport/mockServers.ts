import type { ServiceMessage, StoredServer } from "../protocol";

// The servers' store (38.21a) for the fake service: Hive's own four servers, TypeScript's
// installed in an older version. An install downloads in steps, a cancel stops it, a removal
// removes, each told by `stored_server`, as the service tells them.

/** How long each step of the fake download takes, in milliseconds. */
export const SERVER_STEP_MS = 300;
/** How many steps it has. */
const STEPS = 4;

const server = (plugin: string, name: string, version: string, bytes: number): StoredServer => ({
  plugin,
  name,
  offered: { version, bytes },
  installed: null,
  update: false,
  download: null,
  failed: null,
  left: 0,
  withdrawn: null,
});

/** The store at first, by plugin id. */
export const MOCK_SERVERS: StoredServer[] = [
  server("deno", "Deno", "2.9.10", 39_611_127),
  server("python", "ty", "1.5.0", 14_851_018),
  server("rust", "rust-analyzer", "2026-12-21", 14_555_362),
  {
    ...server("typescript", "TypeScript", "7.1.2", 10_658_185),
    installed: { version: "7.1.1", bytes: 30_100_000 },
    update: true,
  },
];

/** The fake store: each change goes to `tell`, each step of a download after `wait`'s time. */
export function mockServers(
  tell: (message: ServiceMessage) => void,
  wait: (step: () => void, ms: number) => unknown = setTimeout,
) {
  const servers = new Map(MOCK_SERVERS.map((s) => [s.plugin, s]));
  const failed = (message: string) => tell({ type: "plugin_failed", message });
  const change = (now: StoredServer) => {
    servers.set(now.plugin, now);
    tell({ type: "stored_server", server: now });
  };
  /** The server of `plugin`, or none, said as the service says it. */
  const known = (plugin: string) => {
    const found = servers.get(plugin);
    if (!found) failed(`No plugin ${JSON.stringify(plugin)} has a server to download`);
    return found;
  };
  /** The next step of the download `going`, unless it was cancelled or another one started. */
  const step = (plugin: string, going: StoredServer["download"], at: number) => {
    const now = servers.get(plugin);
    if (!going || !now?.offered || now.download !== going) return;
    if (at === STEPS) {
      const installed = { version: now.offered.version, bytes: now.offered.bytes * 3 };
      change({ ...now, installed, update: false, download: null });
      return;
    }
    const download = { ...going, received: Math.floor((going.size * at) / (STEPS - 1)) };
    change({ ...now, download });
    wait(() => step(plugin, download, at + 1), SERVER_STEP_MS);
  };
  return {
    all: () => [...servers.values()],
    of: (plugin: string) => servers.get(plugin),
    install(plugin: string) {
      const now = known(plugin);
      // One on its way is joined.
      if (!now?.offered || now.download) return;
      const download = { received: 0, size: now.offered.bytes };
      change({ ...now, download, failed: null });
      wait(() => step(plugin, download, 1), SERVER_STEP_MS);
    },
    cancel(plugin: string) {
      const now = servers.get(plugin);
      if (now?.download) change({ ...now, download: null });
    },
    remove(plugin: string) {
      const now = known(plugin);
      if (!now) return;
      if (!now.installed && !now.download) {
        failed(`${now.name} is not installed`);
        return;
      }
      change({ ...now, installed: null, update: false, download: null, failed: null });
    },
  };
}

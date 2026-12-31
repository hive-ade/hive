import type { ListedPlugin, ListRead, PluginList, ServiceMessage } from "../protocol";

// Hive's signed list of plugins (39.12f) for the fake service: one to install, one installed with
// an update that asks for more, one withdrawn, one that needs a newer Hive and one with no build
// for this computer. A read takes a step; an install, two.

/** How long each step takes, in milliseconds. */
export const LIST_STEP_MS = 300;

const plugin = (id: string, name: string, more: Partial<ListedPlugin>): ListedPlugin => ({
  id,
  name,
  version: "1.0.0",
  description: `${name} in Hive.`,
  authors: ["Hive"],
  kind: "language",
  languages: [id],
  bundled: false,
  notes: "The first version.",
  added: "2026-12-30",
  repository: null,
  tag: null,
  adds: "1 language",
  asks: [],
  server: null,
  refused: null,
  withdrawn: null,
  installed: null,
  listed: false,
  damaged: false,
  update: null,
  installing: false,
  failed: null,
  shown: `${id}-1`,
  ...more,
});

export const MOCK_LIST: PluginList = {
  serial: 12,
  made: "2026-12-30",
  old: false,
  reading: false,
  problem: null,
  plugins: [
    plugin("docker", "Docker", {
      kind: "tool",
      languages: [],
      version: "1.1.0",
      repository: "https://github.com/hive-ade/docker",
      tag: "v1.1.0",
      adds: "2 commands, 1 view, code",
      asks: ["run docker", "contact registry.hub.docker.com"],
      installed: "1.0.0",
      listed: true,
      update: { version: "1.1.0", asks: ["contact registry.hub.docker.com"], alone: true },
    }),
    plugin("elixir", "Elixir", { refused: "It needs a newer Hive" }),
    plugin("gleam", "Gleam", {
      installed: "1.0.0",
      listed: true,
      withdrawn:
        "Withdrawn from Hive's list on 2026-12-29: its server was replaced by another file",
      refused: "Withdrawn from Hive's list on 2026-12-29: its server was replaced by another file",
    }),
    plugin("nix", "Nix", { refused: "nil has no build for this computer" }),
    plugin("zig", "Zig", {
      server: {
        name: "zls",
        license: "MIT",
        home: "https://zigtools.org/zls",
        reads: false,
        offered: { version: "0.14.0", bytes: 4_120_554 },
        platforms: ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64"],
        unpacked: 13_400_000,
        needs: [{ program: "zig", name: "Zig", url: "https://ziglang.org/download", found: true }],
        mac: {
          name: "zls",
          path: "/opt/homebrew/bin/zls",
          version: null,
          settings: false,
        },
        setup: null,
      },
    }),
  ],
};

/** The fake list: each change goes to `tell`, each step after `wait`'s time. */
export function mockList(
  tell: (message: ServiceMessage) => void,
  wait: (step: () => void, ms: number) => unknown = setTimeout,
) {
  let list = MOCK_LIST;
  /** The installs on their way, as each page was when it began. */
  let going: ListedPlugin[] = [];
  const change = (now: ListedPlugin) => {
    const plugins = list.plugins.map((other) => (other.id === now.id ? now : other));
    list = { ...list, plugins };
    tell({ type: "listed_plugin", plugin: now });
  };
  const failed = (now: ListedPlugin, message: string) =>
    change({ ...now, installing: false, failed: { kind: "other", message } });
  return {
    read(why: ListRead) {
      tell({ type: "plugin_list", list });
      // Read less than an hour ago: only "Try again" reads it.
      if (why === "opened" || list.reading) return;
      list = { ...list, reading: true };
      tell({ type: "plugin_list", list });
      wait(() => {
        list = { ...list, reading: false };
        tell({ type: "plugin_list", list });
      }, LIST_STEP_MS);
    },
    install(id: string, shown: string) {
      const now = list.plugins.find((other) => other.id === id);
      if (!now) {
        tell({ type: "plugin_failed", message: `No plugin ${JSON.stringify(id)} in Hive's list` });
        return;
      }
      // One on its way is joined.
      if (now.installing) return;
      const begun = { ...now, installing: true, failed: null };
      going.push(begun);
      change(begun);
      wait(() => {
        // Cancelled since.
        if (!going.includes(begun)) return;
        going = going.filter((other) => other !== begun);
        if (now.refused) return failed(now, `${now.refused}.`);
        if (now.shown !== shown) {
          return failed(
            now,
            `${now.name} is not what its page showed any more: look at it again, then install it.`,
          );
        }
        change({
          ...begun,
          installing: false,
          installed: now.version,
          listed: true,
          damaged: false,
          update: null,
        });
      }, LIST_STEP_MS);
    },
    cancel(id: string) {
      const begun = going.find((other) => other.id === id);
      if (!begun) return;
      going = going.filter((other) => other !== begun);
      change({ ...begun, installing: false });
    },
  };
}

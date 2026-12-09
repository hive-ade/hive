import type { PluginCommand, PluginInfo } from "../src/protocol";

const none = { files: false, network: [], process: [], agents: false, notify: false };

/**
 * A plugin of the service's list (31.2a) with `commands` (31.2d): in use (enabled, usable and
 * not stopped, 31.2f) unless `state` says otherwise.
 */
export function pluginInfo(
  id: string,
  name: string,
  commands: PluginCommand[],
  state: { enabled?: boolean; usable?: boolean; stopped?: string } = {},
): PluginInfo {
  return {
    id,
    name,
    version: "1.0.0",
    description: "",
    source: { kind: "folder", path: `/src/${id}` },
    enabled: state.enabled ?? true,
    usable: state.usable ?? true,
    permissions: none,
    granted: none,
    contributes: {
      grammars: 0,
      themes: 0,
      servers: 0,
      commands: commands.length,
      views: 0,
      status: 0,
      layout: 0,
      settings: 0,
      code: true,
    },
    adds: commands.length === 1 ? "1 command, code" : `${commands.length} commands, code`,
    asks: [],
    commands,
    stopped: state.stopped ?? null,
  };
}

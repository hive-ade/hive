import type { PluginFrom } from "./protocol";
import { useHive } from "./store";
import { transport } from "./transport";

// The requests about plugins as a whole, from Settings → Plugins (31.2i) and the palette.

/** Asks the service for the install dialog of `from`; the answer opens it. */
export function installPlugin(from: PluginFrom): void {
  useHive.setState((s) => ({ plugins: { ...s.plugins, waiting: "install", error: null } }));
  transport.installPlugin(from).catch(() => stopWaiting());
}

/** A request whose answer will not come (the command failed, already shown). */
export const stopWaiting = () =>
  useHive.setState((s) => ({ plugins: { ...s.plugins, waiting: null } }));

/** Asks each Git plugin for a newer tag (also the palette's "Plugins: Check for updates"). */
export function checkUpdates(): void {
  useHive.setState((s) => ({ plugins: { ...s.plugins, waiting: "updates", error: null } }));
  transport.checkPluginUpdates().catch(() => stopWaiting());
}

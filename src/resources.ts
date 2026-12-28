import type { ProcessUse } from "./protocol";
import { openModal, useHive } from "./store";

// The CPU and memory dialog (37.7): the service measures (`hive::resources`), this only shows it.

/** Opens it on `host` (null: this Mac's), the terminal of `agent` (its key) unfolded. */
export function openResources(host: string | null, agent: string | null = null): void {
  useHive.setState({ resources: { host, agent, sent: null, ending: {} } });
  openModal("resources");
}

/** What names one process: a pid is given again once its process is gone, its start is not. */
export const processKey = (p: Pick<ProcessUse, "pid" | "started">): string =>
  `${p.pid} ${p.started}`;

/** CPU in thousandths of a core as text; "measuring" while it is not known, never a false 0. */
export function cpuText(cpu: number | null): string {
  if (cpu === null) return "measuring";
  return cpu > 0 && cpu < 100 ? `${(cpu / 10).toFixed(1)}%` : `${Math.round(cpu / 10)}%`;
}

const MB = 1024 * 1024;
/** Bytes as text, as Activity Monitor writes them (a GB is 1024 MB). */
export function memoryText(bytes: number): string {
  if (bytes < MB) return "<1 MB";
  const mb = Math.round(bytes / MB);
  return mb < 1024 ? `${mb} MB` : `${(mb / 1024).toFixed(1)} GB`;
}

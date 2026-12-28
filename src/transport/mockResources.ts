import type { ProcessUse, Resources, ServiceMessage, TerminalUse } from "../protocol";
import type { Transport } from "./index";

// The fake service's CPU and memory (37.7), as `hive::resources`.

/** How long between two samples, the first two and the rest (`daemon::resources`). */
const SECOND_MS = 500;
const EVERY_MS = 2000;
const MB = 1024 * 1024;

type Open = Pick<TerminalUse, "id" | "cwd" | "agent" | "worktree">;
/** A process that uses `cpu` once measured. */
type Fake = ProcessUse & { cpu: number };

const process = (pid: number, name: string, cpu: number, mb: number): Fake => ({
  pid,
  started: pid * 10,
  name,
  cpu,
  memory: mb * MB,
});

/** The processes of terminal `id`: its shell and, in an agent's, claude with a server and a dev server. */
const running = (id: number, agent: boolean) => [
  ...(agent
    ? [
        process(1000 * id + 2, "claude", 640 + id, 412),
        process(1000 * id + 4, "node vite", 221, 1180),
        process(1000 * id + 3, "node server-github", 12, 96),
      ]
    : []),
  process(1000 * id + 1, "fish", 0, 9),
];

/** What the fake closed terminals left: one that ends, and one the system does not let end. */
export const MOCK_LEFT = [
  { ...process(4201, "node vite", 35, 268), at: "/home/user/projects/shop", below: ["esbuild"] },
  { ...process(4207, "postgres", 4, 41), at: null, below: [] },
];
export const MOCK_REFUSED = "The system refused: Operation not permitted (os error 1)";

/** `later` sends an answer; `terminals` are those open now. */
export function mockResources(later: (message: ServiceMessage) => void, terminals: () => Open[]) {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let left = MOCK_LEFT;
  const send = (samples: number) => {
    /** CPU is known from the second sample on. */
    const seen = ({ cpu, ...p }: Fake): ProcessUse => ({ ...p, cpu: samples > 0 ? cpu : null });
    const sum = (of: ProcessUse[]) => ({
      cpu: samples > 0 ? of.reduce((all, p) => all + (p.cpu ?? 0), 0) : null,
      memory: of.reduce((all, p) => all + p.memory, 0),
    });
    const used = terminals().map((t): TerminalUse => {
      const processes = running(t.id, t.agent !== null).map(seen);
      return { ...t, opener: null, ...sum(processes), processes, more: 0 };
    });
    const resources: Resources = {
      available: true,
      memory: "footprint",
      terminals: used.sort((a, b) => b.memory - a.memory),
      left: left.map(({ at, below, ...p }) => ({
        ...seen(p),
        cwd: at ?? "/",
        worktree: at,
        below,
        below_more: 0,
      })),
      left_more: 0,
    };
    later({ type: "resources", ...resources });
    timer = setTimeout(send, samples === 0 ? SECOND_MS : EVERY_MS, samples + 1);
  };
  return {
    async watchResources() {
      clearTimeout(timer);
      send(0);
    },
    async unwatchResources() {
      clearTimeout(timer);
    },
    async endProcess(pid, started) {
      const error = pid === 4207 ? MOCK_REFUSED : null;
      if (!error) left = left.filter((p) => p.pid !== pid || p.started !== started);
      later({ type: "process_ended", pid, started, error });
    },
  } satisfies Pick<Transport, "watchResources" | "unwatchResources" | "endProcess">;
}

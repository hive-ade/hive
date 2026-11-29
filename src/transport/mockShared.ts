import { MOCK_SHARED_REPO, MOCK_TEAMMATE } from "./mockHosts";

// The shared terminals of the teammate's Hive the mock joins (29.14, spike §5): what its
// service will list in `terminals {…}` once 29.14 adds the message. Not wired into `mock.ts`
// yet (29.13 is changing it): 29.14 serves these from there.

/** One terminal of a shared space, as a watcher's app is told of it. */
export type SharedTerminal = {
  /** The service-wide terminal id. */
  id: number;
  /** Who opened it, and who types in it now (display names). */
  opener: string;
  driver: string;
  /** The worktree it runs in, and its folder. */
  worktree: string;
  cwd: string;
  /** The PTY's size: the driver's (D29.7). */
  cols: number;
  rows: number;
};

/** The teammate's shared repository (`mockHosts.ts`, where alice's Hive serves it, 29.13c). */
export { MOCK_SHARED_REPO };

/** Bob, a second teammate of the shared Hive, a collaborator who drives one terminal. */
export const MOCK_COLLABORATOR = "bob";

/**
 * The shared terminals: one the teammate opened and drives at 120×40, one they opened and
 * handed over to Bob, at his 80×24.
 */
export const MOCK_SHARED_TERMINALS: readonly SharedTerminal[] = [
  {
    id: 101,
    opener: MOCK_TEAMMATE,
    driver: MOCK_TEAMMATE,
    worktree: MOCK_SHARED_REPO,
    cwd: MOCK_SHARED_REPO,
    cols: 120,
    rows: 40,
  },
  {
    id: 102,
    opener: MOCK_TEAMMATE,
    driver: MOCK_COLLABORATOR,
    worktree: `${MOCK_SHARED_REPO}/.claude/worktrees/login`,
    cwd: `${MOCK_SHARED_REPO}/.claude/worktrees/login/src`,
    cols: 80,
    rows: 24,
  },
];

/**
 * What a watched terminal of the mock has printed: the owner's prompt, whoever drives (every
 * shared terminal runs as the owner, D29.2), and a line per row.
 */
export function mockSharedOutput(terminal: SharedTerminal): string {
  const prompt = `${MOCK_TEAMMATE}@shared ${terminal.cwd} % `;
  return `${prompt}claude\r\n${"Working…\r\n".repeat(terminal.rows - 2)}`;
}

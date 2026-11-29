import type { SharedTerminal } from "../protocol";

/**
 * The one teammate whose Hive the fake joins (29.12, `mockHosts.ts`): joining `alice` on any host
 * links, and lists these terminals; anyone else's refuses the user, who is not on their list.
 */
export const MOCK_TEAMMATE = "alice";

// The shared terminals of the teammate's Hive the mock joins (29.14, spike §5): what its
// service will list in `terminals {…}` once 29.14 adds the message. Not wired into `mock.ts`
// yet (29.13 is changing it): 29.14 serves these from there.

export type { SharedTerminal };

/** The teammate's shared repository. */
export const MOCK_SHARED_REPO = `/home/${MOCK_TEAMMATE}/web`;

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
    opener_name: "Alice",
    driver: MOCK_TEAMMATE,
    driver_name: "Alice",
    worktree: MOCK_SHARED_REPO,
    cwd: MOCK_SHARED_REPO,
    cols: 120,
    rows: 40,
    account: "Default",
  },
  {
    id: 102,
    opener: MOCK_TEAMMATE,
    opener_name: "Alice",
    driver: MOCK_COLLABORATOR,
    driver_name: "Bob",
    worktree: `${MOCK_SHARED_REPO}/.claude/worktrees/login`,
    cwd: `${MOCK_SHARED_REPO}/.claude/worktrees/login/src`,
    cols: 80,
    rows: 24,
    account: "Default",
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

import { expect, test } from "bun:test";
import { MOCK_TEAMMATE } from "./mockHosts";
import {
  MOCK_COLLABORATOR,
  MOCK_SHARED_REPO,
  MOCK_SHARED_TERMINALS,
  mockSharedOutput,
  type SharedTerminal,
} from "./mockShared";

test("the shared terminals: one the teammate drives, one handed over to Bob, at each driver's size", () => {
  expect(MOCK_SHARED_REPO).toBe("/home/alice/web");
  const shown = MOCK_SHARED_TERMINALS.map((t) => [t.id, t.opener, t.driver, t.cols, t.rows]);
  expect(shown).toEqual([
    [101, MOCK_TEAMMATE, MOCK_TEAMMATE, 120, 40],
    [102, MOCK_TEAMMATE, MOCK_COLLABORATOR, 80, 24],
  ]);
  // Each runs in its worktree, under the shared repository.
  for (const t of MOCK_SHARED_TERMINALS) {
    expect(t.worktree?.startsWith(MOCK_SHARED_REPO)).toBe(true);
    expect(t.cwd.startsWith(t.worktree ?? "")).toBe(true);
  }
});

test("a shared terminal's output fills its rows but the last, under the owner's prompt, whoever drives (D29.2)", () => {
  const bob = MOCK_SHARED_TERMINALS[1] as SharedTerminal;
  const lines = mockSharedOutput(bob).split("\r\n");
  expect(lines[0]).toBe("alice@shared /home/alice/web/.claude/worktrees/login/src % claude");
  // The prompt line, a line per row but the last two, and the cursor's empty one.
  expect(lines).toHaveLength(24);
  expect(lines.slice(1, -1).every((line) => line === "Working…")).toBe(true);
  expect(lines.at(-1)).toBe("");
});

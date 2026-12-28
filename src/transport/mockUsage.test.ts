import { expect, test } from "bun:test";
import type { Project, ServiceMessage, UsageHistory } from "../protocol";
import { addTokens, MOCK_REMOVED, mockUsage, NO_TOKENS } from "./mockUsage";

const worktree = (path: string, name: string) => ({ path, name });
const project = (id: string, more: object = {}) =>
  ({
    id,
    name: id.slice(1),
    path: id,
    group: false,
    worktrees: [worktree(id, "main"), worktree(`${id}/w`, "w")],
    ...more,
  }) as unknown as Project;

const day = (n: number) => n * 86_400_000;

test("the days' sum is the projects', and the first count comes in two answers", () => {
  const sent: ServiceMessage[] = [];
  const usage = mockUsage((m) => void sent.push(m));
  const of = { projects: [project("/a"), project("/b"), project("/g", { group: true })] };
  const from = Array.from({ length: 8 }, (_, i) => day(20_000 + i));
  usage(from, false, { ...of, account: "Work", accounts: 2 });
  const answers = sent.map((m) => m as unknown as UsageHistory);
  expect(answers.map((a) => a.counting !== null)).toEqual([true, false]);
  expect(answers.map((a) => a.projects.length)).toEqual([1, 2]);
  for (const answer of answers) {
    const days = answer.days.map((d) => d.tokens).reduce(addTokens, NO_TOKENS);
    const projects = answer.projects.map((p) => p.tokens).reduce(addTokens, NO_TOKENS);
    expect(days).toEqual(projects);
    expect(answer.days).toHaveLength(7);
    expect(answer).toMatchObject({ account: "Work", accounts: 2, all_accounts: false });
  }
  const removed = answers[1]?.projects.flatMap((p) => p.worktrees.filter((w) => w.removed));
  expect(removed?.map((w) => w.name)).toEqual([MOCK_REMOVED]);
  sent.length = 0;
  usage(from, true, { ...of, account: "Work", accounts: 2 });
  expect(sent).toHaveLength(1);
  const all = sent[0] as unknown as UsageHistory;
  expect(all.projects[0]?.tokens.input).toBe(2 * (answers[1]?.projects[0]?.tokens.input ?? 0));
});

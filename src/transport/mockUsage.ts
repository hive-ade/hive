import type {
  Project,
  ServiceMessage,
  UsageHistory,
  UsageModel,
  UsageProject,
  UsageTokens,
} from "../protocol";

// The fake service's token usage (37.10), as `hive::usage_history`: made-up counts, the same for
// the same days, so a day's sum is always the projects' one.

const DAY = 86_400_000;

export const NO_TOKENS: UsageTokens = { input: 0, output: 0, cache_read: 0, cache_written: 0 };

export const addTokens = (a: UsageTokens, b: UsageTokens): UsageTokens => ({
  input: a.input + b.input,
  output: a.output + b.output,
  cache_read: a.cache_read + b.cache_read,
  cache_written: a.cache_written + b.cache_written,
});

const sum = (all: UsageTokens[]) => all.reduce(addTokens, NO_TOKENS);
const weight = (t: UsageTokens) => t.input + t.output + t.cache_read + t.cache_written;
const most = <T extends { tokens: UsageTokens }>(rows: T[]) =>
  rows.sort((a, b) => weight(b.tokens) - weight(a.tokens));

/** How many days back the fake logs go, as Claude Code keeps its own. */
const LOGS = 30;

/** What the `n`th worktree's model used on the day `day` (days since 1970): none on some. */
function used(day: number, n: number, times: number): UsageTokens {
  const much = day % 7 === 3 ? 0 : ((day * 5 + n * 3) % 11) * times;
  return {
    input: much * 210,
    output: much * 6_130,
    cache_read: much * 1_204_000,
    cache_written: much * 48_700,
  };
}

/** The worktree of the first project that is not there any more. */
export const MOCK_REMOVED = "old-spike";

type Of = { projects: Project[]; account: string; accounts: number };

/** Answers `get_usage_history`: the first time with half the logs counted, then with all. */
export function mockUsage(later: (message: ServiceMessage) => void) {
  let counted = false;
  return (from: number[], all: boolean, { projects, account, accounts }: Of) => {
    const starts = from.slice(0, -1);
    const known = (from.at(-1) ?? 0) - LOGS * DAY;
    const answer = (half: boolean): UsageHistory => {
      const days = starts.map((from_ms) => ({ from_ms, tokens: NO_TOKENS }));
      let n = 0;
      const row = (path: string, name: string, removed: boolean, models: string[]) => {
        const by = models.map((model): UsageModel => {
          n += 1;
          const each = starts.map((ms) =>
            ms < known ? NO_TOKENS : used(Math.floor(ms / DAY), n, all ? 2 : 1),
          );
          each.forEach((tokens, i) => {
            const day = days[i];
            if (day) day.tokens = addTokens(day.tokens, tokens);
          });
          return { model, tokens: sum(each) };
        });
        return { path, name, removed, models: most(by), tokens: sum(by.map((m) => m.tokens)) };
      };
      const rows = projects
        .filter((p) => !p.group && !(half && p !== projects[0]))
        .map((p, i): UsageProject => {
          const worktrees = p.worktrees.map((w, at) =>
            row(w.path, w.name, false, at ? ["claude-opus-5-5"] : ["claude-sonnet-5"]),
          );
          if (i === 0) {
            const gone = `${p.path}/.claude/worktrees/${MOCK_REMOVED}`;
            worktrees.push(row(gone, MOCK_REMOVED, true, ["claude-opus-5-5", "claude-haiku-4-5"]));
          }
          const models = new Map<string | null, UsageTokens>();
          for (const m of worktrees.flatMap((w) => w.models)) {
            models.set(m.model, addTokens(models.get(m.model) ?? NO_TOKENS, m.tokens));
          }
          return {
            id: p.id,
            name: p.name,
            tokens: sum(worktrees.map((w) => w.tokens)),
            models: most([...models].map(([model, tokens]) => ({ model, tokens }))),
            worktrees: most(worktrees),
            others: null,
          };
        });
      return {
        days,
        all_accounts: all,
        account,
        accounts,
        projects: most(rows.filter((r) => weight(r.tokens) > 0)),
        since_ms: known,
        missing_ms: null,
        counting: half ? { done: 40 << 20, total: 100 << 20 } : null,
        error: null,
      };
    };
    if (!counted) later({ type: "usage_history", ...answer(true) });
    counted = true;
    later({ type: "usage_history", ...answer(false) });
  };
}

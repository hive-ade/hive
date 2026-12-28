import type { AlertRule } from "./protocol";

// The user's own alert rules (37.9) as Settings shows them. The service reads, checks and
// evaluates them (#37); here is only how one reads and what the form offers.

/** The most rules the service reads. */
export const MAX_RULES = 32;

/** Each kind of rule: what the form offers it as, and the name a new one starts with. */
export const WHEN: Record<AlertRule["when"], { choice: string; name: string }> = {
  file: { choice: "wants to read or change a file", name: "File" },
  command: { choice: "wants to run a command", name: "Command" },
  context: { choice: "fills its context", name: "Context" },
  failures: { choice: "fails several calls in a row", name: "Failures" },
  stuck: { choice: "looks stuck", name: "Stuck" },
};

/** What meets `rule`, in one line: "Wants to read or change .env". */
export function ruleLine(rule: AlertRule): string {
  switch (rule.when) {
    case "file":
      return `Wants to read or change ${rule.pattern}`;
    case "command":
      return `Wants to run a command with “${rule.text}”`;
    case "context":
      return `Context above ${rule.percent}%`;
    case "failures":
      return `${rule.count} failed calls in a row`;
    case "stuck":
      return "Looks stuck";
  }
}

/** How `rule` tells the user, besides the bell. */
export function ruleTells(rule: AlertRule): string {
  const ways = [rule.tone && "tone", rule.notify && "notification"].filter(Boolean);
  return ways.join(", ") || "bell only";
}

/**
 * A rule as the settings hold it: `value` as written, and the `rule` it is, or the `problem` it is
 * skipped for, as the service says it.
 */
export type ListedRule =
  { value: unknown; rule: AlertRule } | { value: unknown; rule: null; problem: string };

/** The rules' key in the settings, where each of the service's problems of them starts. */
const KEY = "agents.alert_rules";
/** Whether a problem of the settings is the alert rules', not the keymap's. */
export const ofRules = (problem: string) => problem.startsWith(KEY);

/** The rules of the settings, which may be written by hand; null when they are no list. */
export function listRules(rules: unknown, problems: string[]): ListedRule[] | null {
  if (!Array.isArray(rules)) return null;
  return rules.map((value: unknown, i): ListedRule => {
    const start = `${KEY}[${i}]: `;
    const told = problems.find((p) => p.startsWith(start))?.slice(start.length);
    const problem = told ?? (i < MAX_RULES ? undefined : `past the first ${MAX_RULES}`);
    // One the service says nothing against is a rule.
    return problem === undefined
      ? { value, rule: value as AlertRule }
      : { value, rule: null, problem };
  });
}

/** `name`, numbered when one of `names` is it: "Command 2". */
export function freeName(name: string, names: string[]): string {
  const taken = new Set(names.map((n) => n.toLowerCase()));
  let free = name;
  for (let n = 2; taken.has(free.toLowerCase()); n++) free = `${name} ${n}`;
  return free;
}

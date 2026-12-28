import type { AlertRule } from "../protocol";

// The alert rules' problems as the service says them (37.9, `crates/hive/src/rules.rs`), for the
// mock: the ones a user meets in Settings, not every one.

/** What each kind needs besides its name. */
const NEEDS: Record<AlertRule["when"], string | null> = {
  file: "pattern",
  command: "text",
  context: "percent",
  failures: "count",
  stuck: null,
};

/** What is wrong with each rule, by its place; "" with none. */
function wrongs(rules: unknown[]): string[] {
  const names = new Set<string>();
  return rules.map((value) => {
    const rule = (value ?? {}) as Record<string, unknown>;
    if (typeof rule.name !== "string" || !rule.name.trim()) return "needs a `name`";
    if (!Object.hasOwn(NEEDS, String(rule.when))) {
      return 'needs a `when`: "file", "command", "context", "failures" or "stuck"';
    }
    const key = NEEDS[rule.when as AlertRule["when"]];
    if (key && !rule[key]) return `needs a \`${key}\``;
    if (String(rule.pattern ?? "").includes("..")) return "`pattern` must not hold `..`";
    const name = rule.name.trim().toLowerCase();
    if (names.has(name)) return "has the name of another one";
    names.add(name);
    return "";
  });
}

/** The problems of the settings' alert rules, a line each. */
export function ruleProblems(rules: unknown): string[] {
  if (!Array.isArray(rules)) return ["agents.alert_rules: it is not a list of rules"];
  return wrongs(rules).flatMap((wrong, i) => (wrong ? [`agents.alert_rules[${i}]: ${wrong}`] : []));
}

/** Why `next` may not replace `now`: a rule that is wrong and was not there, wrong, before. */
export function refusedRule(next: unknown, now: unknown): string | null {
  if (!Array.isArray(next)) return null;
  const before = Array.isArray(now) ? now : [];
  const was = wrongs(before);
  const kept = before.filter((_, i) => was[i]).map((rule) => JSON.stringify(rule));
  const at = wrongs(next).findIndex((w, i) => w && !kept.includes(JSON.stringify(next[i])));
  return at < 0 ? null : `The alert rule ${wrongs(next)[at]}`;
}

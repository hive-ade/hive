import { expect, test } from "bun:test";
import { refusedRule, ruleProblems } from "./mockRules";

const stuck = { name: "Stuck", when: "stuck" };
const bad = { name: "Bad", when: "file" };

test("says what is wrong with each rule in the service's words", () => {
  expect(ruleProblems([])).toEqual([]);
  expect(ruleProblems("all")).toEqual(["agents.alert_rules: it is not a list of rules"]);
  const rules = [
    stuck,
    null,
    { name: " ", when: "stuck" },
    { name: "a", when: "soon" },
    bad,
    { name: "b", when: "file", pattern: "../x" },
    { name: " stuck", when: "context", percent: 80 },
    { name: "c", when: "command", text: "make" },
  ];
  expect(ruleProblems(rules)).toEqual([
    "agents.alert_rules[1]: needs a `name`",
    "agents.alert_rules[2]: needs a `name`",
    'agents.alert_rules[3]: needs a `when`: "file", "command", "context", "failures" or "stuck"',
    "agents.alert_rules[4]: needs a `pattern`",
    "agents.alert_rules[5]: `pattern` must not hold `..`",
    "agents.alert_rules[6]: has the name of another one",
  ]);
});

test("refuses a new rule that is wrong, never one that already was", () => {
  expect(refusedRule([stuck, bad], [bad])).toBeNull();
  expect(refusedRule([stuck], "all")).toBeNull();
  expect(refusedRule("all", "all")).toBeNull();
  expect(refusedRule([stuck, bad], [stuck])).toBe("The alert rule needs a `pattern`");
  expect(refusedRule([stuck, stuck], [stuck])).toBe("The alert rule has the name of another one");
});

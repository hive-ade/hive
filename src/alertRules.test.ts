import { expect, test } from "bun:test";
import { freeName, listRules, MAX_RULES, ofRules, ruleLine, ruleTells } from "./alertRules";
import type { AlertRule } from "./protocol";

const stuck: AlertRule = { name: "Stuck", when: "stuck" };

test("a rule reads in one line, as what the agent wants or how it is", () => {
  const rules: AlertRule[] = [
    { name: "a", when: "file", pattern: "infra/" },
    { name: "b", when: "command", text: "terraform apply" },
    { name: "c", when: "context", percent: 80 },
    { name: "d", when: "failures", count: 3 },
    stuck,
  ];
  expect(rules.map(ruleLine)).toEqual([
    "Wants to read or change infra/",
    "Wants to run a command with “terraform apply”",
    "Context above 80%",
    "3 failed calls in a row",
    "Looks stuck",
  ]);
});

test("a rule says how it tells besides the bell", () => {
  const tells = [
    {},
    { tone: true },
    { notify: true },
    { tone: true, notify: true },
    { tone: false },
  ].map((ways) => ruleTells({ ...stuck, ...ways }));
  expect(tells).toEqual(["bell only", "tone", "notification", "tone, notification", "bell only"]);
});

test("each rule comes with why the service skips it, by its place", () => {
  const bad = { name: 3 };
  const problems = ["keymap: x", "agents.alert_rules[1]: needs a `name`"];
  expect(listRules([stuck, bad], problems)).toEqual([
    { value: stuck, rule: stuck },
    { value: bad, rule: null, problem: "needs a `name`" },
  ]);
  expect(problems.map(ofRules)).toEqual([false, true]);
  // `[1]` is not `[11]`.
  const many = Array(MAX_RULES + 1).fill(stuck);
  const listed = listRules(many, ["agents.alert_rules[11]: x"]) ?? [];
  expect(listed.flatMap((r, i) => ("problem" in r ? [[i, r.problem]] : []))).toEqual([
    [11, "x"],
    [MAX_RULES, "past the first 32"],
  ]);
  expect(listRules("all", [])).toBeNull();
  expect(listRules([], [])).toEqual([]);
});

test("a new rule's name is numbered past the ones taken", () => {
  expect(freeName("File", [])).toBe("File");
  expect(freeName("File", ["file", "Command"])).toBe("File 2");
  expect(freeName("File", ["File", "FILE 2"])).toBe("File 3");
});

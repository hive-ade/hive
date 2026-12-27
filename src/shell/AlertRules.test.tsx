import { afterEach, beforeAll, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { detachAfterAll } from "../../test/transport";
import type { AlertRule } from "../protocol";
import { apply } from "../reduce";
import { DEFAULT_SETTINGS, initialState, useHive } from "../store";
import { transport } from "../transport";
import { ruleProblems } from "../transport/mockRules";
import { AlertRules } from "./AlertRules";

detachAfterAll();

beforeAll(async () => {
  // The mock service keeps the settings and answers with them.
  await transport.connect(apply);
  await new Promise((resolve) => setTimeout(resolve, 0));
});

afterEach(async () => {
  cleanup();
  await transport.setSettings(DEFAULT_SETTINGS);
  await new Promise((resolve) => setTimeout(resolve, 0));
  useHive.setState(initialState, true);
});

/** The rules part, with `rules` in the service's settings, whatever they are. */
async function shown(rules: unknown) {
  const settings = structuredClone(DEFAULT_SETTINGS);
  settings.agents.alert_rules = rules as AlertRule[];
  // As if written by hand: no check of the mock's keeps them out.
  act(() => apply({ type: "settings", settings, problems: ruleProblems(rules) }));
  render(
    <>
      <span id="rules">Alert rules</span>
      <AlertRules labelledBy="rules" />
    </>,
  );
}

const rules = () => useHive.getState().settings.agents.alert_rules;
const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
const field = (name: string | RegExp) => screen.getByLabelText(name) as HTMLInputElement;
const type = (name: string | RegExp, value: string) =>
  fireEvent.change(field(name), { target: { value } });
const pick = (kind: string) => {
  fireEvent.mouseDown(screen.getByRole("combobox", { name: "When an agent" }));
  fireEvent.click(screen.getByRole("option", { name: kind }));
};
/** The focus comes once what had it is gone. */
const focused = (name: string) => waitFor(() => expect(document.activeElement).toBe(button(name)));
const lines = () => [...document.querySelectorAll(".alert-rule-text")].map((e) => e.textContent);

const env: AlertRule = { name: "Secrets", when: "file", pattern: ".env", notify: true };
const apply_: AlertRule = { name: "Infra", when: "command", text: "terraform apply", tone: true };

test("with no rule it says so and offers one; the first is added from its form", async () => {
  await shown([]);
  expect(document.querySelector(".alert-rules-none")?.textContent).toStartWith("No rules.");
  expect(screen.queryByRole("list")).toBeNull();
  fireEvent.click(button("Add a rule"));
  expect(document.querySelector(".alert-rules-none")).toBeNull();
  // The form takes the focus, on what comes first.
  const when = screen.getByRole("combobox", { name: "When an agent" });
  expect(document.activeElement).toBe(when);
  expect(screen.queryByRole("button", { name: "Add a rule" })).toBeNull();
  expect([field(/^Name/).value, button("Add").disabled]).toEqual(["File", true]);
  type("File", "  .env ");
  expect(button("Add").disabled).toBe(false);
  fireEvent.click(button("Add"));
  await waitFor(() => expect(lines()).toEqual(["FileWants to read or change .env · notification"]));
  expect(rules()).toEqual([
    { name: "File", on: true, when: "file", pattern: ".env", tone: false, notify: true },
  ]);
  expect(screen.queryByRole("form")).toBeNull();
  await focused("Add a rule");
});

test("each kind asks for what it needs, and its name follows until the user writes one", async () => {
  await shown([env, { name: "context", when: "stuck" }]);
  fireEvent.click(button("Add a rule"));
  const add = async (kind: string, fill: () => void) => {
    pick(kind);
    fill();
    fireEvent.click(button("Add"));
    await waitFor(() => expect(screen.queryByRole("form")).toBeNull());
    fireEvent.click(button("Add a rule"));
    return rules().at(-1);
  };
  const told = { on: true, tone: false, notify: true };
  pick("wants to run a command");
  expect(button("Add").disabled).toBe(true);
  const command = await add("wants to run a command", () => type("Text in the command", " make "));
  expect(command).toEqual({ ...told, name: "Command", when: "command", text: "make" });
  const context = await add("fills its context", () => {
    // Its name is taken, whatever its case.
    expect(field(/^Name/).value).toBe("Context 2");
    for (const wrong of ["9", "100", "50.5", ""]) {
      type(/^Above/, wrong);
      expect(button("Add").disabled).toBe(true);
    }
    type(/^Above/, "99");
  });
  expect(context).toEqual({ ...told, name: "Context 2", when: "context", percent: 99 });
  const failures = await add("fails several calls in a row", () => {
    for (const wrong of ["1", "51"]) {
      type(/^Failed calls/, wrong);
      expect(button("Add").disabled).toBe(true);
    }
    type(/^Failed calls/, "2");
  });
  expect(failures).toEqual({ ...told, name: "Failures", when: "failures", count: 2 });
  const stuck = await add("looks stuck", () => {
    type(/^Name/, " ");
    expect(button("Add").disabled).toBe(true);
    type(/^Name/, " Lost ");
    fireEvent.click(field("Play the alert tone"));
    fireEvent.click(field("Show a notification"));
  });
  expect(stuck).toEqual({ name: "Lost", on: true, when: "stuck", tone: true, notify: false });
  // A name written stays when another kind is looked at.
  type(/^Name/, "Mine");
  pick("looks stuck");
  expect(field(/^Name/).value).toBe("Mine");
});

test("a rule is edited in its place, turned off and on, and cancelled without a change", async () => {
  await shown([env, { ...apply_, on: false }]);
  expect(lines()).toEqual([
    "SecretsWants to read or change .env · notification",
    "InfraWants to run a command with “terraform apply” · tone",
  ]);
  expect([field("Secrets").checked, field("Infra").checked]).toEqual([true, false]);
  expect(document.querySelectorAll(".alert-rule[data-off]")).toHaveLength(1);
  fireEvent.click(button("Edit Infra"));
  expect(screen.getByRole("form", { name: "Edit Infra" })).toBeTruthy();
  expect(field("Text in the command").value).toBe("terraform apply");
  expect([field("Play the alert tone").checked, field("Show a notification").checked]).toEqual([
    true,
    false,
  ]);
  // One form at a time.
  expect([button("Edit Secrets"), button("Remove Secrets"), button("Add a rule")]).toSatisfy(
    (all) => all.every((b) => b.disabled),
  );
  type("Text in the command", "terraform destroy");
  fireEvent.click(button("Cancel"));
  expect(rules()[1]).toEqual({ ...apply_, on: false });
  await focused("Edit Infra");
  fireEvent.click(button("Edit Infra"));
  type("Text in the command", "terraform destroy");
  fireEvent.click(button("Save"));
  await waitFor(() => expect(screen.queryByRole("form")).toBeNull());
  // Still off, and in its place.
  const edited = { ...apply_, on: false, text: "terraform destroy", notify: false };
  expect(rules()).toEqual([env, edited]);
  await focused("Edit Infra");
  fireEvent.click(field("Infra"));
  await waitFor(() => expect(rules()[1]?.on).toBe(true));
  fireEvent.click(field("Secrets"));
  await waitFor(() => expect(rules()[0]).toEqual({ ...env, on: false }));
});

test("the form shows what a rule of each kind holds", async () => {
  await shown([
    env,
    { name: "Full", when: "context", percent: 90 },
    { name: "Fails", when: "failures", count: 7 },
    { name: "Lost", when: "stuck" },
  ]);
  const holds = (name: string, label: string | RegExp) => {
    fireEvent.click(button(`Edit ${name}`));
    const { value } = field(label);
    fireEvent.click(button("Cancel"));
    return value;
  };
  expect(holds("Secrets", "File")).toBe(".env");
  expect(holds("Full", /^Above/)).toBe("90");
  expect(holds("Fails", /^Failed calls/)).toBe("7");
  expect(holds("Lost", /^Name/)).toBe("Lost");
});

test("a rule the service refuses keeps its form and what was typed", async () => {
  await shown([env]);
  fireEvent.click(button("Add a rule"));
  type("File", "*.pem");
  type(/^Name/, "secrets");
  fireEvent.click(button("Add"));
  // Sent once, until the answer.
  expect(button("Add").disabled).toBe(true);
  const refusal = "The alert rule has the name of another one";
  await waitFor(() => expect(useHive.getState().settingsError).toBe(refusal));
  await waitFor(() => expect(button("Add").disabled).toBe(false));
  expect([field("File").value, rules()]).toEqual(["*.pem", [env]]);
  type(/^Name/, "Keys");
  fireEvent.click(button("Add"));
  await waitFor(() => expect(rules().map((r) => r.name)).toEqual(["Secrets", "Keys"]));
});

test("removing a rule gives the focus to the one that takes its place, then to Add", async () => {
  await shown([env, apply_, { name: "Lost", when: "stuck" }]);
  const remove = async (name: string, left: number) => {
    fireEvent.click(button(`Remove ${name}`));
    await waitFor(() => expect(rules()).toHaveLength(left));
  };
  await remove("Infra", 2);
  await focused("Edit Lost");
  await remove("Lost", 1);
  await focused("Edit Secrets");
  await remove("Secrets", 0);
  await focused("Add a rule");
});

test("a change finds its rule where a save before it left it, and none that is gone", async () => {
  await shown([env, apply_]);
  // Before the answer to the first, the list still shows both.
  fireEvent.click(button("Remove Secrets"));
  fireEvent.click(field("Infra"));
  fireEvent.click(button("Remove Secrets"));
  await waitFor(() => expect(rules()).toEqual([{ ...apply_, on: false }]));
  await waitFor(() => expect(useHive.getState().settingsPending).toBe(false));
  expect(rules()).toHaveLength(1);
});

test("the form stays on its rule when the list moves under it", async () => {
  const lost: AlertRule = { name: "Lost", when: "stuck" };
  await shown([env, apply_, lost]);
  fireEvent.click(button("Remove Secrets"));
  fireEvent.click(button("Edit Infra"));
  type("Text in the command", "terraform destroy");
  type(/^Name/, "Ruin");
  await waitFor(() => expect(rules()).toHaveLength(2));
  expect(field("Text in the command").value).toBe("terraform destroy");
  fireEvent.click(button("Save"));
  await waitFor(() => expect(screen.queryByRole("form")).toBeNull());
  expect(rules().map((r) => r.name)).toEqual(["Ruin", "Lost"]);
  // Under its new name, the focus is back on it.
  await focused("Edit Ruin");
});

test("a form whose rule is gone closes, and another can be added", async () => {
  await shown([env, apply_]);
  fireEvent.click(button("Edit Infra"));
  const settings = structuredClone(useHive.getState().settings);
  settings.agents.alert_rules = [env];
  act(() => apply({ type: "settings", settings, problems: [] }));
  expect(screen.queryByRole("form")).toBeNull();
  expect([button("Add a rule").disabled, button("Edit Secrets").disabled]).toEqual([false, false]);
  await focused("Add a rule");
});

test("the help says how often a rule alerts, and what a folder's name matches", async () => {
  await shown([]);
  expect(document.body.textContent).toContain("at most once a minute for each agent");
  fireEvent.click(button("Add a rule"));
  const help = document.getElementById("alert-rule-pattern-help")?.textContent;
  expect(help).toContain("One that names a folder also matches everything in it.");
});

test("one wrong in the file is listed with why and can only be removed", async () => {
  const bad = { name: "Bad", when: "file" };
  await shown([bad, env]);
  expect(lines()[0]).toBe("Rule 1Skipped: needs a `pattern`");
  expect([field("Rule 1").checked, field("Rule 1").disabled]).toEqual([false, true]);
  expect(screen.queryByRole("button", { name: "Edit Rule 1" })).toBeNull();
  // Another's change leaves it as it was written.
  const set = spyOn(transport, "setSettings");
  fireEvent.click(field("Secrets"));
  expect(set.mock.lastCall?.[0].agents.alert_rules as unknown).toEqual([
    bad,
    { ...env, on: false },
  ]);
  set.mockRestore();
  await waitFor(() => expect(useHive.getState().settingsPending).toBe(false));
  fireEvent.click(button("Remove Rule 1"));
  await waitFor(() => expect(rules()).toHaveLength(1));
});

test("what is no list is said, and replaced only when the user starts a new one", async () => {
  await shown("all of them");
  expect(document.querySelector(".field-warning")?.textContent).toContain("is not a list");
  expect(screen.queryByRole("button", { name: "Add a rule" })).toBeNull();
  fireEvent.click(button("Start a new list"));
  await waitFor(() => expect(rules()).toEqual([]));
  await focused("Add a rule");
});

test("no more are added past the most the service reads", async () => {
  const many = Array.from({ length: 32 }, (_, i) => ({ name: `r${i}`, when: "stuck" }));
  await shown(many);
  expect([button("Add a rule").disabled, button("Add a rule").title]).toEqual([
    true,
    "At most 32 rules",
  ]);
  cleanup();
  await shown(many.slice(1));
  expect([button("Add a rule").disabled, button("Add a rule").title]).toEqual([false, ""]);
});

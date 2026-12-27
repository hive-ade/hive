import { useEffect, useRef, useState } from "react";
import {
  freeName,
  type ListedRule,
  listRules,
  MAX_RULES,
  ofRules,
  ruleLine,
  ruleTells,
  WHEN,
} from "../alertRules";
import type { AlertRule } from "../protocol";
import { useHive } from "../store";
import { NumberInput } from "../ui/NumberInput";
import { Select, type SelectOption } from "../ui/Select";
import { saveSettings } from "./SettingsDialog";

type When = AlertRule["when"];

const KINDS = (Object.keys(WHEN) as When[]).map(
  (value): SelectOption<When> => ({ value, label: WHEN[value].choice }),
);

/** What the form holds: every kind's own field, so a look at another kind loses nothing. */
type Draft = {
  when: When;
  /** Null until the user names it: it has its kind's name. */
  name: string | null;
  pattern: string;
  text: string;
  percent: string;
  count: string;
  tone: boolean;
  notify: boolean;
};

const EMPTY: Draft = {
  when: "file",
  name: null,
  pattern: "",
  text: "",
  percent: "80",
  count: "3",
  tone: false,
  notify: true,
};

const draftOf = (rule: AlertRule): Draft => ({
  ...EMPTY,
  when: rule.when,
  name: rule.name,
  tone: rule.tone === true,
  notify: rule.notify === true,
  ...(rule.when === "file" && { pattern: rule.pattern }),
  ...(rule.when === "command" && { text: rule.text }),
  ...(rule.when === "context" && { percent: String(rule.percent) }),
  ...(rule.when === "failures" && { count: String(rule.count) }),
});

/** The rule that a draft named `name` is. */
function ruleOf(draft: Draft, name: string, on: boolean): AlertRule {
  const { when, tone, notify } = draft;
  const rule = { name: name.trim(), on, tone, notify };
  switch (when) {
    case "file":
      return { ...rule, when, pattern: draft.pattern.trim() };
    case "command":
      return { ...rule, when, text: draft.text.trim() };
    case "context":
      return { ...rule, when, percent: Number(draft.percent) };
    case "failures":
      return { ...rule, when, count: Number(draft.count) };
    case "stuck":
      return { ...rule, when };
  }
}

const within = (text: string, min: number, max: number) => {
  const n = Number(text);
  return Number.isInteger(n) && n >= min && n <= max;
};

/** Whether the draft has what its kind needs; the service checks the rest. */
function filled(draft: Draft): boolean {
  switch (draft.when) {
    case "file":
      return draft.pattern.trim() !== "";
    case "command":
      return draft.text.trim() !== "";
    case "context":
      return within(draft.percent, 10, 99);
    case "failures":
      return within(draft.count, 2, 50);
    case "stuck":
      return true;
  }
}

/**
 * The form of a new rule, or of `rule`: it stays, with what was typed, until the service takes the
 * rule (`onDone`); its refusal shows at the top of Settings and in a toast.
 */
function RuleForm(props: {
  rule: AlertRule | null;
  /** The names of the other rules. */
  names: string[];
  onSave: (rule: AlertRule) => void;
  onDone: () => void;
}) {
  const { rule, names, onDone } = props;
  const [draft, setDraft] = useState<Draft>(() => (rule ? draftOf(rule) : EMPTY));
  const [sent, setSent] = useState(false);
  const pending = useHive((s) => s.settingsPending);
  const refused = useHive((s) => s.settingsError !== null);
  const form = useRef<HTMLFormElement>(null);
  const set = (change: Partial<Draft>) => setDraft((d) => ({ ...d, ...change }));
  const name = draft.name ?? freeName(WHEN[draft.when].name, names);
  useEffect(() => form.current?.querySelector<HTMLElement>('[role="combobox"]')?.focus(), []);
  useEffect(() => {
    if (!sent || pending) return;
    if (refused) setSent(false);
    else onDone();
  }, [sent, pending, refused, onDone]);
  return (
    <form
      ref={form}
      className="new-account"
      aria-label={rule ? `Edit ${rule.name}` : "New alert rule"}
      onSubmit={(e) => {
        e.preventDefault();
        props.onSave(ruleOf(draft, name, rule?.on !== false));
        setSent(true);
      }}
    >
      <span id="alert-rule-when">When an agent</span>
      <Select
        aria-labelledby="alert-rule-when"
        value={draft.when}
        options={KINDS}
        onChange={(when) => set({ when })}
      />
      {draft.when === "file" && (
        <>
          <label htmlFor="alert-rule-pattern">File</label>
          <input
            id="alert-rule-pattern"
            aria-describedby="alert-rule-pattern-help"
            value={draft.pattern}
            placeholder=".env"
            maxLength={200}
            spellCheck={false}
            autoComplete="off"
            onChange={(e) => set({ pattern: e.target.value })}
          />
          <p className="field-help" id="alert-rule-pattern-help">
            A name (<code>*.pem</code>), a path in the worktree (<code>{"src/**/*.sql"}</code>, or{" "}
            <code>infra/</code> for all in it) or a whole path (<code>~/.ssh/</code>).
          </p>
        </>
      )}
      {draft.when === "command" && (
        <>
          <label htmlFor="alert-rule-text">Text in the command</label>
          <input
            id="alert-rule-text"
            value={draft.text}
            placeholder="terraform apply"
            maxLength={200}
            spellCheck={false}
            autoComplete="off"
            onChange={(e) => set({ text: e.target.value })}
          />
        </>
      )}
      {draft.when === "context" && (
        <>
          <label htmlFor="alert-rule-percent">Above this percentage (10 to 99)</label>
          <NumberInput
            id="alert-rule-percent"
            label="the percentage"
            min={10}
            max={99}
            value={draft.percent}
            onChange={(percent) => set({ percent })}
          />
        </>
      )}
      {draft.when === "failures" && (
        <>
          <label htmlFor="alert-rule-count">Failed calls in a row (2 to 50)</label>
          <NumberInput
            id="alert-rule-count"
            label="the failed calls"
            min={2}
            max={50}
            value={draft.count}
            onChange={(count) => set({ count })}
          />
        </>
      )}
      <label htmlFor="alert-rule-name">Name, which is what the alert says</label>
      <input
        id="alert-rule-name"
        value={name}
        maxLength={60}
        spellCheck={false}
        autoComplete="off"
        onChange={(e) => set({ name: e.target.value })}
      />
      <label className="checkbox">
        <input
          type="checkbox"
          checked={draft.tone}
          onChange={(e) => set({ tone: e.target.checked })}
        />
        Play the alert tone
      </label>
      <label className="checkbox">
        <input
          type="checkbox"
          checked={draft.notify}
          onChange={(e) => set({ notify: e.target.checked })}
        />
        Show a notification
      </label>
      <div className="form-buttons">
        <button type="button" className="secondary" onClick={onDone}>
          Cancel
        </button>
        <button type="submit" className="primary" disabled={sent || !name.trim() || !filled(draft)}>
          {rule ? "Save" : "Add"}
        </button>
      </div>
    </form>
  );
}

const nameOf = (value: unknown) => JSON.stringify((value as { name?: unknown } | null)?.name);

/** Makes `change` to the rules stored by then, `at` the place in them of `value`, now at `i`. */
function changeRules(value: unknown, i: number, change: (list: unknown[], at: number) => void) {
  saveSettings((next) => {
    const list: unknown[] = next.agents.alert_rules;
    // A save before this one may have moved it.
    const its = (other: unknown) => nameOf(other) === nameOf(value);
    const at = its(list[i]) ? i : list.findIndex(its);
    if (at >= 0) change(list, at);
  });
}

/** One rule: on or off, its name, what meets it and how it tells; or why it is skipped. */
function RuleRow(props: {
  item: ListedRule;
  index: number;
  /** Another is in the form: this one can only be turned on or off. */
  busy: boolean;
  onEdit: () => void;
  onRemove: () => void;
}) {
  const { item, index, busy } = props;
  const { rule } = item;
  const name = rule ? rule.name : `Rule ${index + 1}`;
  const line = item.rule
    ? `${ruleLine(item.rule)} · ${ruleTells(item.rule)}`
    : `Skipped: ${item.problem}`;
  return (
    <li className="alert-rule" data-off={rule?.on === false || undefined}>
      <input
        type="checkbox"
        aria-label={name}
        checked={!!rule && rule.on !== false}
        disabled={!rule}
        onChange={(e) => {
          const on = e.target.checked;
          changeRules(item.value, index, (list, at) => {
            list[at] = { ...(list[at] as AlertRule), on };
          });
        }}
      />
      <span className="alert-rule-text">
        <span className="alert-rule-name" title={name}>
          {name}
        </span>
        <span className={rule ? "alert-rule-line" : "field-warning"} title={line}>
          {line}
        </span>
      </span>
      {rule && (
        <button
          type="button"
          className="secondary"
          aria-label={`Edit ${name}`}
          disabled={busy}
          onClick={props.onEdit}
        >
          Edit
        </button>
      )}
      <button
        type="button"
        className="secondary"
        aria-label={`Remove ${name}`}
        disabled={busy}
        onClick={props.onRemove}
      >
        Remove
      </button>
    </li>
  );
}

/**
 * Settings → Agents: the user's own alert rules (37.9). One wrong in the file is listed as skipped,
 * with why, and can only be removed: nothing else rewrites what the user wrote.
 */
export function AlertRules({ labelledBy }: { labelledBy: string }) {
  const stored = useHive((s) => s.settings.agents.alert_rules);
  const problems = useHive((s) => s.settingsProblems);
  const root = useRef<HTMLFieldSetElement>(null);
  /** The rule in the form, by its place, or a "new" one. */
  const [editing, setEditing] = useState<number | "new" | null>(null);
  /**
   * Where the focus goes once what has it is gone: the row at that place (the last one when there
   * are fewer), or the button that adds one, also when no row is left.
   */
  const back = useRef<number | "add" | null>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: what takes the focused control away
  useEffect(() => {
    // The form is still there when the service's answer closes it.
    if (back.current === null || editing !== null) return;
    const rows = root.current?.querySelectorAll("li") ?? [];
    const row = back.current === "add" ? undefined : rows[Math.min(back.current, rows.length - 1)];
    const add = root.current?.querySelector<HTMLElement>(":scope > button");
    (row?.querySelector("button") ?? add)?.focus();
    back.current = null;
  }, [stored, editing]);
  const items = listRules(stored, problems.filter(ofRules));
  if (!items) {
    return (
      <fieldset className="alert-rules" aria-labelledby={labelledBy} ref={root}>
        <p className="field-warning">Skipped: what the settings file has here is not a list.</p>
        <button
          type="button"
          className="secondary"
          onClick={() => {
            back.current = "add";
            saveSettings((next) => {
              next.agents.alert_rules = [];
            });
          }}
        >
          Start a new list
        </button>
      </fieldset>
    );
  }
  const names = items.flatMap(({ rule }, i) => (rule && i !== editing ? [rule.name] : []));
  const full = items.length >= MAX_RULES;
  const done = (focus: number | "add") => () => {
    back.current = focus;
    setEditing(null);
  };
  return (
    <fieldset className="alert-rules" aria-labelledby={labelledBy} ref={root}>
      {items.length === 0 && editing === null && (
        <p className="alert-rules-none">
          No rules. Add one to be told, for example, when an agent wants to read a <code>.env</code>
          .
        </p>
      )}
      {items.length > 0 && (
        <ul aria-labelledby={labelledBy}>
          {items.map((item, i) => {
            // A rule has no id, and two skipped ones may be equal: its place is its key.
            const key = `rule ${i}`;
            if (editing === i) {
              return (
                <li key={key}>
                  <RuleForm
                    rule={item.rule}
                    names={names}
                    onSave={(rule) =>
                      changeRules(item.value, i, (list, at) => {
                        list[at] = rule;
                      })
                    }
                    onDone={done(i)}
                  />
                </li>
              );
            }
            return (
              <RuleRow
                key={key}
                item={item}
                index={i}
                busy={editing !== null}
                onEdit={() => setEditing(i)}
                onRemove={() => {
                  back.current = i;
                  changeRules(item.value, i, (list, at) => {
                    list.splice(at, 1);
                  });
                }}
              />
            );
          })}
        </ul>
      )}
      {editing === "new" ? (
        <RuleForm
          rule={null}
          names={names}
          onSave={(rule) =>
            saveSettings((next) => {
              next.agents.alert_rules.push(rule);
            })
          }
          onDone={done("add")}
        />
      ) : (
        <button
          type="button"
          className="secondary"
          disabled={full || editing !== null}
          title={full ? `At most ${MAX_RULES} rules` : undefined}
          onClick={() => setEditing("new")}
        >
          Add a rule
        </button>
      )}
      <p className="field-help">
        A file rule sees what the agent opens with Claude Code's own tools, not what a command reads
        (<code>cat .env</code>). A command rule does not see a call over 512 KiB. A remote host
        follows the rules in its own settings file.
      </p>
    </fieldset>
  );
}

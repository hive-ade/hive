import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { EditorView } from "@codemirror/view";
import { passesAA } from "./contrast";
import {
  COLORS,
  chipColor,
  initials,
  inWorktree,
  LINE_WAIT,
  NOWHERE,
  noteLine,
  onFile,
  people,
  personKey,
  placeText,
  shownName,
  trackLine,
  viewAt,
  worktreeAt,
} from "./presence";
import type { PresencePerson, Project, ViewAt } from "./protocol";
import { apply } from "./reduce";
import { addTab, type HiveState, initialState, useHive } from "./store";

// 29.15: who else is on a shared Hive and where, as `presence` says; where this app is.

beforeEach(() => useHive.setState(initialState, true));
afterEach(() => {
  // Whatever a test left (a failure too): real timers again.
  jest.useRealTimers();
  useHive.setState(initialState, true);
});

const bob = (more: Partial<PresencePerson> = {}): PresencePerson => ({
  name: "bob",
  display: "Bob Stone",
  app: "a1",
  color: 3,
  worktree: "/r/web",
  tab: { kind: "file", path: "src/a.ts" },
  line: 12,
  focused: true,
  away: false,
  reconnecting: false,
  ...more,
});

const web: Project = {
  id: "/r/web",
  name: "web",
  path: "/r/web",
  error: null,
  worktrees: [
    {
      id: "/r/web",
      name: "main",
      path: "/r/web",
      branch: "main",
      main: true,
      claude: false,
      status: null,
    },
  ],
};

/** The host `gpu` shown, its link in `state`, with `list` in presence. */
function on(list: PresencePerson[], state = "connected"): HiveState {
  const links = { gpu: { state, since: 0 } } as unknown as HiveState["links"];
  useHive.setState({ host: "gpu", links, presence: list, projects: { [web.id]: web } });
  return useHive.getState();
}

test("only a connected remote's presence shows; this Mac's own service is never shared", () => {
  const list = [bob()];
  expect(people(on(list))).toEqual(list);
  expect(people(on(list, "reconnecting"))).toEqual([]);
  expect(people({ ...on(list), host: null })).toEqual([]);
  expect(people({ ...on(list), links: {} })).toEqual([]);
  // The reducer keeps what the service sent.
  useHive.setState(initialState, true);
  apply({ type: "presence", people: list });
  expect(useHive.getState().presence).toEqual(list);
});

test("a chip shows two initials and the colour the service picked, as a theme token", () => {
  expect(initials(bob())).toBe("BS");
  expect(initials(bob({ display: "carol" }))).toBe("C");
  expect(initials(bob({ display: "ana-maria_x" }))).toBe("AM");
  expect(initials(bob({ display: "  ", name: "dave" }))).toBe("D");
  expect(initials(bob({ display: "élodie über" }))).toBe("ÉÜ");
  expect(initials(bob({ display: "😀 x" }))).toBe("😀X");
  expect(shownName(bob({ display: "" }))).toBe("bob");
  expect(personKey(bob())).toBe("bob\na1");
  for (let i = 0; i < COLORS; i++) expect(chipColor(i)).toBe(`var(--presence-${i})`);
  // A colour past the eight wraps; anything else is the first.
  expect(chipColor(9)).toBe("var(--presence-1)");
  for (const bad of [-1, 1.5, Number.NaN]) expect(chipColor(bad)).toBe("var(--presence-0)");
});

test("a chip's tooltip names the person, the worktree, the tab and the state", () => {
  const s = on([]);
  expect(placeText(s, bob())).toBe("Bob Stone · main · src/a.ts:12");
  expect(placeText(s, bob({ line: null }))).toBe("Bob Stone · main · src/a.ts");
  expect(placeText(s, bob({ tab: { kind: "diff", path: "b.ts" } }))).toBe(
    "Bob Stone · main · the diff of b.ts:12",
  );
  expect(placeText(s, bob({ tab: { kind: "terminal" }, line: null }))).toBe(
    "Bob Stone · main · a terminal",
  );
  expect(placeText(s, bob({ tab: null }))).toBe("Bob Stone · main");
  // A place this app was not sent (an unshared space's): only who.
  expect(placeText(s, bob({ worktree: null, away: true }))).toBe("Bob Stone · away");
  expect(placeText(s, bob({ worktree: "/elsewhere", reconnecting: true, away: true }))).toBe(
    "Bob Stone · reconnecting",
  );
  expect(worktreeAt(s, null)).toBeUndefined();
  expect(worktreeAt({ ...s, projects: null }, "/r/web")).toBeUndefined();
});

test("the people in a worktree, and on a file's text or diff", () => {
  const list = [
    bob(),
    bob({ app: "a2", tab: { kind: "diff", path: "src/a.ts" } }),
    bob({ app: "a3", tab: { kind: "terminal" } }),
    bob({ app: "a4", worktree: "/r/other" }),
    bob({ app: "a5", tab: null }),
  ];
  expect(inWorktree(list, "/r/web").map((p) => p.app)).toEqual(["a1", "a2", "a3", "a5"]);
  const file = { worktree: "/r/web", path: "src/a.ts" };
  expect(onFile(list, file).map((p) => p.app)).toEqual(["a1", "a2"]);
  expect(onFile(list, { ...file, path: "b.ts" })).toEqual([]);
});

test("where this app is: the file shown and its line, else the terminal, else the panel's worktree", () => {
  // Nothing shown, nothing selected.
  expect(viewAt(useHive.getState())).toEqual(NOWHERE);
  useHive.setState({ projects: { [web.id]: web }, selection: "/r/web" });
  expect(viewAt(useHive.getState())).toEqual({ ...NOWHERE, worktree: "/r/web" });
  addTab(4, "/r/web");
  const terminal: ViewAt = { ...NOWHERE, worktree: "/r/web", tab: { kind: "terminal" } };
  expect(viewAt(useHive.getState())).toEqual(terminal);
  // Another host's terminal is not one of this host's places.
  const tabs = useHive.getState().tabs.map((t) => ({ ...t, host: "gpu" }));
  useHive.setState({ tabs });
  expect(viewAt(useHive.getState())).toEqual({ ...NOWHERE, worktree: "/r/web" });
  // A file shown: its text, or its diff while it is among the changes and not being edited.
  const open = { worktree: "/r/web", path: "src/a.ts" };
  const line = { ...open, line: 30 };
  useHive.setState({ openFile: open, fileShown: true, viewLine: line });
  const file: ViewAt = {
    ...NOWHERE,
    worktree: "/r/web",
    tab: { kind: "file", path: "src/a.ts" },
    line: 30,
  };
  expect(viewAt(useHive.getState())).toEqual(file);
  const changes = {
    "/r/web": { files: [{ path: "src/a.ts" }] },
  } as unknown as HiveState["changes"];
  useHive.setState({ changes });
  expect(viewAt(useHive.getState()).tab).toEqual({ kind: "diff", path: "src/a.ts" });
  useHive.setState({ edit: {} as HiveState["edit"] });
  expect(viewAt(useHive.getState()).tab).toEqual({ kind: "file", path: "src/a.ts" });
  // Another worktree's file of that path has not its line.
  useHive.setState({ viewLine: { ...line, worktree: "/r/other" } });
  expect(viewAt(useHive.getState()).line).toBeNull();
});

test("the first line in view is told once a scroll stops for LINE_WAIT, once per line", () => {
  jest.useFakeTimers();
  const f = { worktree: "/r/web", path: "a.ts" };
  noteLine(f, 3.7);
  jest.advanceTimersByTime(LINE_WAIT - 1);
  // Still scrolling: the wait starts again.
  noteLine(f, 9.2);
  jest.advanceTimersByTime(LINE_WAIT - 1);
  expect(useHive.getState().viewLine).toBeNull();
  jest.advanceTimersByTime(1);
  expect(useHive.getState().viewLine).toEqual({ ...f, line: 9 });
  const before = useHive.getState();
  noteLine(f, 9.9);
  jest.advanceTimersByTime(LINE_WAIT);
  // The same line again changes nothing.
  expect(useHive.getState()).toBe(before);
  noteLine(f, -4);
  jest.advanceTimersByTime(LINE_WAIT);
  expect(useHive.getState().viewLine?.line).toBe(1);
  expect(LINE_WAIT).toBe(200);
});

test("a view's first line is told at once and at each scroll, until untracked", () => {
  jest.useFakeTimers();
  const parent = document.createElement("div");
  document.body.append(parent);
  const view = new EditorView({ doc: "a\nb\nc", parent });
  const f = { worktree: "/r/web", path: "c.ts" };
  const untrack = trackLine(view, f);
  jest.advanceTimersByTime(LINE_WAIT);
  expect(useHive.getState().viewLine).toEqual({ ...f, line: 1 });
  useHive.setState({ viewLine: null });
  view.scrollDOM.dispatchEvent(new Event("scroll"));
  jest.advanceTimersByTime(LINE_WAIT);
  expect(useHive.getState().viewLine).toEqual({ ...f, line: 1 });
  untrack();
  useHive.setState({ viewLine: null });
  view.scrollDOM.dispatchEvent(new Event("scroll"));
  jest.advanceTimersByTime(LINE_WAIT);
  expect(useHive.getState().viewLine).toBeNull();
  // Untracked before its line was told: never told (the view is gone); another file's still is.
  trackLine(view, f)();
  jest.advanceTimersByTime(LINE_WAIT);
  expect(useHive.getState().viewLine).toBeNull();
  const g = { ...f, path: "d.ts" };
  const other = trackLine(view, { ...f, worktree: "/r/x" });
  noteLine(g, 4);
  other();
  jest.advanceTimersByTime(LINE_WAIT);
  expect(useHive.getState().viewLine).toEqual({ ...g, line: 4 });
  view.destroy();
  parent.remove();
});

// The chips' colours (`--presence-0` to `-7`) carry their initials (`--presence-ink`) at AA in
// both themes, read from the style sheet.
const css = readFileSync(join(import.meta.dir, "styles.css"), "utf8");

/** The custom properties of the rule whose selector is exactly `selector`. */
function tokens(selector: string): Record<string, string> {
  const start = css.indexOf(`\n${selector} {\n`);
  const body = css.slice(start, css.indexOf("\n}", start));
  return Object.fromEntries(
    [...body.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map((m) => [m[1], m[2].trim()]),
  );
}

test("every chip colour carries its initials at WCAG AA, in One Dark and One Light", () => {
  const dark = tokens(":root");
  const light = { ...dark, ...tokens(':root[data-theme="one-light"]') };
  for (const theme of [dark, light]) {
    const ink = theme["--presence-ink"] as string;
    for (let i = 0; i < COLORS; i++) {
      const chip = theme[`--presence-${i}`] as string;
      expect([i, chip, passesAA(ink, chip)]).toEqual([i, chip, true]);
    }
  }
  // Each theme has its own eight.
  expect(light["--presence-0"]).not.toBe(dark["--presence-0"]);
});

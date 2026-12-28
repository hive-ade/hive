import { afterEach, expect, mock, spyOn, test } from "bun:test";
import type { Changes, PastTurn, RestorePlan, Turns } from "./protocol";
import { apply } from "./reduce";
import {
  askRestore,
  changedText,
  compareWith,
  confirmRestore,
  dismissRestored,
  filesText,
  isLate,
  momentText,
  openTurnHistory,
  restoreFrom,
  turnAt,
  turnTime,
  undoLastRestore,
} from "./restore";
import { baseKey, initialState, useHive } from "./store";
import { transport } from "./transport";
import { dayClock } from "./usage";

afterEach(() => {
  mock.restore();
  useHive.setState(initialState, true);
});

const s = () => useHive.getState();
const tick = () => new Promise((done) => setTimeout(done, 0));
const FROM = { turn: { session: "s1", n: 2 } };
const TURN: PastTurn = {
  session: "s1",
  n: 2,
  title: "claude-3",
  prompt: "Fix the login",
  started_ms: 1_700_000_000_000,
  late: false,
  files: { paths: ["a.ts", "b.ts"], total: 3 },
};
const TURNS: Turns = {
  path: "/w",
  turns: [TURN],
  saves: [{ id: 7, made_ms: 1_700_000_500_000, undo: false, files: { paths: ["a.ts"], total: 1 } }],
  error: null,
};
const plan = (over: Partial<RestorePlan> = {}): RestorePlan => ({
  path: "/w",
  from: FROM,
  file: null,
  files: [{ path: "a.ts", change: "write" }],
  kept: [],
  token: "t",
  error: null,
  ...over,
});
const done = {
  type: "restored",
  path: "/w",
  files: 2,
  save: 9,
  undone: false,
  error: null,
} as const;

test("what a turn changed, and when it started, are said in a few words", () => {
  expect([filesText(1), filesText(2)]).toEqual(["1 file", "2 files"]);
  expect(changedText(null)).toBe("files not known");
  expect(changedText({ paths: [], total: 0 })).toBe("no files changed");
  expect(changedText({ paths: ["a"], total: 1 })).toBe("1 file: a");
  expect(changedText(TURN.files)).toBe("3 files: a.ts, b.ts…");
  expect(turnTime(TURN.started_ms)).toBe(dayClock(1_700_000_000));
});

test("a base that is a turn can be restored to; the others cannot", () => {
  expect(restoreFrom("head")).toBeNull();
  expect(restoreFrom({ commit: { id: "c" } })).toBeNull();
  expect(restoreFrom({ turn: { session: "s1" } })).toEqual({ turn: { session: "s1", n: null } });
  expect(restoreFrom({ past_turn: { session: "s1", n: 2 } })).toEqual(FROM);
  expect(baseKey({ past_turn: { session: "s1", n: 2 } })).toBe("turn:s1:2");
});

test("the history names the turn a base is of, and the moment a restore goes back to", () => {
  const past = { past_turn: { session: "s1", n: 2 } };
  expect(turnAt(s(), "/w", past)).toBeUndefined();
  expect(momentText(s(), "/w", FROM)).toBe("when that turn started");
  expect(momentText(s(), "/w", { save: { id: 7 } })).toBe("before that restore");
  apply({ type: "turns", ...TURNS });
  expect(turnAt(s(), "/w", past)).toEqual(TURN);
  expect(turnAt(s(), "/w", { past_turn: { session: "s1", n: 1 } })).toBeUndefined();
  expect(turnAt(s(), "/w", { past_turn: { session: "s2", n: 2 } })).toBeUndefined();
  expect(turnAt(s(), "/w", "head")).toBeUndefined();
  expect(turnAt(s(), "/w", { turn: { session: "s1" } })).toBeUndefined();
  expect(momentText(s(), "/w", FROM)).toBe(
    `when a turn of claude-3 started, ${turnTime(TURN.started_ms)}`,
  );
  expect(momentText(s(), "/w", { turn: { session: "s1", n: 1 } })).toBe("when that turn started");
  expect(momentText(s(), "/w", { save: { id: 7 } })).toBe(
    `before the restore of ${turnTime(1_700_000_500_000)}`,
  );
  const saves = TURNS.saves.map((save) => ({ ...save, undo: true }));
  apply({ type: "turns", ...TURNS, saves });
  expect(momentText(s(), "/w", { save: { id: 7 } })).toBe(
    `before the undo of ${turnTime(1_700_000_500_000)}`,
  );
  expect([isLate(s(), "/w", FROM), isLate(s(), "/w", { save: { id: 7 } })]).toEqual([false, false]);
  apply({ type: "turns", ...TURNS, turns: [{ ...TURN, late: true }] });
  expect(isLate(s(), "/w", FROM)).toBe(true);
  // The last turn of a session, as the Diff's own list has it.
  const last = { turn: { session: "s1", n: null } };
  expect(momentText(s(), "/w", last)).toBe("when that turn started");
  const turns = [{ session: "s1", title: "tests", started_ms: 60_000, late: false }];
  useHive.setState({ changes: { "/w": { turns } as unknown as Changes } });
  expect(momentText(s(), "/w", last)).toBe(`when a turn of tests started, ${turnTime(60_000)}`);
  expect(isLate(s(), "/w", last)).toBe(false);
});

test("the history opens for its worktree; a turn picked is what the Diff compares with", () => {
  const asked = spyOn(transport, "listChanges").mockResolvedValue();
  openTurnHistory("/w");
  expect([s().modal, s().modalWorktree]).toEqual(["turn-history", "/w"]);
  compareWith("/w", TURN);
  expect(s().diffBases).toEqual({ "/w": { past_turn: { session: "s1", n: 2 } } });
  // Asked from the palette, the panel may have shown another view, or none.
  expect([s().rightPanel, s().panelView]).toEqual(["files", "changes"]);
  asked.mockRestore();
});

test("a restore runs once, only with the plan shown, and a refusal asks for a new one", async () => {
  const asked = spyOn(transport, "restore").mockResolvedValue();
  confirmRestore();
  askRestore("/w", FROM, "a.ts");
  expect(s().modal).toBe("restore");
  confirmRestore();
  expect(asked).not.toHaveBeenCalled();
  // Plans of another restore, or that came with the dialog closed, are not this one's.
  apply({ type: "restore_plan", ...plan() });
  apply({ type: "restore_plan", ...plan({ file: "a.ts", path: "/x" }) });
  apply({ type: "restore_plan", ...plan({ file: "a.ts", from: { save: { id: 1 } } }) });
  expect(s().restoreAsked?.plan).toBeNull();
  apply({ type: "restore_plan", ...plan({ file: "a.ts" }) });
  expect(s().restoreAsked?.plan).toEqual(plan({ file: "a.ts" }));
  confirmRestore();
  confirmRestore();
  expect(asked.mock.calls).toEqual([["/w", FROM, "a.ts", "t"]]);
  expect(s().restoreAsked?.busy).toBe(true);
  expect(s().restores).toEqual(["\n/w"]);
  apply({ ...done, files: 0, save: null, error: "it changed" });
  expect(s().restoreAsked).toEqual({
    path: "/w",
    from: FROM,
    file: "a.ts",
    plan: null,
    busy: false,
    refused: "it changed",
  });
  expect([s().modal, s().notices]).toEqual(["restore", []]);
  apply({ type: "restore_plan", ...plan({ file: "a.ts" }) });
  asked.mockRejectedValue("no service");
  confirmRestore();
  expect(s().restores).toEqual(["\n/w"]);
  await tick();
  expect([s().restoreAsked?.busy, s().restoreAsked?.refused]).toEqual([false, "no service"]);
  expect(s().restores).toEqual([]);
  useHive.setState({ restoreAsked: null });
  apply({ type: "restore_plan", ...plan({ file: "a.ts" }) });
  expect(s().restoreAsked).toBeNull();
});

const LAST = {
  host: null,
  path: "/w",
  save: 9,
  files: 2,
  error: null,
  undoing: false,
  failed: null,
};

test("a restore done closes the dialog and offers its undo until it has undone it", async () => {
  const undo = spyOn(transport, "undoRestore").mockResolvedValue();
  undoLastRestore();
  expect(undo).not.toHaveBeenCalled();
  askRestore("/w", FROM);
  apply({ type: "restore_plan", ...plan() });
  spyOn(transport, "restore").mockResolvedValue();
  confirmRestore();
  // Another host's word is not its answer, nor another worktree's.
  apply({ ...done, host: "h" });
  apply({ ...done, path: "/x" });
  expect([s().undoRestore, s().restores]).toEqual([null, ["\n/w"]]);
  apply(done);
  expect(s().restores).toEqual([]);
  // Said again, it offers nothing more.
  apply({ ...done, save: 99 });
  expect([s().modal, s().restoreAsked]).toEqual([null, null]);
  expect(s().undoRestore).toEqual(LAST);
  undoLastRestore();
  // Once, however often it is pressed.
  undoLastRestore();
  expect(undo.mock.calls).toEqual([["/w", 9, null]]);
  expect(s().undoRestore).toEqual({ ...LAST, undoing: true });
  // Refused, or stopped half way: the same restore is offered again, saying why.
  apply({ ...done, files: 0, save: null, undone: true, error: "an agent works" });
  const failed = "Cannot undo the restore: an agent works";
  expect(s().undoRestore).toEqual({ ...LAST, failed });
  undoLastRestore();
  expect(s().undoRestore).toEqual({ ...LAST, undoing: true });
  apply({ ...done, files: 1, save: 10, undone: true, error: "disk full" });
  expect(s().undoRestore).toEqual({ ...LAST, failed: "The undo stopped: disk full" });
  undo.mockRejectedValueOnce("no service");
  undoLastRestore();
  await tick();
  expect(s().undoRestore).toEqual({ ...LAST, failed: "Cannot undo the restore: no service" });
  expect(s().notices).toEqual([]);
  undoLastRestore();
  apply({ ...done, save: 11, undone: true });
  expect(s().notices.map((n) => n.text)).toEqual(["Undid the restore of 2 files"]);
  expect(s().undoRestore).toBeNull();
});

test("an undo of another restore, or one dismissed meanwhile, leaves the offer as it is", async () => {
  spyOn(transport, "undoRestore").mockRejectedValue("no service");
  const texts = () => s().notices.map((n) => n.text);
  const stopped = { ...done, files: 1, save: 10, undone: true, error: "disk full" };
  useHive.setState({ undoRestore: LAST });
  apply({ ...done, save: 11, undone: true });
  useHive.setState({ undoRestore: { ...LAST, undoing: true } });
  apply({ ...stopped, path: "/x" });
  apply({ ...stopped, host: "h" });
  expect(s().undoRestore).toEqual({ ...LAST, undoing: true });
  expect(texts()[0]).toBe("Undid the restore of 2 files");
  expect(texts().slice(1)).toContain("The undo stopped: disk full");
  useHive.setState({ undoRestore: LAST });
  undoLastRestore();
  dismissRestored();
  await tick();
  expect(s().undoRestore).toBeNull();
});

test("what a remote host's lost link left unanswered can be asked again", () => {
  const up = { type: "host_link", host: "h", state: "connected" } as never;
  const asked = { path: "/w", from: FROM, file: null, plan: plan(), busy: true, refused: null };
  useHive.setState({ undoRestore: { ...LAST, host: "h", undoing: true }, restoreAsked: asked });
  useHive.setState({ restores: ["h\n/w", "\n/w"] });
  apply(up);
  expect(s().restores).toEqual(["\n/w"]);
  expect(s().undoRestore).toMatchObject({ undoing: false, failed: expect.any(String) });
  // This Mac's restore is another's: it still runs.
  expect(s().restoreAsked).toEqual(asked);
  useHive.setState((now) => ({
    links: {},
    stash: { h: { ...now.stash.h, restoreAsked: asked } as never },
  }));
  apply(up);
  expect(s().stash.h?.restoreAsked).toMatchObject({ busy: false, plan: null });
});

test("what a lost connection left unanswered can be asked again", () => {
  spyOn(transport, "undoRestore").mockResolvedValue();
  const welcome = { type: "welcome", version: "1", distro: null, warning: null } as const;
  const undoing = { ...LAST, undoing: true };
  useHive.setState({ undoRestore: undoing });
  apply({ ...welcome, host: "h" } as never);
  expect(s().undoRestore).toEqual(undoing);
  apply(welcome as never);
  const failed = expect.stringContaining("it can be asked for again");
  expect(s().undoRestore).toEqual({ ...LAST, failed });
  // It was done, its answer lost: the service has nothing left to undo.
  undoLastRestore();
  apply({ ...done, files: 0, save: null, undone: true });
  expect(s().undoRestore).toBeNull();
  expect(s().notices.map((n) => n.text)).toEqual(["The restore was undone already"]);
  const asked = { path: "/w", from: FROM, file: null, plan: plan(), busy: false, refused: null };
  useHive.setState({ restoreAsked: asked });
  apply(welcome as never);
  expect(s().restoreAsked).toEqual(asked);
  const busy = { ...asked, busy: true };
  useHive.setState({ restoreAsked: busy, restores: ["\n/w", "h\n/w"] });
  // Another host's welcome is not about this one's.
  apply({ ...welcome, host: "h" } as never);
  expect([s().restoreAsked, s().restores]).toEqual([busy, ["\n/w"]]);
  apply(welcome as never);
  expect(s().restores).toEqual([]);
  const refused = expect.stringContaining("The connection was lost");
  expect(s().restoreAsked).toEqual({ ...asked, plan: null, refused });
});

test("a restore that changed nothing says why, though no dialog asks about it any more", () => {
  // One nobody asked for says nothing.
  apply({ ...done, files: 0, save: null, error: "x" });
  // Two in the same worktree: each has its own answer.
  useHive.setState({ restores: ["\n/w", "\n/w"] });
  apply({ ...done, files: 0, save: null, error: "an agent works" });
  expect(s().restores).toEqual(["\n/w"]);
  apply({ ...done, files: 0, save: null, undone: true, error: "it changed" });
  apply({ ...done, files: 0, save: null });
  expect(s().notices.map((n) => n.text)).toEqual([
    "Cannot restore: an agent works",
    "Cannot undo the restore: it changed",
    "Cannot restore: nothing changed",
  ]);
  // Another dialog open meanwhile stays.
  useHive.setState({ modal: "confirm", restores: ["\n/w"] });
  apply(done);
  expect(s().undoRestore).toEqual(LAST);
  expect(s().modal).toBe("confirm");
});

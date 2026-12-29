import { afterEach, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { EditorView } from "@codemirror/view";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { FileHunks, Hunk } from "../hunks";
import type { ChangedFile, FileText } from "../protocol";
import { apply } from "../reduce";
import { earlierOf, OFFERS } from "../restore";
import {
  initialState,
  keepFile,
  select,
  setEditing,
  setOpenFile,
  setRendered,
  setSinceSeen,
  type UndoRestore,
  useHive,
} from "../store";
import { fileKey } from "../tabs";
import { transport } from "../transport";
import { MOCK_REPOS } from "../transport/mock";
import { paletteCommands } from "./Palette";
import { TerminalArea } from "./TerminalArea";
import { Toasts } from "./Toasts";

// 37.15: staging a file change by change from its diff.

const [shop, api] = MOCK_REPOS;
const checkout = shop.worktrees[2];
const at = checkout.path;
const PATH = "src/a.md";
const KEY = fileKey({ worktree: at, path: PATH });
const s = () => useHive.getState();

const changed: ChangedFile = {
  path: PATH,
  status: "modified",
  old_path: null,
  added: 2,
  removed: 1,
  staged: "no",
};
const list = (file: Partial<ChangedFile> = {}, base: "head" | "branch" = "head") =>
  act(() =>
    apply({
      type: "changes",
      path: at,
      base,
      branch: "main",
      base_error: null,
      files: [{ ...changed, ...file }],
      added: 0,
      removed: 0,
      error: null,
    }),
  );
const answer = (more: Partial<FileText> = {}) =>
  act(() =>
    apply({
      type: "file",
      worktree: at,
      path: PATH,
      content: "one\ntwo\nthree\nfour\n",
      base: "zero\ntwo\nthree\n",
      version: "v",
      binary: false,
      too_large: false,
      error: null,
      ...more,
    }),
  );
const first: Hunk = {
  id: 0,
  line: 1,
  added: 1,
  removed: 1,
  staged: false,
  whole: false,
  coarse: false,
};
const last: Hunk = {
  id: 1,
  line: 4,
  added: 1,
  removed: 0,
  staged: false,
  whole: false,
  coarse: false,
};
const hunks = (more: Partial<FileHunks> = {}) =>
  act(() =>
    apply({
      type: "file_hunks",
      worktree: at,
      path: PATH,
      version: "v",
      index: "i",
      hunks: [first, last],
      note: null,
      failed: null,
      save: null,
      ...more,
    }),
  );
const buttons = () =>
  [...document.querySelectorAll(".hunk-actions button")].map(
    (b) => b.getAttribute("aria-label") as string,
  );
/** The buttons but the Discards, which `discards` gives. */
const names = () => buttons().filter((name) => !name.startsWith("Discard"));
const discards = () => buttons().filter((name) => name.startsWith("Discard"));
const STAGE_FIRST = "Stage the change at line 1 (1 line added, 1 removed)";
const STAGE_LAST = "Stage the change at line 4 (1 line added)";
const button = (name: string) => screen.getByRole("button", { name });
const notes = () => screen.queryAllByRole("note").map((n) => n.textContent);

let asked: unknown[][] = [];
beforeEach(() => {
  asked = [];
  spyOn(transport, "listChanges").mockImplementation(async () => {});
  spyOn(transport, "listComments").mockImplementation(async () => {});
  spyOn(transport, "applyHunk").mockImplementation(async (...args) => {
    asked.push(args);
  });
  apply({ type: "projects", projects: [shop, api] });
  select(checkout.id);
  render(<TerminalArea />);
  act(() => setOpenFile({ worktree: at, path: PATH }));
  list();
  answer();
});
afterEach(() => {
  mock.restore();
  cleanup();
  useHive.setState(initialState, true);
});

test("each change of the diff has its button, which asks for it as it was told", () => {
  expect(names()).toEqual([]);
  hunks();
  expect(names()).toEqual([STAGE_FIRST, STAGE_LAST]);
  expect(notes()).toEqual([]);
  expect(screen.getByRole("group", { name: "Change at line 4" }).textContent).toBe("StageDiscard");
  fireEvent.click(button(STAGE_LAST));
  const ask = { action: "stage", id: 1, version: "v", index: "i" };
  expect(asked).toEqual([[at, PATH, ask]]);
  // One at a time: the others wait for the answer.
  expect(button(STAGE_FIRST).getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(button(STAGE_FIRST));
  expect(asked).toHaveLength(1);
  hunks({ index: "j", hunks: [first, { ...last, staged: true }] });
  expect(names()).toEqual([STAGE_FIRST, "Unstage the change at line 4 (1 line added)"]);
  expect(button(STAGE_FIRST).getAttribute("aria-disabled")).toBe("false");
  fireEvent.click(button("Unstage the change at line 4 (1 line added)"));
  expect(asked.at(-1)).toEqual([at, PATH, { ...ask, action: "unstage", index: "j" }]);
});

test("a request that cannot go gives the buttons back", async () => {
  spyOn(transport, "applyHunk").mockImplementation(() => Promise.reject(new Error("gone")));
  hunks();
  await act(async () => {
    fireEvent.click(button(STAGE_FIRST));
  });
  expect(button(STAGE_FIRST).getAttribute("aria-disabled")).toBe("false");
  expect(screen.getByRole("alert").textContent).toBe("Nothing was done: Error: gone");
  // Its tab closed meanwhile: nothing to give back.
  fireEvent.click(button(STAGE_FIRST));
  await act(async () => useHive.setState({ hunks: {} }));
  expect(s().hunks).toEqual({});
});

test("why nothing was done stays until the file or the index moves, or the next action", () => {
  hunks();
  fireEvent.click(button(STAGE_FIRST));
  hunks({ failed: "It changed." });
  expect(screen.getByRole("alert").textContent).toBe("It changed.");
  // Asked for again with the same texts: still there.
  hunks();
  expect(screen.getByRole("alert").textContent).toBe("It changed.");
  fireEvent.click(button(STAGE_FIRST));
  expect(screen.queryByRole("alert")).toBeNull();
  hunks();
  expect(screen.queryByRole("alert")).toBeNull();
  for (const moved of [{ index: "j" }, { version: null }]) {
    hunks({ failed: "It changed." });
    expect(screen.queryByRole("alert")).not.toBeNull();
    hunks(moved);
    expect(screen.queryByRole("alert")).toBeNull();
  }
});

test("hunks of another text than the one shown have no buttons", () => {
  hunks({ version: "w" });
  expect(names()).toEqual([]);
  answer({ content: "one\ntwo\nthree\n4\n", version: "w" });
  expect(names()).toEqual([STAGE_FIRST, STAGE_LAST]);
});

test("only the files still open keep their hunks", () => {
  hunks();
  hunks({ path: "closed.ts" });
  expect(Object.keys(s().hunks)).toEqual([fileKey({ worktree: at, path: PATH })]);
});

test("the keyboard stays at its change when the answer or a new text comes", () => {
  hunks();
  button(STAGE_LAST).focus();
  fireEvent.click(button(STAGE_LAST));
  expect(document.activeElement).toBe(button(STAGE_LAST));
  hunks({ index: "j", hunks: [first, { ...last, staged: true }] });
  const unstage = "Unstage the change at line 4 (1 line added)";
  expect(document.activeElement).toBe(button(unstage));
  // A new text comes before its hunks.
  answer({ content: "one\ntwo\nthree\nfour\nfive\n", version: "w" });
  expect(names()).toEqual([]);
  hunks({ version: "w", index: "j", hunks: [first, { ...last, line: 5 }] });
  expect(document.activeElement).toBe(button("Stage the change at line 5 (1 line added)"));
  // No change is left from there down: the text has it.
  hunks({ version: "w", index: "k", hunks: [first] });
  expect(document.activeElement?.classList.contains("cm-content")).toBe(true);
});

test("without the keyboard in the diff, nothing takes it", () => {
  const seen = screen.getByRole("checkbox", { name: "Seen" });
  seen.focus();
  hunks();
  answer({ content: "one\n", version: "w" });
  hunks({ version: "w" });
  expect(document.activeElement).toBe(seen);
});

test("against another base, or since it was seen, the diff says why and leads to HEAD's", () => {
  hunks();
  list({}, "branch");
  expect(names()).toEqual([]);
  expect(notes()).toEqual([
    "Changes can be staged or discarded one by one only against HEAD.Compare with HEAD",
  ]);
  fireEvent.click(button("Compare with HEAD"));
  expect(s().diffBases[at]).toBe("head");
  list({ seen: "changed", since_seen: true });
  act(() => setSinceSeen(true));
  expect(names()).toEqual([]);
  expect(notes()).toEqual([
    "Changes can be staged or discarded one by one only in the whole diff.Show the whole diff",
  ]);
  fireEvent.click(button("Show the whole diff"));
  expect([notes(), names()]).toEqual([[], [STAGE_FIRST, STAGE_LAST]]);
});

test("a diff whose seen text is gone is the whole one, with its buttons", () => {
  hunks();
  list({ seen: "changed", since_seen: true });
  act(() => setSinceSeen(true));
  answer({ since_seen: true });
  expect([notes().length, names()]).toEqual([1, []]);
  answer({ since_seen: false });
  expect([notes(), names()]).toEqual([[], [STAGE_FIRST, STAGE_LAST]]);
});

const DISCARD = "Discard the change at line 1 (1 line added, 1 removed)";
const offer = () => document.querySelector(".toasts")?.textContent;
const undid = (save: number | null, error: string | null = null) =>
  act(() => apply({ type: "restored", path: at, files: 1, save, undone: true, error }));
/** Discards the first change; `save` is what the service answers with. */
function discard(save: number) {
  hunks();
  fireEvent.click(button(DISCARD));
  hunks({ save });
}

test("a change is discarded, its Undo offered until it is done, the ones before it after", () => {
  const undo = spyOn(transport, "undoRestore").mockImplementation(async () => {});
  render(<Toasts />);
  hunks();
  fireEvent.click(button(DISCARD));
  expect(asked).toEqual([[at, PATH, { action: "discard", id: 0, version: "v", index: "i" }]]);
  expect(offer()).toBe("");
  // The answer to a list asked meanwhile takes nothing from it.
  hunks();
  hunks({ version: "w", hunks: [last], save: 7 });
  expect(offer()).toBe("Discarded a change in a.md (1 line added, 1 removed)Undo");
  discard(8);
  expect(offer()).toBe("Discarded a change in a.md (1 line added, 1 removed) and 1 moreUndo");
  fireEvent.click(button("Undo"));
  expect(undo.mock.calls).toEqual([[at, 8, null]]);
  expect(offer()).toBe("Undoing the discard of a change in a.md…Undo");
  // No other discard until the answer, which would be taken for its own, and it says so.
  asked.length = 0;
  hunks({ hunks: [first] });
  const waits = button(DISCARD);
  expect(waits.getAttribute("aria-disabled")).toBe("true");
  expect(waits.title).toBe(`${DISCARD}. Wait until the undo ends.`);
  expect(button(STAGE_FIRST).getAttribute("aria-disabled")).toBe("false");
  expect(paletteCommands(s()).filter((c) => c.label.startsWith("Discard the"))).toEqual([]);
  fireEvent.click(waits);
  expect(asked).toEqual([]);
  undid(9);
  expect(s().notices.map((n) => n.text)).toEqual(["Undid the discard of a change in a.md"]);
  expect(s().undoRestore).toMatchObject({ save: 7, discarded: PATH });
  expect(button(DISCARD).getAttribute("aria-disabled")).toBe("false");
  fireEvent.click(button("Undo"));
  expect(undo.mock.calls.at(-1)).toEqual([at, 7, null]);
  // Its first answer was lost: it was done.
  undid(null);
  expect(s().notices.at(-1)?.text).toBe("The discard of a change in a.md was undone already");
  expect(s().undoRestore).toBeNull();
});

/** The other file's discard, asked for and answered. */
function discardElsewhere(save: number) {
  const elsewhere = { worktree: at, path: "src/b.ts" };
  useHive.setState({ discards: { [`\n${fileKey(elsewhere)}`]: "2 lines added" } });
  hunks({ ...elsewhere, save });
}
const dismiss = () => screen.getAllByRole("button", { name: "Dismiss" }).at(-1) as HTMLElement;
const shown = () => {
  const now = s().undoRestore;
  return now && [now.save, earlierOf(now)];
};

test("an undo refused, or one not wanted, is dismissed: those in other files are offered", () => {
  // As the service does: only the last discard of a file that is left can be undone.
  const left = [
    { save: 1, path: "src/b.ts" },
    { save: 2, path: PATH },
    { save: 3, path: "src/b.ts" },
    { save: 4, path: PATH },
    { save: 5, path: PATH },
  ];
  let asked = 0;
  spyOn(transport, "undoRestore").mockImplementation(async (_, save) => {
    asked = save;
  });
  const settle = () => {
    const { path } = left.find((d) => d.save === asked) as (typeof left)[0];
    if (left.filter((d) => d.path === path).at(-1)?.save !== asked)
      return undid(null, `${path} changed`);
    left.splice(
      left.findIndex((d) => d.save === asked),
      1,
    );
    undid(asked + 100);
  };
  render(<Toasts />);
  for (const { save, path } of [...left]) {
    if (path === PATH) discard(save);
    else discardElsewhere(save);
  }
  expect(shown()).toEqual([5, 4]);
  fireEvent.click(button("Undo"));
  // Its answer would be taken for that of the one before.
  expect(dismiss().getAttribute("aria-disabled")).toBe("true");
  fireEvent.click(dismiss());
  expect(shown()).toEqual([5, 4]);
  settle();
  expect(shown()).toEqual([4, 3]);
  act(() => useHive.setState({ notices: [] }));
  // The file changes again: its last discard is refused, and so would be the one before it.
  left.push({ save: 9, path: PATH });
  fireEvent.click(button("Undo"));
  settle();
  const failed = "Cannot undo the discard of a change in a.md: src/a.md changed";
  expect(offer()).toBe(`${failed} 2 more can be undone once this is dismissed.Undo`);
  expect(dismiss().title).toBe("Dismiss, with the ones before it in this file");
  fireEvent.click(dismiss());
  expect(offer()).toBe("Discarded a change in b.ts (2 lines added) and 1 moreUndo");
  fireEvent.click(button("Undo"));
  settle();
  expect(shown()).toEqual([1, 0]);
  expect(dismiss().title).toBe("");
  fireEvent.click(button("Undo"));
  settle();
  expect([shown(), left.map((d) => d.save)]).toEqual([null, [2, 4, 9]]);
});

test("a dismissed restore, or one in another file, takes no other Undo along", () => {
  render(<Toasts />);
  discard(1);
  const restore = { host: null, path: at, save: 2, files: 3, error: null, undoing: false };
  const one = s().undoRestore as UndoRestore;
  useHive.setState({ undoRestore: { ...restore, failed: null, earlier: one } });
  discardElsewhere(3);
  expect(dismiss().title).toBe("Dismiss, and show the one before");
  fireEvent.click(dismiss());
  expect([shown(), dismiss().title]).toEqual([[2, 1], "Dismiss, and show the one before"]);
  fireEvent.click(dismiss());
  expect(shown()).toEqual([1, 0]);
  // One restore says nothing of another's files.
  const restored = { ...restore, failed: null };
  useHive.setState({ undoRestore: { ...restored, earlier: { ...restored, save: 1 } } });
  fireEvent.click(dismiss());
  expect(shown()).toEqual([1, 0]);
  // The same path in another worktree, or on another host, is another file.
  for (const other of [{ path: "/other" }, { host: "h" }]) {
    useHive.setState({ undoRestore: { ...one, save: 7, earlier: { ...one, ...other } } });
    fireEvent.click(dismiss());
    expect(s().undoRestore).toMatchObject(other);
  }
  fireEvent.click(dismiss());
  expect(s().undoRestore).toBeNull();
});

test("only so many Undos wait, and only of discards this window asked for", () => {
  for (let save = 1; save <= OFFERS + 2; save++) discard(save);
  expect(earlierOf(s().undoRestore as UndoRestore)).toBe(OFFERS - 1);
  useHive.setState({ undoRestore: null });
  // Nothing asked; another file's; a stage's; another host's; a second word on one refused.
  hunks({ save: 1 });
  fireEvent.click(button(DISCARD));
  hunks({ path: "src/b.ts", save: 1 });
  act(() => apply({ ...s().hunks[KEY], type: "file_hunks", host: "h", save: 1 } as never));
  expect(s().undoRestore).toBeNull();
  hunks({ failed: "It changed." });
  hunks({ save: 1 });
  fireEvent.click(button(STAGE_FIRST));
  hunks({ save: 1 });
  expect([s().undoRestore, s().discards]).toEqual([null, {}]);
  // One that stopped, but changed the file: both are said.
  render(<Toasts />);
  fireEvent.click(button(DISCARD));
  hunks({ save: 6, failed: "It is beside it." });
  expect(offer()).toBe("The discard stopped: It is beside it.Undo");
  expect(screen.getByRole("alert").textContent).toBe("It is beside it.");
  act(() => useHive.setState({ undoRestore: null }));
  // Its tab closed meanwhile, the Undo is offered all the same.
  fireEvent.click(button(DISCARD));
  act(() => useHive.setState({ hunks: {}, openFiles: [] }));
  hunks({ save: 5 });
  expect([s().undoRestore?.save, s().hunks]).toEqual([5, {}]);
});

test("a discard whose answer was lost with the connection says where the old text may be", () => {
  const welcome = { type: "welcome", version: "1", distro: null, warning: null } as const;
  hunks();
  fireEvent.click(button(DISCARD));
  const texts = () => s().notices.map((n) => n.text);
  act(() => apply({ ...welcome, host: "h" } as never));
  expect([texts(), Object.keys(s().discards).length]).toEqual([[], 1]);
  act(() => apply(welcome as never));
  expect(texts()).toEqual([
    'The connection was lost before the discard in a.md was answered. If it was done, the turn history\'s "Before a restore" has what was there.',
  ]);
  expect(s().discards).toEqual({});
  // A remote's, once its link is up again.
  const mine = `\n${KEY}`;
  useHive.setState({ discards: { [`h${mine}`]: "", [mine]: "" }, notices: [] });
  act(() => apply({ type: "host_link", host: "h", state: "connected" } as never));
  expect([texts().length, Object.keys(s().discards)]).toEqual([1, [mine]]);
});

test("a change that is not discarded says why", () => {
  const whole = { ...first, id: 1, line: 2, whole: true };
  const coarse = { ...last, id: 2, line: 3, coarse: true };
  hunks({ hunks: [first, whole, coarse, { ...last, id: 3, staged: true }] });
  expect(discards()).toEqual([DISCARD]);
  const titles = [...document.querySelectorAll<HTMLElement>(".hunk-actions button")].map(
    (b) => b.title,
  );
  expect(titles).toEqual([
    STAGE_FIRST,
    DISCARD,
    "Stage the whole file (1 line added, 1 removed). Only a change inside a file can be discarded.",
    "Stage the change at line 3 (1 line added). Too much changed for it to be discarded.",
    "Unstage the change at line 4 (1 line added). To discard it, unstage it first.",
  ]);
  // Unstaged, it could not be discarded either.
  hunks({ index: "j", hunks: [{ ...coarse, staged: true }] });
  expect(document.querySelector<HTMLElement>(".hunk-actions button")?.title).toBe(
    "Unstage the change at line 3 (1 line added). Too much changed for it to be discarded.",
  );
});

test("the keyboard on Discard stays there through a refusal, and goes to no other change", () => {
  hunks();
  const focused = () => document.activeElement?.getAttribute("aria-label");
  button(DISCARD).focus();
  fireEvent.click(button(DISCARD));
  expect([focused(), button(DISCARD).getAttribute("aria-disabled")]).toEqual([DISCARD, "true"]);
  hunks({ failed: "An agent works" });
  expect(focused()).toBe(DISCARD);
  // The same key again asks for the same thing.
  fireEvent.click(document.activeElement as Element);
  expect(asked.map(([, , ask]) => (ask as { action: string }).action)).toEqual([
    "discard",
    "discard",
  ]);
  expect(focused()).toBe(DISCARD);
  // Done: Enter again, or held, must do nothing to the next one.
  answer({ content: "zero\ntwo\nthree\nfour\n", version: "w" });
  hunks({ version: "w", hunks: [last], save: 7 });
  expect(names()).toEqual([STAGE_LAST]);
  expect(document.activeElement?.classList.contains("cm-content")).toBe(true);
});

const inText = () => document.activeElement?.classList.contains("cm-content");
/** The user puts the cursor at the third line of the diff. */
const moveCursor = () => {
  const view = EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement);
  act(() => view?.dispatch({ selection: { anchor: view.state.doc.line(3).from } }));
};

for (const moves of [true, false]) {
  test(`a later change on the line of one discarded takes no focus (cursor ${moves ? "moved" : "left"})`, () => {
    hunks({ hunks: [first] });
    button(DISCARD).focus();
    fireEvent.click(button(DISCARD));
    // The new text, before its hunks are known; then the file is no longer in the list.
    answer({ content: "zero\ntwo\nthree\n", version: "w" });
    expect([buttons(), inText()]).toEqual([[], true]);
    hunks({ version: "w", hunks: [], save: 7 });
    list({ path: "other.ts" });
    if (moves) moveCursor();
    // An agent changes that line.
    list();
    answer({ content: "ONE\ntwo\nthree\n", version: "x" });
    hunks({ version: "x", hunks: [first] });
    expect(discards()).toEqual([DISCARD]);
    expect(inText()).toBe(true);
  });
}

test("a Discard whose text changed by itself gives the focus to no other one", () => {
  hunks();
  button(DISCARD).focus();
  answer({ content: "ONE\ntwo\nthree\nfour\n", version: "w" });
  hunks({ version: "w" });
  expect([discards()[0], inText()]).toEqual([DISCARD, true]);
});

test("after Stage the focus waits for the new text's buttons only, and for a user who stayed", () => {
  let version = "v";
  /** Stage has the focus as a new text comes; then `what` happens, and the text's hunks come. */
  const after = (what: () => void) => {
    hunks({ version });
    button(STAGE_FIRST).focus();
    version += "+";
    answer({ content: `one\ntwo\nthree\nfour\n${version}`, version });
    expect([buttons(), inText()]).toEqual([[], true]);
    what();
    hunks({ version });
    return document.activeElement?.getAttribute("aria-label") ?? (inText() ? "text" : null);
  };
  expect(after(() => {})).toBe(STAGE_FIRST);
  // The answer to an older list changes nothing.
  expect(after(() => hunks({ version: "older" }))).toBe(STAGE_FIRST);
  // It has none; the cursor moved; the focus went and came back.
  expect(after(() => hunks({ version, hunks: [] }))).toBe("text");
  const committed = () => {
    list({ path: "other.ts" });
    list();
  };
  expect(after(committed)).toBe("text");
  expect(after(moveCursor)).toBe("text");
  expect(
    after(() => {
      screen.getByRole("checkbox", { name: "Seen" }).focus();
      expect(inText()).toBe(false);
      document.querySelector<HTMLElement>(".cm-content")?.focus();
    }),
  ).toBe("text");
});

test("what cannot be done by change says so, with the whole file's way", () => {
  const stage = spyOn(transport, "stageFiles").mockImplementation(async () => {});
  hunks({ hunks: [], note: "It has conflicts." });
  expect(notes()).toEqual(["It has conflicts.Stage the whole file"]);
  fireEvent.click(button("Stage the whole file"));
  expect(stage.mock.calls).toEqual([[at, [PATH], true]]);
  list({ staged: "yes" });
  fireEvent.click(button("Unstage the whole file"));
  expect(stage.mock.calls.at(-1)).toEqual([at, [PATH], false]);
});

test("a whole file's change is named so, and one line can have two", () => {
  hunks({ hunks: [{ ...first, whole: true, added: 4, removed: 0 }] });
  expect(names()).toEqual(["Stage the whole file (4 lines added)"]);
  expect(screen.getByRole("group", { name: "The whole file" })).not.toBeNull();
  const none = { added: 0, removed: 0 };
  hunks({
    index: "j",
    hunks: [
      { ...first, ...none },
      { ...first, id: 1, staged: true },
    ],
  });
  expect(names()).toEqual([
    "Stage the change at line 1",
    "Unstage the change at line 1 (1 line added, 1 removed)",
  ]);
  expect(document.querySelectorAll(".hunk-bar")).toHaveLength(1);
});

test("nothing is offered where there is nothing to stage", () => {
  const none = (what: () => void, back: () => void) => {
    hunks();
    expect(names()).toHaveLength(2);
    what();
    expect([names(), notes()]).toEqual([[], []]);
    back();
  };
  // All of it committed; no longer in the list; someone else's Hive.
  none(
    () => list({ staged: null }),
    () => list(),
  );
  none(
    () => list({ path: "other.ts" }),
    () => list(),
  );
  const joined = { state: "connected", owner: "ana", you: { role: "collaborator" } };
  none(
    () => act(() => useHive.setState({ host: "lab", links: { lab: joined as never } })),
    () => act(() => useHive.setState({ host: null, links: {} })),
  );
  none(
    () => act(() => setRendered(true)),
    () => act(() => setRendered(false)),
  );
  none(
    () => act(() => setEditing(true)),
    () => act(() => setEditing(false)),
  );
  const image = { mime: "image/png", token: "t", version: "1", url: "data:," };
  for (const other of [
    { error: "gone" },
    { binary: true },
    { too_large: true },
    { media: image },
  ]) {
    none(
      () => answer(other),
      () => answer(),
    );
  }
});

test("an SVG's diff has its changes' buttons too (38.22)", () => {
  const path = "src/a.svg";
  const media = { mime: "image/svg+xml", token: "t", version: "1", url: "data:," };
  act(() => setOpenFile({ worktree: at, path }));
  list({ path });
  answer({ path, media });
  hunks({ path });
  expect(names()).toEqual([STAGE_FIRST, STAGE_LAST]);
  // As its image, it has none.
  act(() => setRendered(true));
  expect(names()).toEqual([]);
});

test("the palette stages and unstages the change at the cursor, or the next one", () => {
  const found = () =>
    paletteCommands(s())
      .filter((c) => /^(Stage|Unstage|Discard) the/.test(c.label))
      .map((c) => [c.label, c.detail]);
  expect(found()).toEqual([]);
  hunks({ hunks: [first, { ...last, staged: true }] });
  const unstage = "Unstage the change at line 4 (1 line added)";
  expect(found()).toEqual([
    [STAGE_FIRST, PATH],
    [STAGE_FIRST.replace("Stage", "Discard"), PATH],
    [unstage, PATH],
  ]);
  act(() =>
    paletteCommands(s())
      .find((c) => c.label === unstage)
      ?.run(),
  );
  expect(asked).toEqual([[at, PATH, { action: "unstage", id: 1, version: "v", index: "i" }]]);
  // Waiting for the answer: none.
  expect(found()).toEqual([]);
});

test("a pair's other file has its own buttons (25.1)", () => {
  act(() => {
    keepFile({ worktree: at, path: PATH });
    setOpenFile({ worktree: at, path: "src/b.ts" });
    const pane = (path: string) => fileKey({ worktree: at, path });
    useHive.setState({ splits: [{ left: pane(PATH), right: pane("src/b.ts") }] });
  });
  answer();
  hunks();
  expect(names()).toEqual([STAGE_FIRST, STAGE_LAST]);
});

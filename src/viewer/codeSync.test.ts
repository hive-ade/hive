import { afterEach, expect, test } from "bun:test";
import { ChangeSet, Text } from "@codemirror/state";
import type { CodeChange } from "../protocol";
import {
  batches,
  type CodeSend,
  codeSyncOf,
  FLUSH_MS,
  keepCodeSync,
  MOST_CHANGES,
  MOST_OPEN,
  MOST_TEXT,
  MOST_UNITS,
  nextQueryId,
  startCodeSync,
  toChanges,
} from "./codeSync";

const text = (s: string) => Text.of(s.split("\n"));
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Applies `changes` in order, as the service and LSP do. */
const applied = (doc: string, changes: CodeChange[]) =>
  changes.reduce((s, c) => s.slice(0, c.from) + c.text + s.slice(c.to), doc);

function recorder() {
  const sent: unknown[][] = [];
  const send: CodeSend = {
    open: (text) => sent.push(["open", text]),
    edit: (seq, changes) => sent.push(["edit", seq, changes]),
    close: () => sent.push(["close"]),
    outline: (id, seq) => sent.push(["outline", id, seq]),
    cancel: (id) => sent.push(["cancel", id]),
  };
  return { sent, send };
}

let syncs: { close(): void }[] = [];
afterEach(() => {
  for (const s of syncs) s.close();
  syncs = [];
});

test("a transaction's changes apply in order from the end, in UTF-16 offsets", () => {
  const doc = "héllo 😀 world";
  const set = ChangeSet.of(
    [
      { from: 0, to: 1, insert: "J" },
      { from: 8, to: 8, insert: "!" },
      { from: 9, to: 14, insert: "there" },
    ],
    doc.length,
  );
  const changes = toChanges(set);
  expect(changes.map((c) => c.from)).toEqual([9, 8, 0]);
  expect(applied(doc, changes)).toBe(set.apply(text(doc)).toString());
});

test("changes are cut at the most changes and bytes a message takes", () => {
  const many = Array.from({ length: MOST_CHANGES + 1 }, () => ({ from: 0, to: 0, text: "a" }));
  expect(batches(many).map((b) => b.length)).toEqual([MOST_CHANGES, 1]);
  const half = "é".repeat(MOST_TEXT / 4 + 1);
  const big = [half, half, "x"].map((t) => ({ from: 0, to: 0, text: t }));
  expect(batches(big).map((b) => b.length)).toEqual([1, 2]);
  // One change over the limit still goes, alone.
  const huge = { from: 0, to: 0, text: "x".repeat(MOST_TEXT + 1) };
  expect(batches([huge, huge]).map((b) => b.length)).toEqual([1, 1]);
  expect(batches([])).toEqual([]);
});

test("the buffer opens with its text; edits go together after a pause, seq growing", async () => {
  const { sent, send } = recorder();
  const sync = startCodeSync(send, text("one\ntwo"));
  syncs.push(sync);
  expect(sent).toEqual([["open", "one\ntwo"]]);
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], 7), text(""));
  sync.edit(ChangeSet.of([{ from: 8, insert: "b" }], 8), text(""));
  expect(sent).toHaveLength(1);
  await wait(FLUSH_MS + 20);
  expect(sent[1]).toEqual([
    "edit",
    1,
    [
      { from: 0, to: 0, text: "a" },
      { from: 8, to: 8, text: "b" },
    ],
  ]);
  sync.edit(ChangeSet.of([{ from: 0, to: 1 }], 9), text(""));
  await wait(FLUSH_MS + 20);
  expect(sent[2]).toEqual(["edit", 2, [{ from: 0, to: 1, text: "" }]]);
});

test("a reopen and a close drop the edits not sent yet", async () => {
  const { sent, send } = recorder();
  const sync = startCodeSync(send, text("x"));
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], 1), text(""));
  sync.reopen(text("ax"));
  sync.edit(ChangeSet.of([{ from: 0, insert: "b" }], 1), text(""));
  sync.close();
  sync.close();
  await wait(FLUSH_MS + 20);
  expect(sent).toEqual([["open", "x"], ["open", "ax"], ["close"], ["close"]]);
});

test("every query gets an id of its own, whatever its kind (30.4a)", () => {
  const first = nextQueryId();
  const second = nextQueryId();
  expect(first).toBeGreaterThanOrEqual(1);
  expect(second).not.toBe(first);
});

test("asking for the seq sends the edits waiting first (30.4a)", async () => {
  const { sent, send } = recorder();
  const sync = startCodeSync(send, text("x"));
  syncs.push(sync);
  expect(sync.seq()).toBe(0);
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], 1), text("ax"));
  expect(sync.seq()).toBe(1);
  expect(sent).toEqual([
    ["open", "x"],
    ["edit", 1, [{ from: 0, to: 0, text: "a" }]],
  ]);
  expect(sync.seq()).toBe(1);
  // Not sent again after the pause.
  await wait(FLUSH_MS + 20);
  expect(sent).toHaveLength(2);
});

test("a reopen counts the edits from 1 again, as the service does", async () => {
  const { sent, send } = recorder();
  const sync = startCodeSync(send, text("x"));
  syncs.push(sync);
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], 1), text(""));
  await wait(FLUSH_MS + 20);
  sync.reopen(text("ax"));
  sync.edit(ChangeSet.of([{ from: 0, insert: "b" }], 2), text(""));
  await wait(FLUSH_MS + 20);
  expect(sent.map((s) => s.slice(0, 2))).toEqual([
    ["open", "x"],
    ["edit", 1],
    ["open", "ax"],
    ["edit", 1],
  ]);
});

test("a buffer too long for any server, or for a message, opens as a text none may see", () => {
  const { sent, send } = recorder();
  syncs.push(startCodeSync(send, text("x".repeat(MOST_UNITS + 1))));
  syncs.push(startCodeSync(send, text("x".repeat(MOST_UNITS))));
  // Within the units, but 6 bytes each as JSON writes them: past a frame.
  const control = "\u0001".repeat(700_000);
  syncs.push(startCodeSync(send, text(control)));
  syncs.push(startCodeSync(send, text("\u0001".repeat(MOST_OPEN / 6))));
  expect(sent[0]).toEqual(["open", "\0"]);
  expect(String(sent[1]?.[1]).length).toBe(MOST_UNITS);
  expect(sent[2]).toEqual(["open", "\0"]);
  expect(String(sent[3]?.[1]).length).toBe(MOST_OPEN / 6);
});

test("a change too large for one message hands the buffer over whole, its edits from 0", async () => {
  const { sent, send } = recorder();
  const sync = startCodeSync(send, text("x"));
  syncs.push(sync);
  // 6 bytes each as JSON writes them: past `MOST_TEXT`, though its own bytes are not.
  const big = "\u0001".repeat(200_000);
  const after = text(`${big}x`);
  sync.edit(ChangeSet.of([{ from: 0, insert: big }], 1), after);
  await wait(FLUSH_MS + 20);
  expect(sent.slice(1)).toEqual([["open", `${big}x`]]);
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], after.length), text(`a${big}x`));
  await wait(FLUSH_MS + 20);
  expect(sent[2]?.slice(0, 2)).toEqual(["edit", 1]);
  // What fits goes as edits, cut by its JSON size.
  expect(
    batches([
      { from: 0, to: 0, text: big.slice(0, 100_000) },
      { from: 0, to: 0, text: big.slice(0, 100_000) },
    ]),
  ).toHaveLength(2);
});

test("the seq the service has the buffer at, none while edits wait to go", async () => {
  const { send } = recorder();
  const sync = startCodeSync(send, text("x"));
  syncs.push(sync);
  expect(sync.settled()).toBe(0);
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], 1), text("ax"));
  expect(sync.settled()).toBeNull();
  await wait(FLUSH_MS + 20);
  expect(sync.settled()).toBe(1);
  sync.reopen(text("b"));
  expect(sync.settled()).toBe(0);
});

test("an outline asks about the buffer as it is: the edits waiting go first (30.4c)", async () => {
  const { sent, send } = recorder();
  const sync = startCodeSync(send, text("x"));
  syncs.push(sync);
  sync.outline(1);
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], 1), text("ax"));
  sync.outline(2);
  expect(sent.slice(1)).toEqual([
    ["outline", 1, 0],
    ["edit", 1, [{ from: 0, to: 0, text: "a" }]],
    ["outline", 2, 1],
  ]);
  // Nothing left to send later.
  await wait(FLUSH_MS + 20);
  expect(sent).toHaveLength(4);
  // What it hands back cancels that ask.
  sync.outline(3)();
  expect(sent.slice(4)).toEqual([
    ["outline", 3, 1],
    ["cancel", 3],
  ]);
});

test("query ids grow, one counter for every kind of query (30.4c)", () => {
  const first = nextQueryId();
  expect(nextQueryId()).toBe(first + 1);
  expect(first).toBeGreaterThan(0);
});

test("an open file's sync is found by its key until it is forgotten, not by another's", () => {
  const { send } = recorder();
  const first = startCodeSync(send, text("x"));
  const second = startCodeSync(send, text("x"));
  syncs.push(first, second);
  const forgetFirst = keepCodeSync("k", first);
  expect(codeSyncOf("k")).toBe(first);
  const forgetSecond = keepCodeSync("k", second);
  // The first's going leaves the second's in place.
  forgetFirst();
  expect(codeSyncOf("k")).toBe(second);
  forgetSecond();
  expect(codeSyncOf("k")).toBeUndefined();
});

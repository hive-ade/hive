import { afterEach, expect, test } from "bun:test";
import { ChangeSet, Text } from "@codemirror/state";
import type { CodeChange } from "../protocol";
import {
  batches,
  type CodeSend,
  FLUSH_MS,
  MOST_CHANGES,
  MOST_TEXT,
  MOST_UNITS,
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
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], 7));
  sync.edit(ChangeSet.of([{ from: 8, insert: "b" }], 8));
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
  sync.edit(ChangeSet.of([{ from: 0, to: 1 }], 9));
  await wait(FLUSH_MS + 20);
  expect(sent[2]).toEqual(["edit", 2, [{ from: 0, to: 1, text: "" }]]);
});

test("a reopen and a close drop the edits not sent yet", async () => {
  const { sent, send } = recorder();
  const sync = startCodeSync(send, text("x"));
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], 1));
  sync.reopen(text("ax"));
  sync.edit(ChangeSet.of([{ from: 0, insert: "b" }], 1));
  sync.close();
  sync.close();
  await wait(FLUSH_MS + 20);
  expect(sent).toEqual([["open", "x"], ["open", "ax"], ["close"], ["close"]]);
});

test("a reopen counts the edits from 1 again, as the service does", async () => {
  const { sent, send } = recorder();
  const sync = startCodeSync(send, text("x"));
  syncs.push(sync);
  sync.edit(ChangeSet.of([{ from: 0, insert: "a" }], 1));
  await wait(FLUSH_MS + 20);
  sync.reopen(text("ax"));
  sync.edit(ChangeSet.of([{ from: 0, insert: "b" }], 2));
  await wait(FLUSH_MS + 20);
  expect(sent.map((s) => s.slice(0, 2))).toEqual([
    ["open", "x"],
    ["edit", 1],
    ["open", "ax"],
    ["edit", 1],
  ]);
});

test("a buffer too long for any server opens as a text none may see", () => {
  const { sent, send } = recorder();
  syncs.push(startCodeSync(send, text("x".repeat(MOST_UNITS + 1))));
  syncs.push(startCodeSync(send, text("x".repeat(MOST_UNITS))));
  expect(sent[0]).toEqual(["open", "\0"]);
  expect(String(sent[1]?.[1]).length).toBe(MOST_UNITS);
});

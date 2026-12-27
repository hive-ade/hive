import { expect, test } from "bun:test";
import type { NoteTarget, ServiceMessage } from "../protocol";
import { MOCK_TURN, mockResume, NOTE_LIMIT } from "./mockResume";

const tree: NoteTarget = { kind: "worktree", path: "/r" };
const session: NoteTarget = { kind: "session", id: "s" };

function service(why: (target: NoteTarget) => string | null = () => null) {
  const sent: ServiceMessage[] = [];
  const fake = mockResume((m) => void sent.push(m), why);
  /** The last message sent, and none before it since the last call. */
  const last = () => {
    const [message, ...more] = sent.splice(0);
    expect(more).toEqual([]);
    return message;
  };
  return { ...fake, last };
}

test("a card holds the fake agent's last turn", async () => {
  const { transport, last } = service();
  await transport.getResumeCard("s");
  expect(last()).toEqual({ type: "resume_card", id: "s", ...MOCK_TURN });
});

test("a note is one line of at most 500 characters, replaced and deleted by its target", async () => {
  const { transport, last, welcome } = service();
  welcome();
  expect(last()).toBeUndefined();
  await transport.setNote(tree, " for\n the demo ");
  const mine = { target: tree, text: "for the demo" };
  expect(last()).toEqual({ type: "notes", items: [mine] });
  await transport.setNote(session, "x".repeat(NOTE_LIMIT));
  const long = { target: session, text: "x".repeat(NOTE_LIMIT) };
  expect(last()).toEqual({ type: "notes", items: [mine, long] });
  await transport.setNote(session, "x".repeat(NOTE_LIMIT + 1));
  const cut = { target: session, text: `${"x".repeat(NOTE_LIMIT - 1)}…` };
  expect(last()).toEqual({ type: "notes", items: [mine, cut] });
  await transport.setNote(session, " ");
  expect(last()).toEqual({ type: "notes", items: [mine] });
  welcome();
  expect(last()).toEqual({ type: "notes", items: [mine] });
});

test("a worktree's note follows its rename and goes with it", async () => {
  const { transport, last, moved } = service();
  await transport.setNote(tree, "a");
  last();
  await transport.setNote(session, "b");
  last();
  moved("/other", "/new");
  moved("/other", null);
  expect(last()).toBeUndefined();
  moved("/r", "/new");
  const its = { target: session, text: "b" };
  const renamed = { target: { kind: "worktree", path: "/new" }, text: "a" };
  expect(last()).toEqual({ type: "notes", items: [renamed, its] } as ServiceMessage);
  moved("/new", null);
  expect(last()).toEqual({ type: "notes", items: [its] });
});

test("a refused note says why", async () => {
  const { transport, last } = service(() => "/x is not a worktree of a followed project");
  await transport.setNote({ kind: "worktree", path: "/x" }, "a");
  const message = "Cannot save the note: /x is not a worktree of a followed project";
  expect(last()).toEqual({ type: "note_failed", message });
});

import type { Note, NoteTarget, ResumeTurn, ServiceMessage } from "../protocol";
import type { Transport } from "./index";

// The fake service's resume cards and notes (36.12), as `hive::resume_card` and `hive::notes`.

/** The last turn of every fake agent. */
export const MOCK_TURN: ResumeTurn = {
  prompt: "Keep the original URL when the login redirects.\nThen run the tests.",
  answer: "The redirect now keeps the original URL; tests pass.\n\nI left the old helper in place.",
  files: { paths: ["src/auth/redirect.ts", "src/auth/session.ts"], total: 2 },
};

/** The most characters of a note (`hive::notes::NOTE_LIMIT`). */
export const NOTE_LIMIT = 500;

const same = (a: NoteTarget, b: NoteTarget) => JSON.stringify(a) === JSON.stringify(b);

/** `text` as the service keeps a note: one plain line. */
function oneLine(text: string): string {
  const line = text.replace(/\s+/g, " ").trim();
  return line.length > NOTE_LIMIT ? `${line.slice(0, NOTE_LIMIT - 1)}…` : line;
}

/**
 * The notes of a fake service: `later` sends an answer, `why` says why a target takes no note
 * (null when it does).
 */
export function mockResume(
  later: (message: ServiceMessage) => void,
  why: (target: NoteTarget) => string | null,
) {
  let notes: Note[] = [];
  const send = () => later({ type: "notes", items: notes });
  return {
    /** After the `welcome`: only when there are some. */
    welcome() {
      if (notes.length > 0) send();
    },
    /** A renamed worktree's note follows it; a removed one's goes (`to` null). */
    moved(from: string, to: string | null) {
      const kept = notes.flatMap((note) => {
        if (!same(note.target, { kind: "worktree", path: from })) return [note];
        return to === null ? [] : [{ ...note, target: { kind: "worktree" as const, path: to } }];
      });
      if (JSON.stringify(kept) === JSON.stringify(notes)) return;
      notes = kept;
      send();
    },
    transport: {
      async getResumeCard(id) {
        later({ type: "resume_card", id, ...MOCK_TURN });
      },
      async setNote(target, text) {
        const refused = why(target);
        if (refused !== null) {
          return later({ type: "note_failed", message: `Cannot save the note: ${refused}` });
        }
        const line = oneLine(text);
        const others = notes.filter((note) => !same(note.target, target));
        notes = line ? [...others, { target, text: line }] : others;
        send();
      },
    } satisfies Pick<Transport, "getResumeCard" | "setNote">,
  };
}

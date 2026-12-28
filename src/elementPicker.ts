import { transport } from "./transport";
import type { Quote } from "./viewer/quote";

// 38.14: pointing at an element of the previewed page. The app asks the page's frame (Rust,
// `src-tauri/src/picker.rs`); the UI sends a point or a step and draws what comes back. All of
// it is the page's word.

/** Mirrors `hive_protocol::element::Ask`. */
export type PickAsk =
  { kind: "point"; x: number; y: number } | { kind: "step"; to: PickStep } | { kind: "choose" };

export type PickStep = "parent" | "child" | "next" | "previous";

/** Mirrors `hive_protocol::element::Problem`. */
export type PickProblem = "gone" | "moved" | "slow" | "busy" | "failed";

/** Mirrors `hive_protocol::element::Picked`. */
export type Picked = {
  page: string;
  selector: string;
  matches: number;
  text: string;
  hint: {
    component: string | null;
    file: string | null;
    line: number | null;
    used: boolean;
  } | null;
};

/** Mirrors `hive_protocol::element::Shown`. */
export type ShownElement = {
  tag: string;
  /** Left, top, width and height in the frame, in CSS pixels. */
  box: [number, number, number, number];
  picked: Picked;
};

/** The app's answer: the element there (null: none), or why there is no answer. */
export type PickAnswer = { element: ShownElement | null } | { problem: PickProblem };

/** The reference to `picked`, for an agent of `worktree`. */
export const elementQuote = (worktree: string, picked: Picked, note: string): Quote => ({
  kind: "element",
  worktree,
  picked,
  note,
});

/** Why the page at `port` gave no element, in the user's words. */
export function problemText(problem: PickProblem, port: number): string {
  switch (problem) {
    case "gone":
      return `No page here: is a server running on localhost:${port}? Reload the preview once it is.`;
    case "moved":
      return `The page left localhost:${port}. Reload the preview to go back.`;
    case "failed":
      return "The page gave no usable answer.";
    default:
      return "The page does not answer.";
  }
}

/** Most questions that wait: a key held down asks faster than a slow page answers. */
const WAITING = 8;

/**
 * Asks the page at `port` one question at a time, in order, and hands each answer to `show`. A
 * hover not asked yet gives way to what comes after it, and after an answer without an element
 * nothing that was to follow it is asked.
 */
export function pageAsker(port: number, show: (answer: PickAnswer, ask: PickAsk) => void) {
  let waiting: PickAsk[] = [];
  let asking = false;
  let over = false;
  const run = async () => {
    asking = true;
    for (let ask = waiting.shift(); ask; ask = waiting.shift()) {
      const failed = (): PickAnswer => ({ problem: "failed" });
      const answer = await transport.pickElement(port, ask).catch(failed);
      if (over) return;
      if (!("element" in answer && answer.element)) waiting = [];
      show(answer, ask);
    }
    asking = false;
  };
  return {
    /** The element under the pointer. */
    hover(x: number, y: number) {
      const last = waiting.at(-1);
      if (last?.kind === "point") waiting.pop();
      // A pick is on its way: the pointer no longer counts.
      else if (last?.kind === "choose") return;
      this.ask({ kind: "point", x, y });
    },
    ask(...asks: PickAsk[]) {
      waiting = [...waiting, ...asks].slice(0, WAITING);
      if (!asking) void run();
    },
    stop() {
      over = true;
      waiting = [];
    },
  };
}

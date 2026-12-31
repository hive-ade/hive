import { inTerminal } from "../terminals";

// What a send to an agent (28.21, 38.10) leaves of the Enter that started it. The agent's terminal
// has the keyboard at once, so the key still held, or pressed twice, would submit the text there:
// that is the user's to do, once they have seen it (#52). A question opened on its action by that
// Enter (39.14) is answered no more by it.

/** How long after an Enter another one may be the same double press, or after a send one that was
 * pressed before the text was seen (ms). */
export const DOUBLE_PRESS = 500;

/** When the last Enter was pressed, repeated or released (`Event.timeStamp`). */
let last = Number.NEGATIVE_INFINITY;
/** Whether the last key event is a held Enter's repeat. */
let repeats = false;
/** Which keys are kept back: a send gave a terminal the keyboard, or a question opened on its
 * action, and none was pressed for it since. */
let guarded: ((event: KeyboardEvent) => boolean) | null = null;
/** When that was (`performance.now()`, the clock of `Event.timeStamp`). */
let guardedAt = 0;

function track(event: KeyboardEvent): void {
  const enter = event.key === "Enter";
  repeats = enter && event.type === "keydown" && event.repeat;
  const since = event.timeStamp - Math.max(last, guardedAt);
  if (enter) last = event.timeStamp;
  if (event.type !== "keydown" || !guarded?.(event)) return;
  if (event.repeat || since < DOUBLE_PRESS) {
    event.preventDefault();
    event.stopImmediatePropagation();
  } else guarded = null;
}

// On the window and first, before xterm's own on its textarea.
window.addEventListener("keydown", track, { capture: true });
window.addEventListener("keyup", track, { capture: true });
// Its release goes to another window: a click there and back is no repeat's.
window.addEventListener("blur", () => {
  repeats = false;
});

/** Whether what runs now was started by a held Enter's repeat: no send is. */
export const enterRepeats = (): boolean => repeats;

/** A send shows the agent's terminal: nothing of the Enter that started it reaches it,
 * nor one too soon for the user to have seen the text. */
export function guardEnter(): void {
  guard((event) => event.key === "Enter" && inTerminal(event.target));
}

/** A question opened on its action: nothing of the key that opened it, held or pressed twice,
 * answers it, nor one too soon for the user to have read it. Space presses a button too. */
export function guardQuestion(): void {
  guard(
    ({ key, target }) =>
      (key === "Enter" || key === " ") && target instanceof Element && !!target.closest("dialog"),
  );
}

function guard(keys: (event: KeyboardEvent) => boolean): void {
  guarded = keys;
  guardedAt = performance.now();
}

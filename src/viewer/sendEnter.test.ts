import { afterAll, beforeEach, expect, spyOn, test } from "bun:test";
import { DOUBLE_PRESS, enterRepeats, guardEnter, guardQuestion } from "./sendEnter";

const pane = document.createElement("div");
pane.className = "xterm";
const terminal = pane.appendChild(document.createElement("textarea"));
const field = document.createElement("input");
const question = document.createElement("dialog");
const action = question.appendChild(document.createElement("button"));
document.body.append(pane, field, question);

/** The keys that reached the terminal or the field. */
const got: string[] = [];
for (const el of [terminal, field, action])
  el.addEventListener("keydown", (event) => got.push((event as KeyboardEvent).key));

// After every send of the test files before, whose own copies of the module listen here too.
let now = performance.now();
// One clock for the events and the sends, as in a browser.
const clock = spyOn(performance, "now").mockImplementation(() => now);
afterAll(() => clock.mockRestore());

/** One key event on `el`, `after` ms from the last one; whether the browser may act on it. */
function key(el: HTMLElement, type: string, after: number, init: KeyboardEventInit = {}): boolean {
  now += after;
  const options = { key: "Enter", bubbles: true, cancelable: true, ...init };
  const event = new KeyboardEvent(type, options);
  Object.defineProperty(event, "timeStamp", { value: now });
  return el.dispatchEvent(event);
}

beforeEach(() => {
  // A press of its own, long after: nothing is guarded any more.
  key(terminal, "keydown", 10_000);
  key(terminal, "keyup", 10);
  now += 10_000;
  got.length = 0;
});

test("a held Enter that sent never reaches the terminal, the next one does", () => {
  key(field, "keydown", 0);
  guardEnter();
  // Its first repeat may come late.
  expect(key(terminal, "keydown", DOUBLE_PRESS + 100, { repeat: true })).toBe(false);
  expect(key(terminal, "keydown", 30, { repeat: true })).toBe(false);
  key(terminal, "keyup", 30);
  expect(key(terminal, "keydown", DOUBLE_PRESS - 1)).toBe(false);
  key(terminal, "keyup", 50);
  expect(got).toEqual(["Enter"]);
  // The user's own, and what they hold from there on.
  expect(key(terminal, "keydown", DOUBLE_PRESS)).toBe(true);
  expect(key(terminal, "keydown", 30, { repeat: true })).toBe(true);
  key(terminal, "keyup", 30);
  expect(key(terminal, "keydown", 30)).toBe(true);
  expect(got).toEqual(["Enter", "Enter", "Enter", "Enter"]);
});

test("an Enter pressed for the first time just as the text lands is kept back", () => {
  // The answer took its time: no Enter for 10 s, then the paste.
  now += 10_000;
  guardEnter();
  expect(key(terminal, "keydown", 50)).toBe(false);
  key(terminal, "keyup", 0);
  expect(key(terminal, "keydown", DOUBLE_PRESS)).toBe(true);
  expect(got).toEqual(["Enter"]);
  // Pressed before the paste, handled after it.
  now += 10_000;
  guardEnter();
  expect(key(terminal, "keydown", -20)).toBe(false);
  expect(got).toEqual(["Enter"]);
});

test("only an Enter in a terminal after a send is kept back", () => {
  // No send: two quick ones are the user's.
  key(terminal, "keydown", 0);
  key(terminal, "keydown", 50);
  expect(got).toEqual(["Enter", "Enter"]);
  got.length = 0;
  // Other keys, and other fields, take what is typed.
  guardEnter();
  expect(key(terminal, "keydown", 50, { key: "a" })).toBe(true);
  expect(key(field, "keydown", 50)).toBe(true);
  expect(key(terminal, "keydown", 50)).toBe(false);
  expect(got).toEqual(["a", "Enter"]);
});

test("the Enter or Space that opened a question on its action never answers it", () => {
  key(field, "keydown", 0);
  guardQuestion();
  // Held, however late its repeats begin, then let go and pressed again at once.
  expect(key(action, "keydown", DOUBLE_PRESS + 100, { repeat: true })).toBe(false);
  key(action, "keyup", 30);
  expect(key(action, "keydown", DOUBLE_PRESS - 1)).toBe(false);
  key(action, "keyup", 10);
  // Other keys go through: Esc cancels at once.
  expect(key(action, "keydown", 10, { key: "Escape" })).toBe(true);
  expect(key(action, "keydown", DOUBLE_PRESS)).toBe(true);
  expect(key(action, "keydown", 10)).toBe(true);
  // Space answers at its release, so its second press counts from the question.
  now += 10_000;
  guardQuestion();
  expect(key(action, "keydown", DOUBLE_PRESS - 1, { key: " " })).toBe(false);
  expect(key(action, "keydown", 1, { key: " " })).toBe(true);
  // Outside the question nothing is kept back.
  guardQuestion();
  expect(key(terminal, "keydown", 10)).toBe(true);
  expect(key(field, "keydown", 10, { key: " " })).toBe(true);
});

test("a held Enter's repeats are told from a press", () => {
  key(field, "keydown", 0);
  expect(enterRepeats()).toBe(false);
  key(field, "keydown", 30, { repeat: true });
  expect(enterRepeats()).toBe(true);
  key(field, "keyup", 30);
  expect(enterRepeats()).toBe(false);
  // Its release may never come: macOS gives none with Cmd down, nor does another window.
  key(field, "keydown", 30, { repeat: true });
  key(field, "keyup", 30, { key: "Meta" });
  expect(enterRepeats()).toBe(false);
  key(field, "keydown", 30, { repeat: true });
  window.dispatchEvent(new Event("blur"));
  expect(enterRepeats()).toBe(false);
});

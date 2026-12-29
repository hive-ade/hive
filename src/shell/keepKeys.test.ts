import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { keepKeys, SPAN } from "./keepKeys";

const made: HTMLElement[] = [];
let stop = () => {};
let taken = 0;
let now = 0;
beforeEach(() => {
  taken = 0;
  now = 1000;
  spyOn(performance, "now").mockImplementation(() => now);
  spyOn(document, "hasFocus").mockReturnValue(true);
});
afterEach(() => {
  stop();
  spyOn(performance, "now").mockRestore();
  spyOn(document, "hasFocus").mockRestore();
  for (const el of made.splice(0)) el.remove();
});

function make<K extends keyof HTMLElementTagNameMap>(name: K): HTMLElementTagNameMap[K] {
  const el = document.createElement(name);
  el.tabIndex = 0;
  made.push(document.body.appendChild(el));
  return el;
}

const guard = (frame: HTMLIFrameElement, home: HTMLElement, limit = () => 3) => {
  stop = keepKeys(frame, { home: () => home, limit, taken: () => taken++ });
};

/** The app's window loses the keys: to `frame`, unless it gave them back already. */
async function steal(frame: HTMLElement | null) {
  frame?.focus();
  if (frame) expect(document.activeElement).toBe(frame);
  window.dispatchEvent(new Event("blur"));
  await new Promise((done) => setTimeout(done, 5));
}

test("the keys go back to what had them, else to their home", async () => {
  const [frame, note, send] = [make("iframe"), make("input"), make("button")];
  note.focus();
  guard(frame, note);
  await steal(frame);
  expect(document.activeElement).toBe(note);
  send.focus();
  await steal(frame);
  expect(document.activeElement).toBe(send);
  // What had them is gone: a menu.
  send.remove();
  await steal(frame);
  expect(document.activeElement).toBe(note);
  stop();
  await steal(frame);
  expect(document.activeElement).toBe(frame);
});

test("thefts close together tell of the page, even of one that gives the keys back at once", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let limit = 3;
  note.focus();
  guard(frame, note, () => limit);
  await steal(null);
  await steal(null);
  expect(taken).toBe(0);
  await steal(null);
  expect(taken).toBe(1);
  // Far apart, each is a page that loads again and focuses its field.
  taken = 0;
  now += SPAN;
  for (let i = 0; i < 5; i++) {
    now += SPAN / 2;
    await steal(frame);
  }
  expect(taken).toBe(0);
  // Fewer are borne: the one that says so counts.
  limit = 1;
  now += SPAN;
  await steal(frame);
  expect(taken).toBe(1);
  // Closed, it takes nothing any more.
  frame.remove();
  await steal(null);
  expect(taken).toBe(1);
});

test("the keys the page has at the start are taken, and are no theft", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  frame.focus();
  guard(frame, note, () => 1);
  expect([document.activeElement, taken]).toEqual([note, 0]);
});

test("another app and a dialog of the system's are no thieves", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  note.focus();
  guard(frame, note, () => 1);
  spyOn(document, "hasFocus").mockReturnValue(false);
  await steal(null);
  spyOn(document, "hasFocus").mockReturnValue(true);
  window.dispatchEvent(new Event("focus"));
  await new Promise((done) => setTimeout(done, 5));
  expect([document.activeElement, taken]).toEqual([note, 0]);
});

test("a page that takes the keys while another app has them is a thief", async () => {
  const [frame, note, other] = [make("iframe"), make("input"), make("iframe")];
  note.focus();
  guard(frame, note);
  spyOn(document, "hasFocus").mockReturnValue(false);
  await steal(frame);
  expect(document.activeElement).toBe(note);
  // Told of nothing until the user is back.
  frame.focus();
  spyOn(document, "hasFocus").mockReturnValue(true);
  window.dispatchEvent(new Event("focus"));
  await new Promise((done) => setTimeout(done, 5));
  expect([document.activeElement, taken]).toEqual([note, 0]);
  // Behind another frame, too.
  other.focus();
  window.dispatchEvent(new Event("focus"));
  await new Promise((done) => setTimeout(done, 5));
  expect([document.activeElement, taken]).toEqual([note, 1]);
});

test("a page that hands the keys on to another frame, to take them from there, is a thief", async () => {
  const [frame, note, other] = [make("iframe"), make("input"), make("iframe")];
  note.focus();
  guard(frame, note, () => 1);
  await steal(other);
  expect([document.activeElement, taken]).toEqual([note, 1]);
});

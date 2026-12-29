import { afterEach, expect, test } from "bun:test";
import { keepKeys, TAKEN } from "./keepKeys";

const made: HTMLElement[] = [];
let stop = () => {};
afterEach(() => {
  stop();
  for (const el of made.splice(0)) el.remove();
});

function make<K extends keyof HTMLElementTagNameMap>(name: K): HTMLElementTagNameMap[K] {
  const el = document.createElement(name);
  el.tabIndex = 0;
  made.push(document.body.appendChild(el));
  return el;
}

const settled = () => new Promise((done) => setTimeout(done, 5));

/** The page focuses itself: the app's window loses the keys to the frame. */
async function steal(frame: HTMLIFrameElement) {
  frame.focus();
  expect(document.activeElement).toBe(frame);
  window.dispatchEvent(new Event("blur"));
  await settled();
}

test("the keys go back to what had them, and a page that goes on taking them is told of", async () => {
  const [frame, note, send] = [make("iframe"), make("input"), make("button")];
  let taken = 0;
  note.focus();
  stop = keepKeys(
    frame,
    () => note,
    () => taken++,
  );
  await steal(frame);
  expect(document.activeElement).toBe(note);
  send.focus();
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([send, 0]);
  // What had them is gone (a menu): to its home.
  send.remove();
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([note, 1]);
  for (let i = 0; i < TAKEN; i++) await steal(frame);
  expect(taken).toBe(1);
  stop();
  await steal(frame);
  expect(document.activeElement).toBe(frame);
});

test("the keys the page has at the start are taken; another app's are left alone", async () => {
  const [frame, note, other] = [make("iframe"), make("input"), make("button")];
  frame.focus();
  stop = keepKeys(
    frame,
    () => note,
    () => {},
  );
  await settled();
  expect(document.activeElement).toBe(note);
  other.focus();
  window.dispatchEvent(new Event("blur"));
  await settled();
  expect(document.activeElement).toBe(other);
});

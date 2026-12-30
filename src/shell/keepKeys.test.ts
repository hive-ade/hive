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

/** A guard of a page the user may use: `ago` is how long since the mouse was pressed. */
function useGuard(frame: HTMLIFrameElement, ago: () => Promise<number | null>, limit = 2) {
  stop = keepKeys(frame, { limit: () => limit, taken: () => taken++, sincePress: ago });
}
const point = (at: HTMLElement) => {
  at.dispatchEvent(new Event("pointerover", { bubbles: true }));
};
const key = (at: HTMLElement, name: string, prevent = false) => {
  const e = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true });
  if (prevent) e.preventDefault();
  at.dispatchEvent(e);
};

test("a page keeps the keyboard a press over it gave, until Hive has it again (38.25)", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let ago = 5;
  note.focus();
  useGuard(frame, async () => ago);
  key(note, "a");
  now += 50;
  point(frame);
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([frame, 0]);
  // The window loses it to another app and back: still the user's.
  ago = 60_000;
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  // Hive has it again: a page that takes it now is a thief, the pointer over it or not.
  note.focus();
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([note, 0]);
  // However long after.
  now += 100 * SPAN;
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([note, 1]);
});

test("a page the user uses again starts from no theft", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let ago = 60_000;
  note.focus();
  useGuard(frame, async () => ago);
  await steal(frame);
  ago = 5;
  now += 50;
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  note.focus();
  ago = 60_000;
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([note, 0]);
});

test("a press in Hive, an old one, or one with the pointer elsewhere gives a page nothing", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let ago = 0;
  let asked = 0;
  note.focus();
  useGuard(
    frame,
    async () => {
      asked++;
      return ago;
    },
    99,
  );
  const refused = async () => {
    await steal(frame);
    expect(document.activeElement).toBe(note);
  };
  // Pressed in Hive, 100 ms before the page took it as the pointer came over.
  note.dispatchEvent(new Event("pointerdown", { bubbles: true }));
  now += 100;
  ago = 100;
  point(frame);
  await refused();
  now += 5000;
  ago = 1000;
  await refused();
  expect(asked).toBe(2);
  ago = 999;
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  note.focus();
  point(note);
  ago = 5;
  await refused();
  expect(asked).toBe(3);
});

test("where the app cannot tell of a press the pointer does; one that fails or is silent is no press", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  const answers = [
    () => Promise.resolve(null),
    () => Promise.reject(new Error("no app")),
    () => new Promise<null>(() => {}),
  ];
  let at = 0;
  note.focus();
  useGuard(frame, () => (answers[at] as () => Promise<null>)(), 99);
  point(frame);
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  note.focus();
  at = 1;
  await steal(frame);
  expect(document.activeElement).toBe(note);
  at = 2;
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  await new Promise((done) => setTimeout(done, 300));
  expect(document.activeElement).toBe(note);
});

test("Tab leads into a page, but not one a terminal took, a late one, nor another key", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  useGuard(frame, async () => 60_000, 99);
  const after = async (press: () => void) => {
    note.focus();
    press();
    await steal(frame);
    return document.activeElement === frame;
  };
  expect(await after(() => key(note, "Tab"))).toBe(true);
  expect(await after(() => key(note, "Tab", true))).toBe(false);
  expect(await after(() => key(note, "a"))).toBe(false);
  const late = () => {
    key(note, "Tab");
    now += 100;
  };
  expect(await after(late)).toBe(false);
  // It went to a field of Hive's.
  const next = make("input");
  const moved = () => {
    key(note, "Tab");
    next.focus();
  };
  expect(await after(moved)).toBe(false);
});

test("a page the user was in when the guard starts keeps the keyboard", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  frame.focus();
  useGuard(frame, async () => 60_000);
  expect(document.activeElement).toBe(frame);
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  // A press on Hive's page where nothing takes the focus.
  frame.blur();
  window.dispatchEvent(new Event("focus"));
  await steal(frame);
  expect(document.activeElement).not.toBe(frame);
  note.focus();
});

test("each preview's guard counts its own page's thefts, and those of no page", async () => {
  const [frame, other, note] = [make("iframe"), make("iframe"), make("input")];
  note.focus();
  useGuard(frame, async () => 60_000, 1);
  await steal(other);
  expect([document.activeElement, taken]).toEqual([note, 0]);
  await steal(null);
  expect(taken).toBe(1);
});

test("a guard that ended while the app was asked does nothing more", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let answer = (_: number | null) => {};
  note.focus();
  useGuard(frame, () => new Promise((done) => (answer = done)), 1);
  await steal(frame);
  stop();
  answer(60_000);
  await new Promise((done) => setTimeout(done, 5));
  expect([document.activeElement, taken]).toEqual([frame, 0]);
});

test("the user who left a page before the app answered is not brought back to it", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let answer = (_: number | null) => {};
  note.focus();
  useGuard(frame, () => new Promise((done) => (answer = done)));
  await steal(frame);
  note.focus();
  answer(null);
  await new Promise((done) => setTimeout(done, 5));
  expect(document.activeElement).toBe(note);
  // Nor is the page given the keyboard for later.
  point(note);
  await steal(frame);
  expect(document.activeElement).toBe(note);
});

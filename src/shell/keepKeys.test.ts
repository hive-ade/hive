import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { emit } from "@tauri-apps/api/event";
import { clearMocks, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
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

/** What the app says of the mouse, in a test that has it silent or failing. */
type Answer = () => Promise<number | null>;
/** A guard of a page the user may use: `ago` is how long since the mouse was pressed. */
function guardPage(frame: HTMLIFrameElement, ago: Answer, limit = 2, first = true) {
  stop = keepKeys(frame, { limit: () => limit, taken: () => taken++, sincePress: ago, first });
}
const LONG = 60_000;
const send = (at: EventTarget, name: string, to?: EventTarget) =>
  at.dispatchEvent(new MouseEvent(name, { bubbles: true, relatedTarget: to ?? null }));
const point = (at: HTMLElement) => send(at, "pointerover");
const key = (at: HTMLElement, name: string, prevent = false) => {
  const e = new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true });
  if (prevent) e.preventDefault();
  at.dispatchEvent(e);
};
/** Something of Hive's has the keys and is typed in, then the time given goes by. */
const type = (at: HTMLElement, then = 100) => {
  at.focus();
  key(at, "a");
  now += then;
};
const front = (is: boolean) => {
  spyOn(document, "hasFocus").mockReturnValue(is);
  window.dispatchEvent(new Event(is ? "focus" : "blur"));
};
const settle = (ms = 5) => new Promise((done) => setTimeout(done, ms));

test("a page keeps the keyboard a press over it gave, until Hive has it again (38.25)", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let ago = 5;
  guardPage(frame, async () => ago);
  type(note);
  point(frame);
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([frame, 0]);
  ago = LONG;
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  // Hive has it again: a page that takes it now is a thief, the pointer over it or not.
  type(note);
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([note, 0]);
  // However long after.
  now += 100 * SPAN;
  type(note);
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([note, 1]);
});

test("a page the user uses again starts from no theft", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let ago = LONG;
  guardPage(frame, async () => ago);
  type(note);
  await steal(frame);
  ago = 5;
  now += 100;
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  ago = LONG;
  type(note);
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([note, 0]);
});

test("a press in Hive, an old one, or one with the pointer elsewhere gives a page nothing", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let ago = 100;
  let asked = 0;
  note.focus();
  const answer = async () => {
    asked++;
    return ago;
  };
  guardPage(frame, answer, 99);
  const refused = async () => {
    await steal(frame);
    expect(document.activeElement).toBe(note);
  };
  // Pressed in Hive, 100 ms before the page took it as the pointer came over.
  send(note, "pointerdown");
  now += 100;
  point(frame);
  await refused();
  now += 5000;
  ago = 1000;
  await refused();
  now += 5000;
  ago = 999;
  await steal(frame);
  expect([document.activeElement, asked]).toEqual([frame, 3]);
  now += 100;
  note.focus();
  now += 100;
  ago = 5;
  point(note);
  await refused();
  // Out of Hive's window, over the page last.
  point(frame);
  send(frame, "pointerout");
  await refused();
  expect(asked).toBe(3);
  // What it was over is gone: not known.
  const row = make("button");
  point(row);
  row.remove();
  now += 100;
  await steal(frame);
  expect([document.activeElement, asked]).toEqual([frame, 4]);
});

test("a press older than the focus Hive has gives a page nothing", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  guardPage(frame, async () => 100);
  now += 1000;
  note.focus();
  now += 50;
  point(frame);
  await steal(frame);
  expect(document.activeElement).toBe(note);
});

test("a press in another app gives a page nothing; one after Hive is back in front does", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let ago = 100;
  guardPage(frame, async () => ago, 99);
  type(note);
  point(frame);
  now += 5000;
  front(false);
  await steal(frame);
  expect(document.activeElement).toBe(note);
  now += 5000;
  // The press that brought Hive back.
  front(true);
  now += 50;
  await steal(frame);
  expect(document.activeElement).toBe(note);
  // The pointer has not moved, so what it is over is not known: a press now is.
  now += 500;
  ago = 5;
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  // The app told of a press, and Hive was no longer in front.
  type(note);
  point(frame);
  stop();
  guardPage(frame, async () => {
    spyOn(document, "hasFocus").mockReturnValue(false);
    return 5;
  });
  now += 50;
  await steal(frame);
  expect(document.activeElement).toBe(note);
});

test("in the app its word that Hive is behind or in front counts, before the page knows", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  const g = globalThis as { isTauri?: boolean };
  g.isTauri = true;
  mockWindows("main");
  mockIPC(() => {}, { shouldMockEvents: true });
  let ago = 100;
  try {
    guardPage(frame, async () => ago, 99);
    await settle();
    type(note);
    point(frame);
    now += 5000;
    // The page still says it has the focus, both times.
    await emit("tauri://blur");
    now += 100;
    ago = 20;
    // A press in the other app, and the page takes the focus.
    await steal(frame);
    expect(document.activeElement).toBe(note);
    now += 5000;
    ago = 20;
    await emit("tauri://focus");
    // The press that brought Hive back.
    now += 5;
    await steal(frame);
    expect(document.activeElement).toBe(note);
    // A real click, the pointer not moved.
    now += 500;
    await steal(frame);
    expect(document.activeElement).toBe(frame);
  } finally {
    stop();
    stop = () => {};
    // The app is told a moment later that nothing listens.
    await settle();
    clearMocks();
    delete g.isTauri;
  }
});

test("out of the app a theft counts though only hasFocus() tells Hive is back", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  guardPage(frame, async () => LONG, 1);
  type(note);
  front(false);
  await settle();
  expect(taken).toBe(0);
  // As the focus goes from one document to another: no event says it is back.
  spyOn(document, "hasFocus").mockReturnValue(true);
  await steal(null);
  expect(taken).toBe(1);
});

test("a click just after a page's theft gives it the keyboard: the guard's return is no input", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let ago = LONG;
  guardPage(frame, async () => ago, 99);
  type(note);
  await steal(frame);
  expect(document.activeElement).toBe(note);
  // As the browser tells the page the focus is back; Hive was in front all along.
  window.dispatchEvent(new Event("focus"));
  now += 20;
  ago = 5;
  await steal(frame);
  expect(document.activeElement).toBe(frame);
});

test("nor is the return of another preview's guard", async () => {
  const [frame, other, note] = [make("iframe"), make("iframe"), make("input")];
  let ago = LONG;
  guardPage(other, async () => ago, 99);
  const stopOther = stop;
  guardPage(frame, async () => ago, 99);
  try {
    type(note);
    await steal(frame);
    expect(document.activeElement).toBe(note);
    now += 20;
    ago = 5;
    await steal(frame);
    expect(document.activeElement).toBe(frame);
  } finally {
    stopOther();
  }
});

test("a key Hive's page is given as a page takes the focus goes to what had it", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let used = LONG;
  guardPage(frame, async () => used, 99);
  const heard: string[] = [];
  const all = (e: KeyboardEvent) => heard.push(`${(e.target as Element).tagName} ${e.key}`);
  const own = (e: KeyboardEvent) => {
    if (e.key === "x") e.preventDefault();
  };
  window.addEventListener("keydown", all);
  note.addEventListener("keydown", own);
  /** A key sent to the page's body; whether the browser goes on with it. */
  const press = (name: string) =>
    document.body.dispatchEvent(
      new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }),
    );
  try {
    type(note);
    heard.length = 0;
    // The focus is already the frame's, and the window has yet to tell.
    frame.focus();
    expect(press("x")).toBe(false);
    expect(document.activeElement).toBe(note);
    // One nobody took is typed by the browser, where the focus now is.
    frame.focus();
    expect(press("y")).toBe(true);
    expect(document.activeElement).toBe(note);
    // Once each, and not on the body.
    expect(heard).toEqual(["INPUT x", "INPUT y"]);
    // The user's own page is left alone.
    now += 5000;
    used = 5;
    await steal(frame);
    expect(document.activeElement).toBe(frame);
    press("x");
    expect(document.activeElement).toBe(frame);
  } finally {
    window.removeEventListener("keydown", all);
  }
});

test("a press as old as Hive's own last one is Hive's, whichever clock reads later", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let ago = 50;
  guardPage(frame, async () => ago, 99);
  type(note, 100);
  await steal(frame);
  expect(document.activeElement).toBe(note);
  now += 100;
  ago = 49;
  await steal(frame);
  expect(document.activeElement).toBe(frame);
});

test("where the app cannot tell of a press the pointer does, but not while the user types", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  guardPage(frame, async () => null, 1);
  type(note, 600);
  point(frame);
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  // Nor when what it is over is not known.
  type(note, 600);
  front(false);
  await settle();
  front(true);
  now += 600;
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([note, 0]);
  point(frame);
  type(note, 249);
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([note, 1]);
});

test("a command that fails gives a page nothing, and counts a quarter", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  guardPage(frame, () => Promise.reject(new Error("no app")), 1);
  for (let i = 1; i <= 4; i++) {
    type(note);
    await steal(frame);
    expect([document.activeElement, taken]).toEqual([note, i < 4 ? 0 : 1]);
  }
});

test("an app that is silent gives a page nothing; one that is late is heard", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let answer: Answer = () => new Promise(() => {});
  guardPage(frame, () => answer(), 1);
  note.focus();
  await steal(frame);
  await settle(900);
  expect(document.activeElement).toBe(frame);
  await settle(300);
  // Nothing was typed: a quarter.
  expect([document.activeElement, taken]).toEqual([note, 0]);
  type(note);
  await steal(frame);
  await settle(1200);
  expect([document.activeElement, taken]).toEqual([note, 1]);
  // The thread was held for longer than the wait: the answer comes in just after.
  answer = async () => {
    await settle(1020);
    return 5;
  };
  type(note, 100);
  await steal(frame);
  await settle(1150);
  expect([document.activeElement, taken]).toEqual([frame, 1]);
});

test("a page that takes the focus while nothing is typed is closed late, unless it holds the thread", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  guardPage(frame, async () => LONG);
  note.focus();
  for (let i = 1; i < 8; i++) {
    await steal(frame);
    expect([document.activeElement, taken]).toEqual([note, 0]);
  }
  await steal(frame);
  expect(taken).toBe(1);
  stop();
  taken = 0;
  guardPage(frame, async () => {
    now += 250;
    return LONG;
  });
  await steal(frame);
  await steal(frame);
  expect(taken).toBe(1);
  // Typed in 5 s before.
  stop();
  taken = 0;
  guardPage(frame, async () => LONG);
  type(note, SPAN);
  await steal(frame);
  await steal(frame);
  expect(taken).toBe(1);
});

test("a check under way is not put off by a page that takes the focus again and again", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  guardPage(frame, async () => LONG);
  type(note);
  frame.focus();
  let blurs = 0;
  const loop = setInterval(() => {
    blurs++;
    window.dispatchEvent(new Event("blur"));
  });
  for (let i = 0; i < 50 && document.activeElement !== note; i++) await settle(1);
  clearInterval(loop);
  expect(document.activeElement).toBe(note);
  expect(blurs).toBeLessThan(10);
});

test("a page that takes the focus again while the app is asked is looked at again", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let answer = (_: number | null) => {};
  guardPage(frame, () => new Promise((done) => (answer = done)), 2);
  type(note);
  await steal(frame);
  // Taken back at once after it was refused, with nothing told of it.
  note.addEventListener("focus", () => queueMicrotask(() => frame.focus()), { once: true });
  answer(LONG);
  await settle();
  answer(LONG);
  await settle();
  expect([document.activeElement, taken]).toEqual([note, 1]);
});

test("Tab leads into a page, but not one a terminal took, a late one, nor another key", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  guardPage(frame, async () => LONG, 99);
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

test("a page the user was in when its first guard starts keeps the keyboard; at a later one not", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  frame.focus();
  guardPage(frame, async () => LONG);
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  // A press on Hive's page where nothing takes the focus.
  frame.blur();
  window.dispatchEvent(new Event("focus"));
  await steal(frame);
  expect(document.activeElement).not.toBe(frame);
  // As the pointing ends, by a press just before.
  frame.focus();
  stop();
  guardPage(frame, async () => 20, 2, false);
  expect(document.activeElement).not.toBe(frame);
  now += 10;
  await steal(frame);
  expect(document.activeElement).not.toBe(frame);
  note.focus();
});

test("the keyboard one page passes to another is still the pages'", async () => {
  const [frame, other, note] = [make("iframe"), make("iframe"), make("input")];
  let ago = 5;
  guardPage(frame, async () => ago);
  type(note);
  await steal(other);
  ago = LONG;
  await steal(frame);
  expect([document.activeElement, taken]).toEqual([frame, 0]);
});

test("a dialog that closes gives a page the keyboard it had, and no other", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  const dialog = make("dialog");
  const field = dialog.appendChild(document.createElement("input"));
  const open = () => {
    dialog.setAttribute("open", "");
    field.focus();
  };
  frame.focus();
  guardPage(frame, async () => LONG, 99);
  open();
  key(field, "a");
  await steal(frame);
  expect(document.activeElement).toBe(field);
  dialog.removeAttribute("open");
  await steal(frame);
  expect(document.activeElement).toBe(frame);
  // Hive had it before the dialog, or has had it since.
  note.focus();
  open();
  dialog.removeAttribute("open");
  await steal(frame);
  expect(document.activeElement).not.toBe(frame);
  stop();
  frame.focus();
  guardPage(frame, async () => LONG, 99);
  open();
  dialog.removeAttribute("open");
  key(document.body, "a");
  await steal(frame);
  expect(document.activeElement).not.toBe(frame);
});

test("each preview's guard counts its own page's thefts, and those of no page", async () => {
  const [frame, other, note] = [make("iframe"), make("iframe"), make("input")];
  guardPage(frame, async () => LONG, 1);
  type(note);
  await steal(other);
  expect([document.activeElement, taken]).toEqual([note, 0]);
  await steal(null);
  expect(taken).toBe(1);
});

test("a guard that ended while the app was asked, or before, does nothing more", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let answer = (_: number | null) => {};
  note.focus();
  const ask = () => new Promise<number | null>((done) => (answer = done));
  guardPage(frame, ask, 0.1);
  await steal(frame);
  stop();
  answer(LONG);
  await settle();
  expect([document.activeElement, taken]).toEqual([frame, 0]);
  note.focus();
  guardPage(frame, async () => LONG, 0.1);
  frame.focus();
  window.dispatchEvent(new Event("blur"));
  stop();
  await settle();
  expect([document.activeElement, taken]).toEqual([frame, 0]);
});

test("the user who left a page before the app answered is not brought back to it", async () => {
  const [frame, note] = [make("iframe"), make("input")];
  let answer = (_: number | null) => {};
  const ask = () => new Promise<number | null>((done) => (answer = done));
  guardPage(frame, ask);
  type(note);
  await steal(frame);
  note.focus();
  answer(5);
  await settle();
  expect(document.activeElement).toBe(note);
  // Nor is the page given the keyboard for later.
  point(note);
  await steal(frame);
  expect(document.activeElement).toBe(note);
});

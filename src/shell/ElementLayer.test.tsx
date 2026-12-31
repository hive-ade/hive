import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { endQuote } from "../../test/quote";
import type { PickAnswer, PickAsk, Picked } from "../elementPicker";
import { initialState, useHive } from "../store";
import { transport } from "../transport";
import { type Quote, quoteShown } from "../viewer/quote";
import { ElementLayer, elementNoteKey } from "./ElementLayer";
import { dropKept, forgetViewPlaces } from "./panelPlace";

/** Tells the layer that its frame has another size. */
let resize: () => void = () => {};
const own = globalThis.ResizeObserver;
beforeEach(() => {
  globalThis.ResizeObserver = class {
    constructor(callback: () => void) {
      resize = callback;
    }
    observe() {}
    disconnect() {
      resize = () => {};
    }
  } as unknown as typeof ResizeObserver;
  useHive.setState({ connection: { status: "connected", version: "1", distro: null } });
});

afterEach(() => {
  cleanup();
  endQuote();
  globalThis.ResizeObserver = own;
  forgetViewPlaces();
  useHive.setState(initialState, true);
  spyOn(transport, "pickElement").mockRestore();
  spyOn(document, "hasFocus").mockRestore();
  spyOn(transport, "showQuote").mockRestore();
});

const save: Picked = {
  page: "http://localhost:20001/",
  selector: "section > button#save\u202e",
  matches: 3,
  text: "Save\u0007",
  hint: null,
};
const element = (picked: Picked): PickAnswer => ({
  element: { tag: "button", box: [10, 20, 30, 40], picked },
});

/** The layer over a page that gives `answer`; what it was asked, and how often it was left. */
function layer(answer: (ask: PickAsk) => PickAnswer, frame: HTMLIFrameElement | null = null) {
  spyOn(document, "hasFocus").mockReturnValue(true);
  const asked: PickAsk[] = [];
  spyOn(transport, "pickElement").mockImplementation(async (_, ask) => {
    asked.push(ask);
    return answer(ask);
  });
  const quotes: [number, Quote][] = [];
  spyOn(transport, "showQuote").mockImplementation(async (...ask) => {
    quotes.push(ask);
  });
  const sent: [number, Quote, number][] = [];
  spyOn(transport, "quoteForAgent").mockImplementation(async (...ask) => {
    sent.push(ask);
  });
  const left = { times: 0, taken: 0 };
  const { unmount } = render(
    <ElementLayer
      worktree="/w"
      port={20_001}
      frame={{ current: frame }}
      taken={false}
      onTaken={() => left.taken++}
      onLeave={() => left.times++}
    />,
  );
  const button = screen.getByRole("button", { name: "Point at an element of the page" });
  return { asked, quotes, sent, left, button, unmount };
}

const settled = () => act(() => new Promise((done) => setTimeout(done, 0)));
const status = () => screen.getByRole("status").textContent;

test("the element under the pointer is outlined and named, shown without what hides text", async () => {
  const { asked, button } = layer(() => element(save));
  expect(document.activeElement).toBe(button);
  expect(status()).toContain("Arrows: parent, child, siblings.");
  fireEvent.pointerMove(button, { clientX: 12, clientY: 24 });
  await settled();
  expect(asked).toEqual([{ kind: "point", x: 12, y: 24 }]);
  expect(status()).toBe("section > button#saveSave3 matches");
  const outline = document.querySelector<HTMLElement>(".element-outline");
  expect([outline?.style.left, outline?.style.width]).toEqual(["10px", "30px"]);
});

test("the arrows step, Esc leaves, and other keys are not the layer's", async () => {
  const { asked, left, button } = layer(() => element({ ...save, matches: 1, text: "" }));
  for (const key of ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"]) {
    expect(fireEvent.keyDown(button, { key })).toBe(false);
  }
  await settled();
  expect(asked).toEqual(
    (["parent", "child", "previous", "next"] as const).map((to) => ({ kind: "step", to })),
  );
  expect(status()).toBe("section > button#save");
  expect(fireEvent.keyDown(button, { key: "Tab" })).toBe(true);
  expect(left.times).toBe(0);
  fireEvent.keyDown(button, { key: "Escape" });
  expect(left.times).toBe(1);
});

test("nothing there and no answer are said", async () => {
  let answer: PickAnswer = { element: null };
  const { button } = layer(() => answer);
  fireEvent.pointerMove(button, {});
  await settled();
  expect(status()).toBe("Nothing there.");
  answer = { problem: "slow" };
  fireEvent.pointerMove(button, {});
  await settled();
  expect(status()).toBe("The page does not answer. Reload the preview to ask it again.");
  expect(document.querySelector(".element-outline")).toBeNull();
  expect(screen.getByRole("status").dataset.problem).toBe("true");
});

test("a click picks what is under it, Enter what is outlined; the whole text shows before it goes", async () => {
  const { asked, quotes, left, button } = layer(() => element(save));
  fireEvent.click(button, { detail: 1, clientX: 5, clientY: 6 });
  await settled();
  expect(asked).toEqual([{ kind: "point", x: 5, y: 6 }, { kind: "choose" }]);
  const note = screen.getByRole("textbox", { name: "Note for the agent" });
  expect(document.activeElement).toBe(note);
  expect((button as HTMLButtonElement).disabled).toBe(true);
  const text = screen.getByRole("region", { name: "Text for the agent" });
  expect(text.textContent).toBe("Preparing the text…");
  const send = screen.getByRole<HTMLButtonElement>("button", { name: "Paste into agent" });
  expect(send.title).toBe("Preparing the text…");
  const [[id, quote]] = quotes as [[number, Quote]];
  expect(quote).toEqual({ kind: "element", worktree: "/w", picked: save, note: "" });
  act(() => quoteShown({ type: "quote_shown", id, text: "> Selector: a\n" }));
  expect(text.textContent).toBe("> Selector: a\n");
  expect(send.title).toBe("No agent in this worktree");
  // Esc from the note leaves; another key, or one a menu took, does not.
  fireEvent.keyDown(note, { key: "a" });
  expect(left.times).toBe(0);
  fireEvent.keyDown(note, { key: "Escape" });
  expect(left.times).toBe(1);
});

test("the note goes with the element to the worktree's agent", async () => {
  const { asked, quotes, sent, button } = layer(() => element(save));
  useHive.setState({
    agents: { a: { id: "a", terminal: 1, project: "/w", worktree: "/w", cwd: "/w" } },
    tabs: [{ id: 1, kind: "terminal", title: "claude", worktree: "/w" }] as never,
  });
  // A key's click has no place.
  fireEvent.click(button, { detail: 0 });
  await settled();
  expect(asked).toEqual([{ kind: "choose" }]);
  act(() => quoteShown({ type: "quote_shown", id: quotes[0]?.[0] ?? 0, text: "> a\n" }));
  const note = screen.getByRole("textbox", { name: "Note for the agent" });
  fireEvent.change(note, { target: { value: "wider" } });
  fireEvent.click(screen.getByRole("button", { name: "Paste into agent" }));
  const noted = { kind: "element" as const, worktree: "/w", picked: save, note: "wider" };
  expect(sent.map(([, ...ask]) => ask)).toEqual([[noted, 1]]);
});

test("a note is kept while its view goes and comes, by worktree", async () => {
  const first = layer(() => element(save));
  fireEvent.click(first.button, { detail: 0 });
  await settled();
  const note = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Note for the agent" });
  fireEvent.change(note(), { target: { value: "wider" } });
  first.unmount();
  const second = layer(() => element(save));
  fireEvent.click(second.button, { detail: 0 });
  await settled();
  expect(note().value).toBe("wider");
  // What `ScriptsView` does once it is sent or left.
  second.unmount();
  dropKept(elementNoteKey(null, "/w"));
  const third = layer(() => element(save));
  fireEvent.click(third.button, { detail: 0 });
  await settled();
  expect(note().value).toBe("");
});

test("Enter in the note sends nothing: only the button does", async () => {
  const { quotes, sent, button } = layer(() => element(save));
  useHive.setState({
    agents: { a: { id: "a", terminal: 1, project: "/w", worktree: "/w", cwd: "/w" } },
    tabs: [{ id: 1, kind: "terminal", title: "claude", worktree: "/w" }] as never,
  });
  fireEvent.click(button, { detail: 0 });
  await settled();
  act(() => quoteShown({ type: "quote_shown", id: quotes[0]?.[0] ?? 0, text: "> a\n" }));
  const note = screen.getByRole("textbox", { name: "Note for the agent" });
  fireEvent.keyDown(note, { key: "Enter" });
  fireEvent.keyDown(note, { key: "Enter", repeat: true });
  expect([quotes.length, sent.length]).toEqual([1, 0]);
});

test("a text lost with the service is asked for again once it is back, the note kept", async () => {
  const { quotes, button } = layer(() => element(save));
  fireEvent.click(button, { detail: 0 });
  await settled();
  const note = screen.getByRole<HTMLInputElement>("textbox", { name: "Note for the agent" });
  fireEvent.change(note, { target: { value: "wider" } });
  const text = () => screen.getByRole("region", { name: "Text for the agent" }).textContent;
  act(() =>
    useHive.setState({ connection: { status: "disconnected", reason: "", bundled: false } }),
  );
  expect([quotes.length, text()]).toEqual([1, "Preparing the text…"]);
  act(() => useHive.setState({ connection: { status: "connected", version: "1", distro: null } }));
  expect(quotes).toHaveLength(2);
  act(() => quoteShown({ type: "quote_shown", id: quotes[1]?.[0] ?? 0, text: "> a\n" }));
  expect([text(), note.value]).toEqual(["> a\n", "wider"]);
});

test("the outline follows its element when the frame changes size, the picked one stays", async () => {
  let box: [number, number, number, number] | null = [10, 20, 30, 40];
  const answer = (): PickAnswer =>
    box ? { element: { tag: "button", box, picked: save } } : { problem: "changed" };
  const { asked, button } = layer(answer);
  const left = () => document.querySelector<HTMLElement>(".element-outline")?.style.left;
  // Nothing outlined: nothing to look for.
  act(() => resize());
  await settled();
  expect(asked).toEqual([]);
  fireEvent.click(button, { detail: 0 });
  await settled();
  expect(left()).toBe("10px");
  box = [5, 20, 30, 40];
  act(() => resize());
  await settled();
  expect(asked).toEqual([{ kind: "choose" }, { kind: "again" }]);
  expect(left()).toBe("5px");
  // Gone from the page: no outline, and what was picked is still what is sent.
  box = null;
  act(() => resize());
  await settled();
  expect(left()).toBeUndefined();
  expect(status()).toContain("button#save");
  expect(screen.getByRole("region", { name: "Picked element" })).toBeTruthy();
});

test("a click takes no focus; left, it goes back to what had it unless it moved on", async () => {
  const before = document.body.appendChild(document.createElement("button"));
  before.focus();
  const first = layer(() => ({ element: null }));
  expect(fireEvent.mouseDown(first.button)).toBe(false);
  expect(document.activeElement).toBe(first.button);
  first.unmount();
  expect(document.activeElement).toBe(before);
  // From the note too.
  const second = layer(() => element(save));
  fireEvent.click(second.button, { detail: 0 });
  await settled();
  expect(document.activeElement?.tagName).toBe("INPUT");
  second.unmount();
  expect(document.activeElement).toBe(before);
  const other = document.body.appendChild(document.createElement("button"));
  const third = layer(() => element(save));
  other.focus();
  third.unmount();
  expect(document.activeElement).toBe(other);
  before.remove();
  other.remove();
});

test("the keys the page takes go back to the layer, then to the note", async () => {
  const frame = document.body.appendChild(document.createElement("iframe"));
  frame.tabIndex = 0;
  const { button, left } = layer(() => element(save), frame);
  /** The page takes them from something that is gone since: a menu that closed. */
  const steal = async () => {
    const menu = document.body.appendChild(document.createElement("button"));
    menu.focus();
    menu.remove();
    frame.focus();
    expect(document.activeElement).toBe(frame);
    fireEvent.blur(window);
    await settled();
    await settled();
  };
  await steal();
  expect(document.activeElement).toBe(button);
  expect(left.taken).toBe(0);
  fireEvent.click(button, { detail: 0 });
  await settled();
  await steal();
  expect(document.activeElement).toBe(screen.getByRole("textbox", { name: "Note for the agent" }));
  // Once is enough now.
  expect(left.taken).toBe(1);
  frame.remove();
});

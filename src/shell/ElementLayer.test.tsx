import { afterEach, expect, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { PickAnswer, PickAsk, Picked } from "../elementPicker";
import { initialState, useHive } from "../store";
import { transport } from "../transport";
import { type Quote, quoteAnswered } from "../viewer/quote";
import { ElementLayer } from "./ElementLayer";

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
  spyOn(transport, "pickElement").mockRestore();
  spyOn(transport, "quoteForAgent").mockRestore();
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
function layer(answer: (ask: PickAsk) => PickAnswer) {
  const asked: PickAsk[] = [];
  spyOn(transport, "pickElement").mockImplementation(async (_, ask) => {
    asked.push(ask);
    return answer(ask);
  });
  const quotes: [number, Quote][] = [];
  spyOn(transport, "quoteForAgent").mockImplementation(async (...ask) => {
    quotes.push(ask);
  });
  const left = { times: 0 };
  render(<ElementLayer worktree="/w" port={20_001} onLeave={() => left.times++} />);
  const button = screen.getByRole("button", { name: "Point at an element of the page" });
  return { asked, quotes, left, button };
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
  expect(status()).toBe("The page does not answer.");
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
  const send = screen.getByRole<HTMLButtonElement>("button", { name: "Send to agent" });
  expect(send.title).toBe("Preparing the text…");
  const [[id, quote]] = quotes as [[number, Quote]];
  expect(quote).toEqual({ kind: "element", worktree: "/w", picked: save, note: "" });
  act(() => quoteAnswered({ type: "quoted", id, paste: "> Selector: a\n" }));
  expect(text.textContent).toBe("> Selector: a\n");
  expect(send.title).toBe("No agent in this worktree");
  // Esc from the note leaves; another key, or one a menu took, does not.
  fireEvent.keyDown(note, { key: "a" });
  expect(left.times).toBe(0);
  fireEvent.keyDown(note, { key: "Escape" });
  expect(left.times).toBe(1);
});

test("the note goes with the element to the worktree's agent", async () => {
  const { asked, quotes, button } = layer(() => element(save));
  useHive.setState({
    agents: { a: { id: "a", terminal: 1, project: "/w", worktree: "/w", cwd: "/w" } },
    tabs: [{ id: 1, kind: "terminal", title: "claude", worktree: "/w" }] as never,
  });
  // A key's click has no place.
  fireEvent.click(button, { detail: 0 });
  await settled();
  expect(asked).toEqual([{ kind: "choose" }]);
  act(() => quoteAnswered({ type: "quoted", id: quotes[0]?.[0] ?? 0, paste: "> a\n" }));
  const note = screen.getByRole("textbox", { name: "Note for the agent" });
  fireEvent.change(note, { target: { value: "wider" } });
  fireEvent.click(screen.getByRole("button", { name: "Send to agent" }));
  expect(quotes[1]?.[1]).toEqual({ kind: "element", worktree: "/w", picked: save, note: "wider" });
});

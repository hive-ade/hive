import { afterEach, expect, spyOn, test } from "bun:test";
import {
  elementQuote,
  type PickAnswer,
  type PickAsk,
  type PickProblem,
  pageAsker,
  problemText,
} from "./elementPicker";
import { transport } from "./transport";

const picked = { page: "", selector: "a", matches: 1, text: "", hint: null };
const found: PickAnswer = { element: { tag: "a", box: [0, 0, 1, 1], picked } };
const point = (x: number): PickAsk => ({ kind: "point", x, y: 0 });
const up: PickAsk = { kind: "step", to: "parent" };
const choose: PickAsk = { kind: "choose" };

/** The page's side: what it was asked, and the answer to the last question. */
function page() {
  const asked: PickAsk[] = [];
  let resolve: (answer: PickAnswer) => void = () => {};
  let reject: (why: string) => void = () => {};
  const spy = spyOn(transport, "pickElement").mockImplementation((_, ask) => {
    asked.push(ask);
    return new Promise((yes, no) => {
      resolve = yes;
      reject = no;
    });
  });
  const settled = () => new Promise((done) => setTimeout(done, 0));
  return {
    asked,
    ports: () => spy.mock.calls.map(([port]) => port),
    answer: (answer: PickAnswer = found) => {
      resolve(answer);
      return settled();
    },
    fail: () => {
      reject("not macOS");
      return settled();
    },
  };
}

afterEach(() => spyOn(transport, "pickElement").mockRestore());

test("the page is asked one question at a time, the pointer's latest place only", async () => {
  const { asked, answer, ports } = page();
  const shown: [PickAnswer, PickAsk][] = [];
  const asker = pageAsker(20_003, (...given) => shown.push(given));
  asker.hover(1, 0);
  asker.hover(2, 0);
  asker.hover(3, 0);
  expect(asked).toEqual([point(1)]);
  await answer();
  expect(asked).toEqual([point(1), point(3)]);
  expect(shown).toEqual([[found, point(1)]]);
  // Steps all count, in order; a pick on its way is not moved by the pointer.
  asker.ask(up);
  asker.ask(up);
  asker.ask(choose);
  asker.hover(4, 0);
  for (let i = 0; i < 4; i++) await answer();
  expect(asked.slice(2)).toEqual([up, up, choose]);
  asker.hover(5, 0);
  expect(asked.at(-1)).toEqual(point(5));
  expect(new Set(ports())).toEqual(new Set([20_003]));
});

test("after no element nothing that followed it is asked, and little may wait", async () => {
  const { asked, answer, fail } = page();
  const shown: PickAnswer[] = [];
  const asker = pageAsker(1, (given) => shown.push(given));
  // Picking where there is nothing does not pick the element before it.
  asker.ask(point(1), choose);
  await answer({ element: null });
  asker.ask(point(1), choose);
  await answer({ problem: "slow" });
  asker.ask(point(1), choose);
  await fail();
  expect(asked).toEqual([point(1), point(1), point(1)]);
  expect(shown).toEqual([{ element: null }, { problem: "slow" }, { problem: "failed" }]);
  // A key held down.
  for (let i = 0; i < 30; i++) asker.ask(up);
  for (let i = 0; i < 30; i++) await answer();
  expect(asked.length).toBe(3 + 1 + 8);
  // Stopped: neither shown nor asked on.
  const before = shown.length;
  asker.ask(up, up);
  asker.stop();
  await answer();
  expect([asked.length, shown.length]).toEqual([13, before]);
});

test("each reason for no element has its words; the reference carries the note", () => {
  const texts = (["gone", "moved", "slow", "busy", "failed"] as PickProblem[]).map((p) =>
    problemText(p, 20_001),
  );
  expect(texts).toEqual([
    "No page here: is a server running on localhost:20001? Reload the preview once it is.",
    "The page left localhost:20001. Reload the preview to go back.",
    "The page does not answer.",
    "The page does not answer.",
    "The page gave no usable answer.",
  ]);
  expect(elementQuote("/w", picked, "n")).toEqual({
    kind: "element",
    worktree: "/w",
    picked,
    note: "n",
  });
});

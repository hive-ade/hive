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
const again: PickAsk = { kind: "again" };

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

/** An asker of the page, and what it showed. */
function asking() {
  const shown: [PickAnswer, PickAsk][] = [];
  return { shown, asker: pageAsker(20_003, (...given) => shown.push(given)) };
}

test("the page is asked one question at a time, the pointer's latest place only", async () => {
  const { asked, answer, ports } = page();
  const { asker, shown } = asking();
  asker.hover(1, 0);
  asker.hover(2, 0);
  asker.hover(3, 0);
  expect(asked).toEqual([point(1)]);
  await answer();
  expect(asked).toEqual([point(1), point(3)]);
  expect(shown).toEqual([[found, point(1)]]);
  // Steps all count, in order; a pick on its way is not moved by the pointer or the arrows.
  asker.step("parent");
  asker.step("parent");
  asker.pick();
  asker.hover(4, 0);
  asker.step("child");
  asker.pick({ x: 4, y: 0 });
  for (let i = 0; i < 4; i++) await answer();
  expect(asked.slice(2)).toEqual([up, up, choose]);
  expect(new Set(ports())).toEqual(new Set([20_003]));
});

test("a double click picks once, and the pointer moving on changes nothing after a pick", async () => {
  const { asked, answer } = page();
  const { asker, shown } = asking();
  asker.pick({ x: 1, y: 0 });
  await answer();
  // The pick itself is on its way now: these wait behind it.
  expect(asked).toEqual([point(1), choose]);
  asker.hover(2, 0);
  asker.pick({ x: 2, y: 0 });
  await answer();
  asker.hover(3, 0);
  asker.step("next");
  asker.pick();
  await answer();
  expect(asked).toEqual([point(1), choose]);
  expect(shown.map(([, ask]) => ask)).toEqual([point(1), choose]);
  // Only where it is now is still asked, once for any number of changes meanwhile.
  asker.again();
  asker.again();
  asker.again();
  for (let i = 0; i < 3; i++) await answer();
  expect(asked.slice(2)).toEqual([again, again]);
});

test("after no element nothing that starts from it is asked, a click that waits is", async () => {
  const { asked, answer, fail } = page();
  const { asker, shown } = asking();
  // Picking where there is nothing does not pick the element before it.
  asker.pick({ x: 1, y: 0 });
  await answer({ element: null });
  asker.pick({ x: 1, y: 0 });
  await answer({ problem: "slow" });
  asker.pick({ x: 1, y: 0 });
  await fail();
  expect(asked).toEqual([point(1), point(1), point(1)]);
  expect(shown.map(([given]) => given)).toEqual([
    { element: null },
    { problem: "slow" },
    { problem: "failed" },
  ]);
  // The pointer crossed an empty place on its way to the click.
  asker.hover(5, 0);
  asker.step("parent");
  asker.pick({ x: 6, y: 0 });
  await answer({ element: null });
  await answer();
  await answer();
  expect(asked.slice(3)).toEqual([point(5), point(6), choose]);
});

test("of a key held down little waits, and the Enter after it is not lost", async () => {
  const { asked, answer } = page();
  const { asker, shown } = asking();
  for (let i = 0; i < 30; i++) asker.step("parent");
  asker.pick();
  for (let i = 0; i < 30; i++) await answer();
  expect(asked).toEqual([...Array(9).fill(up), choose]);
  // Stopped: neither shown nor asked on.
  const before = shown.length;
  asker.again();
  asker.stop();
  await answer();
  expect([asked.length, shown.length]).toEqual([11, before]);
});

test("each reason for no element has its words; the reference carries the note", () => {
  const texts = (["gone", "moved", "changed", "slow", "busy", "failed"] as PickProblem[]).map((p) =>
    problemText(p, 20_001),
  );
  expect(texts).toEqual([
    "No page here: is a server running on localhost:20001? Reload the preview once it is.",
    "The page left localhost:20001. Reload the preview to go back.",
    "The page changed. Point at the element again.",
    "The page does not answer. Reload the preview to ask it again.",
    "The page does not answer. Reload the preview to ask it again.",
    "The page gave no usable answer.",
  ]);
  expect(elementQuote("/w", picked, "n")).toEqual({
    kind: "element",
    worktree: "/w",
    picked,
    note: "n",
  });
});

import { afterEach, expect, mock, test } from "bun:test";
import { act, cleanup, render } from "@testing-library/react";
import { Scroller } from "./Scroller";

const own = globalThis.ResizeObserver;
afterEach(() => {
  cleanup();
  globalThis.ResizeObserver = own;
});

/** Gives `box` the sizes a browser would. */
const sizes = (box: Element, contents: [number, number], shown: [number, number]) => {
  const [scrollWidth, scrollHeight] = contents;
  const [clientWidth, clientHeight] = shown;
  const all = { scrollWidth, scrollHeight, clientWidth, clientHeight };
  for (const [name, value] of Object.entries(all))
    Object.defineProperty(box, name, { configurable: true, value });
};

test("a box that scrolls is a named stop of the keyboard's; one that fits is not", () => {
  let resized = () => {};
  const disconnect = mock(() => {});
  globalThis.ResizeObserver = class {
    constructor(callback: () => void) {
      resized = callback;
    }
    observe() {}
    unobserve() {}
    disconnect = disconnect;
  } as unknown as typeof ResizeObserver;
  const { container, rerender, unmount } = render(
    <Scroller as="pre" label="Code of a.ts" className="comment-code" title="t">
      let a = 1;
    </Scroller>,
  );
  const box = container.firstElementChild as HTMLElement;
  const stop = () => ["tabindex", "role", "aria-label"].map((name) => box.getAttribute(name));
  expect([box.tagName, box.className, box.title]).toEqual(["PRE", "scroller comment-code", "t"]);
  expect(stop()).toEqual([null, null, null]);
  // Too wide, then too tall, then it fits again.
  for (const [contents, stops] of [
    [[200, 20], true],
    [[100, 20], false],
    [[100, 80], true],
  ] as [[number, number], boolean][]) {
    sizes(box, contents, [100, 20]);
    act(() => resized());
    expect(stop()).toEqual(stops ? ["0", "group", "Code of a.ts"] : [null, null, null]);
  }
  // New contents are measured too, with no change of the box's own size.
  sizes(box, [100, 20], [100, 20]);
  rerender(
    <Scroller as="pre" label="Code of a.ts" className="comment-code">
      b
    </Scroller>,
  );
  expect(stop()).toEqual([null, null, null]);
  expect(box.scrollTop).toBe(0);
  // A log shows its end.
  sizes(box, [100, 80], [100, 20]);
  rerender(
    <Scroller as="pre" label="The log" atEnd>
      c
    </Scroller>,
  );
  expect(box.scrollTop).toBe(80);
  expect(stop()).toEqual(["0", "group", "The log"]);
  const before = disconnect.mock.calls.length;
  unmount();
  expect(disconnect).toHaveBeenCalledTimes(before + 1);
});

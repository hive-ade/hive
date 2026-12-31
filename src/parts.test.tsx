import { afterAll, afterEach, beforeEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, render } from "@testing-library/react";
import { loadParts, type Part, part, usePart } from "./parts";
import { initialState, useHive } from "./store";

// 38.26: the code the first screen does not show, loaded once that screen is painted.

const said = spyOn(console, "error");
beforeEach(() => {
  said.mockReset().mockImplementation(() => {});
  useHive.setState(initialState, true);
});
afterAll(() => said.mockRestore());
afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

/** A fetch answered by hand: each call waits for `come` or `fail`. */
function byHand<T>() {
  const calls: { come: (code: T) => void; fail: () => void }[] = [];
  const fetch = mock(
    () =>
      new Promise<T>((come, no) => {
        calls.push({ come, fail: () => no(new Error("chunk failed")) });
      }),
  );
  return { fetch, calls };
}

const tick = () => new Promise((done) => setTimeout(done));

test("a part is fetched once, whoever asks, and is then there without a wait", async () => {
  const { fetch, calls } = byHand<string>();
  const editor = part("the editor", fetch);
  const told = mock(() => {});
  const stop = editor.subscribe(told);
  expect(editor.now()).toBeNull();
  const asked = [editor.load(), editor.load()];
  calls[0]?.come("code");
  expect(await Promise.all(asked)).toEqual(["code", "code"]);
  expect(editor.now()).toBe("code");
  expect(editor.state()).toEqual({ code: "code", failed: false });
  expect(told).toHaveBeenCalledTimes(1);
  expect(await editor.load()).toBe("code");
  expect(fetch).toHaveBeenCalledTimes(1);
  stop();
});

test("a part that fails says so, and is fetched again when asked again", async () => {
  const { fetch, calls } = byHand<string>();
  const editor = part("the editor", fetch);
  const told = mock(() => {});
  const stop = editor.subscribe(told);
  for (let i = 0; i < 2; i++) {
    const asked = editor.load();
    calls.at(-1)?.fail();
    expect(await asked).toBeNull();
    expect(editor.state()).toEqual({ code: null, failed: true });
  }
  // Why is in the console, each time.
  expect(said.mock.calls).toEqual(
    Array(2).fill(["Hive could not load the editor", new Error("chunk failed")]),
  );
  const asked = editor.load();
  stop();
  calls.at(-1)?.come("code");
  expect(await asked).toBe("code");
  expect(editor.state()).toEqual({ code: "code", failed: false });
  // Not told once it listens no more.
  expect(told).toHaveBeenCalledTimes(2);
});

const View = ({ part }: { part: Part<string> }) => usePart(part).code ?? "none";

test("a view that needs a part loads it, and shows it as it comes", async () => {
  const { fetch, calls } = byHand<string>();
  const editor = part("the editor", fetch);
  const { container } = render(<View part={editor} />);
  expect(container.textContent).toBe("none");
  expect(fetch).toHaveBeenCalledTimes(1);
  await act(async () => calls[0]?.come("shown"));
  expect(container.textContent).toBe("shown");
});

/** Three parts, and the names of those asked for, in order. */
function three() {
  const asked: string[] = [];
  const hands = ["a", "b", "c"].map((name) => {
    const { fetch, calls } = byHand<string>();
    return {
      calls,
      part: part(name, () => {
        asked.push(name);
        return fetch();
      }) as Part<unknown>,
    };
  });
  return { asked, hands, parts: hands.map((h) => h.part) };
}

test("the parts load one after the other, once the first screen with the projects is painted", async () => {
  const { asked, hands, parts } = three();
  let paint = () => {};
  const stop = loadParts(parts, (then) => {
    paint = then;
  });
  // Connected, the projects not there yet: the first screen is not either.
  useHive.setState({ connection: { status: "connected", version: "1", distro: null } });
  paint();
  expect(asked).toEqual([]);
  useHive.setState({ projects: {} });
  expect(asked).toEqual([]);
  paint();
  expect(asked).toEqual(["a"]);
  // One that fails does not hold the next.
  hands[0]?.calls[0]?.fail();
  await tick();
  await tick();
  expect(asked).toEqual(["a", "b"]);
  hands[1]?.calls[0]?.come("b");
  await tick();
  await tick();
  expect(asked).toEqual(["a", "b", "c"]);
  hands[2]?.calls[0]?.come("c");
  await tick();
  // The screen changing again starts nothing.
  useHive.setState({ projects: {} });
  await tick();
  expect(asked).toEqual(["a", "b", "c"]);
  stop();
});

test("with no service to show projects from, the parts load once that is painted", async () => {
  const { asked, parts } = three();
  useHive.setState({ connection: { status: "disconnected", reason: "none", bundled: false } });
  // By the next frame, and the task after it.
  const stop = loadParts(parts);
  expect(asked).toEqual([]);
  await new Promise((done) => requestAnimationFrame(() => setTimeout(() => setTimeout(done))));
  expect(asked).toEqual(["a"]);
  stop();
});

test("stopped, no other part loads", async () => {
  const { asked, hands, parts } = three();
  const waiting = loadParts(parts, (then) => then());
  waiting();
  useHive.setState({ projects: {} });
  expect(asked).toEqual([]);
  const stop = loadParts(parts, (then) => then());
  expect(asked).toEqual(["a"]);
  stop();
  hands[0]?.calls[0]?.come("a");
  await tick();
  await tick();
  expect(asked).toEqual(["a"]);
});

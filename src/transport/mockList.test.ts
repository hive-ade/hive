import { expect, test } from "bun:test";
import type { ServiceMessage } from "../protocol";
import { LIST_STEP_MS, MOCK_LIST, mockList } from "./mockList";

/** The fake list with a clock moved by hand: what it told, and its next step. */
function fake() {
  const told: ServiceMessage[] = [];
  const steps: (() => void)[] = [];
  const list = mockList(
    (message) => told.push(message),
    (step, ms) => {
      expect(ms).toBe(LIST_STEP_MS);
      steps.push(step);
    },
  );
  return { list, news: () => told.splice(0), step: () => steps.shift()?.(), steps };
}

test("the list is answered at once, and read again only when asked", () => {
  const { list, news, step, steps } = fake();
  list.read("opened");
  expect(news()).toEqual([{ type: "plugin_list", list: MOCK_LIST }]);
  expect(steps).toHaveLength(0);
  list.read("again");
  // One already being read is not read twice.
  list.read("again");
  expect(steps).toHaveLength(1);
  const reading = { type: "plugin_list", list: { ...MOCK_LIST, reading: true } };
  expect(news()).toEqual([{ type: "plugin_list", list: MOCK_LIST }, reading, reading] as never);
  step();
  expect(news()).toEqual([{ type: "plugin_list", list: MOCK_LIST }]);
});

test("an install ends installed, and a second click joins it", () => {
  const { list, news, step, steps } = fake();
  list.install("docker", "docker-1");
  list.install("docker", "docker-1");
  expect(steps).toHaveLength(1);
  expect(news()).toMatchObject([{ plugin: { id: "docker", installing: true } }]);
  step();
  const installed = { installing: false, installed: "1.1.0", update: null, failed: null };
  expect(news()).toMatchObject([{ plugin: installed }]);
  list.read("opened");
  expect(news()).toMatchObject([{ list: { plugins: [installed, {}, {}, {}, {}] } }]);
});

test("an install that is refused says why", () => {
  const { list, news, step } = fake();
  list.install("x", "");
  expect(news()).toEqual([{ type: "plugin_failed", message: 'No plugin "x" in Hive\'s list' }]);
  list.install("nix", "nix-1");
  step();
  list.install("zig", "another page");
  step();
  const failed = news().flatMap((m) => (m.type === "listed_plugin" ? [m.plugin.failed] : []));
  expect(failed).toEqual([
    null,
    { kind: "other", message: "nil has no build for this computer." },
    null,
    {
      kind: "other",
      message: "Zig is not what its page showed any more: look at it again, then install it.",
    },
  ]);
});

test("a cancelled install ends with no failure, and its next step does nothing", () => {
  const { list, news, step, steps } = fake();
  list.install("zig", "zig-1");
  list.cancel("zig");
  const ended = { id: "zig", installing: false, installed: null, failed: null };
  expect(news()).toMatchObject([{ plugin: { installing: true } }, { plugin: ended }]);
  list.cancel("zig");
  // Clicked again before the first one's step came.
  list.install("zig", "zig-1");
  expect(steps).toHaveLength(2);
  step();
  expect(news()).toMatchObject([{ plugin: { installing: true } }]);
  step();
  expect(news()).toMatchObject([{ plugin: { ...ended, installed: "1.0.0", listed: true } }]);
});

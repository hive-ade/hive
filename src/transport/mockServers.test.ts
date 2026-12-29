import { expect, test } from "bun:test";
import type { ServiceMessage, StoredServer } from "../protocol";
import { MOCK_SERVERS, mockServers, SERVER_STEP_MS } from "./mockServers";

/** The fake store with a clock moved by hand: what it told, and its next step. */
function store() {
  const told: ServiceMessage[] = [];
  const steps: (() => void)[] = [];
  const servers = mockServers(
    (message) => told.push(message),
    (step, ms) => {
      expect(ms).toBe(SERVER_STEP_MS);
      steps.push(step);
    },
  );
  /** What was told since the last time: a server's state, or why not. */
  const news = (): (StoredServer | string)[] =>
    told.splice(0).map((m) => {
      if (m.type === "stored_server") return m.server;
      return m.type === "plugin_failed" ? m.message : m.type;
    });
  return { servers, news, step: () => steps.shift()?.(), waiting: () => steps.length };
}

test("an install downloads in steps, then is installed", () => {
  const { servers, news, step, waiting } = store();
  expect(servers.all()).toEqual(MOCK_SERVERS);
  servers.install("typescript");
  // A second click joins the first.
  servers.install("typescript");
  expect(waiting()).toBe(1);
  const size = 10_658_185;
  for (const received of [0, 3_552_728, 7_105_456, size]) {
    // The old version stays meanwhile.
    expect(news()).toMatchObject([
      { plugin: "typescript", installed: { version: "7.1.1" }, download: { received, size } },
    ]);
    step();
  }
  expect(news()).toMatchObject([
    { installed: { version: "7.1.2" }, update: false, download: null },
  ]);
  expect(waiting()).toBe(0);
  expect(servers.all()[3]?.installed?.version).toBe("7.1.2");
});

test("a cancelled download stops, and another starts afresh", () => {
  const { servers, news, step, waiting } = store();
  servers.cancel("rust");
  expect(news()).toEqual([]);
  servers.install("rust");
  servers.cancel("rust");
  expect(news()).toMatchObject([{ download: { received: 0 } }, { download: null }]);
  servers.install("rust");
  news();
  // The first one's step does nothing any more.
  step();
  expect(news()).toEqual([]);
  expect(waiting()).toBe(1);
  step();
  expect(news()).toMatchObject([{ download: { size: 14_555_362 } }]);
});

test("a removal removes, or says why not", () => {
  const { servers, news } = store();
  servers.remove("typescript");
  expect(news()).toMatchObject([{ installed: null, update: false }]);
  servers.remove("typescript");
  servers.remove("x");
  servers.install("x");
  const unknown = 'No plugin "x" has a server to download';
  expect(news()).toEqual(["TypeScript is not installed", unknown, unknown]);
});

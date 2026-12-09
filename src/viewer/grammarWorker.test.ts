import { expect, test } from "bun:test";
import type { PluginGrammar } from "../protocol";
import { MOCK_GRAMMARS } from "../transport/mock";
import { type GrammarReply, type GrammarRequest, listen, serve } from "./grammarWorker";

// 31.2b: the worker's side: the grammar compiled once (and said so), each line of a range
// answered as read.

const dusk = MOCK_GRAMMARS[0] as PluginGrammar;

test("each line of a range is answered in turn, its state carried to the next", () => {
  const replies: GrammarReply[] = [];
  const handle = serve((reply) => replies.push(reply));
  // Lines before a grammar: nothing to read them with.
  handle({ type: "lines", id: 1, lines: ["let"], stack: ["start"] });
  expect(replies).toEqual([]);
  handle({ type: "grammar", grammar: dusk });
  handle({ type: "lines", id: 2, lines: ["/* open", "close */ let"], stack: ["start"] });
  expect(replies).toEqual([
    // Compiled: the app times ranges from here on, never the worker's start.
    { type: "ready" },
    { type: "line", id: 2, index: 0, tokens: [[0, 7, "comment"]], stack: ["start", "comment"] },
    {
      type: "line",
      id: 2,
      index: 1,
      tokens: [
        [0, 8, "comment"],
        [9, 12, "keyword"],
      ],
      stack: ["start"],
    },
  ]);
});

test("a grammar the worker can't compile is said, and reads nothing", () => {
  const replies: GrammarReply[] = [];
  const handle = serve((reply) => replies.push(reply));
  const bad = { ...dusk, states: { start: [{ match: "(", token: "plain" as const }] } };
  handle({ type: "grammar", grammar: bad });
  handle({ type: "lines", id: 1, lines: ["("], stack: ["start"] });
  expect(replies).toHaveLength(1);
  expect(replies[0]).toMatchObject({ type: "error" });
  expect(replies[0]?.type === "error" && replies[0].message).toMatch(
    /^the pattern "\(" is refused/,
  );
});

test("a worker's scope answers what comes to it", () => {
  const posted: GrammarReply[] = [];
  const scope = {
    onmessage: null as ((event: MessageEvent<GrammarRequest>) => void) | null,
    postMessage: (reply: GrammarReply) => posted.push(reply),
  };
  listen(scope);
  const send = (data: GrammarRequest) =>
    scope.onmessage?.({ data } as MessageEvent<GrammarRequest>);
  send({ type: "grammar", grammar: dusk });
  send({ type: "lines", id: 7, lines: ["nil"], stack: ["start"] });
  expect(posted).toEqual([
    { type: "ready" },
    { type: "line", id: 7, index: 0, tokens: [[0, 3, "constant"]], stack: ["start"] },
  ]);
});

test("the script listens in a real worker", async () => {
  const worker = new Worker(new URL("./grammarWorker.ts", import.meta.url), { type: "module" });
  const got: GrammarReply[] = [];
  const reply = new Promise<GrammarReply>((resolve) => {
    worker.onmessage = (event: MessageEvent<GrammarReply>) => {
      got.push(event.data);
      if (event.data.type === "line") resolve(event.data);
    };
  });
  worker.postMessage({ type: "grammar", grammar: dusk } satisfies GrammarRequest);
  worker.postMessage({
    type: "lines",
    id: 1,
    lines: ['"hi"'],
    stack: ["start"],
  } satisfies GrammarRequest);
  expect(await reply).toEqual({
    type: "line",
    id: 1,
    index: 0,
    tokens: [[0, 4, "string"]],
    stack: ["start"],
  });
  expect(got[0]).toEqual({ type: "ready" });
  worker.terminate();
});

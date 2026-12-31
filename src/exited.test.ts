import { expect, spyOn, test } from "bun:test";
import type { Terminal } from "@xterm/xterm";
import { detachAfterAll } from "../test/transport";
import { connect, onMessage } from "./connect";
import { initialState, useHive } from "./store";
import { closeTerminal, EXIT_QUIET_MS, openTerminal, terminal } from "./terminals";
import { transport } from "./transport";
import { MOCK_REPOS } from "./transport/mock";

detachAfterAll();

// 34.2: the service's `terminal_exited`, as the app receives it, takes the pane's cursor away.

/** Whether `term`'s cursor is hidden once what was written to it is parsed. */
const hidden = (term: Terminal) =>
  new Promise<boolean>((resolve) =>
    term.write("", () =>
      resolve(
        (term as unknown as { _core: { coreService: { isCursorHidden: boolean } } })._core
          .coreService.isCursorHidden,
      ),
    ),
  );

test("terminal_exited reaches the terminal through the app's message handler: its cursor goes", async () => {
  useHive.setState(initialState, true);
  await connect();
  const shop = MOCK_REPOS[0] as (typeof MOCK_REPOS)[number];
  const id = await openTerminal(shop.path);
  const term = terminal(id) as Terminal;
  expect(await hidden(term)).toBe(false);
  onMessage({ type: "terminal_exited", channel: id, code: 0 });
  expect(await hidden(term)).toBe(true);
  // Late output asking for it back changes nothing.
  term.write("\x1b[?25h");
  expect(await hidden(term)).toBe(true);
  closeTerminal(id);
});

/** Every row of `term` with text, once what was written to it is parsed. */
const rows = (term: Terminal) =>
  new Promise<string[]>((resolve) =>
    term.write("", () => {
      const { active } = term.buffer;
      const all = Array.from({ length: active.length }, (_, i) =>
        (active.getLine(i)?.translateToString(true) ?? "").trimEnd(),
      );
      resolve(all.filter(Boolean));
    }),
  );
const quiet = (ms = EXIT_QUIET_MS + 40) => new Promise((resolve) => setTimeout(resolve, ms));

test("an ended terminal's last line says so and with what code, below all its text (39.14)", async () => {
  useHive.setState(initialState, true);
  await connect();
  const shop = MOCK_REPOS[0] as (typeof MOCK_REPOS)[number];
  // Its output as the service sends it.
  let print = (_: string) => {};
  const start = spyOn(transport, "openTerminal").mockImplementation(
    async (_cwd, _cols, _rows, onData) => {
      print = (text) => onData(new TextEncoder().encode(text));
      return 900;
    },
  );
  const id = await openTerminal(shop.path);
  start.mockRestore();
  const term = terminal(id) as Terminal;
  // A program killed with its cursor above its text, in colour, in a region that scrolls.
  print("$ claude\r\n\x1b[31mtop\r\nbox\x1b[2;3r\x1b[2;1H");
  onMessage({ type: "terminal_exited", channel: id, code: 137 });
  expect(await rows(term)).toEqual(["$ claude", "top", "box"]);
  // What still comes after the exit is before the line, however it is cut.
  await quiet(EXIT_QUIET_MS / 2);
  print("late");
  await quiet(EXIT_QUIET_MS / 2 + 10);
  expect(await rows(term)).toEqual(["$ claude", "late", "box"]);
  await quiet();
  expect(await rows(term)).toEqual(["$ claude", "late", "box", "[exited with code 137]"]);
  // In the terminal's own ink, and the cursor stays away.
  expect(term.buffer.active.getLine(3)?.getCell(0)?.isFgDefault()).toBe(true);
  expect(await hidden(term)).toBe(true);
  closeTerminal(id);
});

test("the last line after a full screen, a signal, an empty row and a closed tab (39.14)", async () => {
  useHive.setState(initialState, true);
  await connect();
  const shop = MOCK_REPOS[0] as (typeof MOCK_REPOS)[number];
  const opened = async (text: string) => {
    const id = await openTerminal(shop.path);
    const term = terminal(id) as Terminal;
    // Past the mock's `terminal_opened` and prompt.
    await quiet(10);
    term.write(`\x1bc${text}`);
    return { id, term };
  };
  // Full to its last row: it scrolls up by one, and nothing is written over.
  const full = await opened("");
  full.term.write(Array.from({ length: full.term.rows }, (_, i) => `row ${i}`).join("\r\n"));
  onMessage({ type: "terminal_exited", channel: full.id, code: 1 });
  // A shell that ended at the start of a new row leaves none empty between.
  const killed = await opened("$ exit\r\n");
  onMessage({ type: "terminal_exited", channel: killed.id, code: null });
  const gone = await opened("x");
  onMessage({ type: "terminal_exited", channel: gone.id, code: 0 });
  closeTerminal(gone.id);
  await quiet();
  const last = await rows(full.term);
  expect(last.slice(-2)).toEqual([`row ${full.term.rows - 1}`, "[exited with code 1]"]);
  expect(last).toHaveLength(full.term.rows + 1);
  expect(await rows(killed.term)).toEqual(["$ exit", "[exited]"]);
  expect(killed.term.buffer.active.getLine(1)?.translateToString(true)).toBe("[exited]");
  closeTerminal(full.id);
  closeTerminal(killed.id);
});

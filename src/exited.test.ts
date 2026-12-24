import { expect, test } from "bun:test";
import type { Terminal } from "@xterm/xterm";
import { detachAfterAll } from "../test/transport";
import { connect, onMessage } from "./connect";
import { initialState, useHive } from "./store";
import { closeTerminal, openTerminal, terminal } from "./terminals";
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

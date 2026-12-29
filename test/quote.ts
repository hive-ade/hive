import { spyOn } from "bun:test";
import { transport } from "../src/transport";
import { quoteAnswered } from "../src/viewer/quote";

/**
 * Ends the wait for the last text a test asked its fake `quoteForAgent` for, and restores it: with
 * no answer, "the service took too long to answer" would show 5 s later, in another file's test.
 */
export function endQuote() {
  const asked = spyOn(transport, "quoteForAgent");
  const id = asked.mock.lastCall?.[0] ?? 0;
  quoteAnswered({ type: "quoted", id, paste: "", error: "the test ended" });
  asked.mockRestore();
}

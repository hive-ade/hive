import { afterEach } from "bun:test";
import { GlobalRegistrator } from "@happy-dom/global-registrator";

GlobalRegistrator.register();
// Loaded once the DOM is there: React looks for it as it loads.
const { forgetViewPlaces } = await import("../src/shell/panelPlace");
const { initialState, useHive } = await import("../src/store");
// The parts loaded after the first paint (38.26), as they nearly always are when a view shows; the
// tests of what shows before make parts of their own.
const { PARTS } = await import("../src/parts");
await Promise.all(PARTS.map((part) => part.load()));
const storage = Object.getOwnPropertyDescriptor(window, "localStorage") ?? {};

// Every test starts with happy-dom's own (Linux) user agent, whatever `asMac` (mac.ts) set,
// and its own empty storage, whatever `stubStorage` (storage.ts) set (saved widths from a
// divider drag would leak into the next file).
afterEach(() => {
  delete (navigator as { userAgent?: string }).userAgent;
  Object.defineProperty(window, "localStorage", storage);
  localStorage.clear();
  // Nor the editor's stylesheet (CodeMirror puts it back for the next one it shows): a query by
  // role asks for the style of every element, which is looked for in each rule left there.
  document.head.replaceChildren();
  // And no right-panel view's place kept by an earlier test (28.19).
  forgetViewPlaces();
  // Nor the store's state: a notice left by a file's last test was the next file's first (39.15).
  useHive.setState(initialState, true);
});

import { afterEach, beforeEach, expect, test } from "bun:test";
import { act, cleanup, render, screen } from "@testing-library/react";
import { DEFAULT_LAYOUT, type Slot } from "../layout";
import type { PresencePerson } from "../protocol";
import { apply } from "../reduce";
import { type HiveState, initialState, useHive } from "../store";
import { LayoutSlot } from "./LayoutSlot";
import { StatusBar } from "./StatusBar";
import { TitleBar } from "./TitleBar";

// 31.2e: each element of the title and status bars, hidden and moved as the service's layout
// says; the app only applies it.

beforeEach(() => useHive.setState(initialState, true));
afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
});

const { slots } = DEFAULT_LAYOUT;
const list = (slot: Slot) => slots[slot] as string[];

/** Applies the layout with `changed` slots. */
const laid = (changed: Partial<Record<Slot, string[]>>) =>
  act(() => apply({ type: "layout", ...DEFAULT_LAYOUT, slots: { ...slots, ...changed } }));

/** The bar's children: each element by its id, and `|` for the space between the slots. */
const placed = (bar: Element) =>
  [...bar.querySelectorAll("[data-layout-id], .titlebar-space, [data-slot]")].map((e) =>
    e instanceof HTMLElement && e.dataset.layoutId
      ? e.dataset.layoutId
      : e.classList.contains("titlebar-space")
        ? "|"
        : `[${(e as HTMLElement).dataset.slot}]`,
  );

const person: PresencePerson = {
  name: "bob",
  display: "Bob Lee",
  app: "a1",
  color: 2,
  worktree: null,
  tab: null,
  line: null,
  focused: true,
  away: false,
  reconnecting: false,
};

/** Every title bar element has something to show: someone here and an update. */
function everyTitleElement() {
  const links = { gpu: { state: "connected", since: 0 } } as unknown as HiveState["links"];
  useHive.setState({
    host: "gpu",
    links,
    presence: [person],
    update: { version: "0.2.0", installing: false },
  });
}

/** What each title bar element shows. */
const TITLE_SHOWN: Record<string, string> = {
  "titlebar.presence": ".titlebar-presence",
  "titlebar.update": ".update-button",
  "titlebar.pending": ".pending-bell",
};

test("each title bar element is hidden, and moved to either side (31.2e)", () => {
  everyTitleElement();
  render(<TitleBar />);
  const bar = screen.getByRole("banner");
  expect(placed(bar)).toEqual(["|", ...list("titlebar.right")]);
  for (const [id, shown] of Object.entries(TITLE_SHOWN)) {
    expect(bar.querySelector(`[data-layout-id="${id}"] ${shown}`)).not.toBeNull();
    const others = list("titlebar.right").filter((x) => x !== id);
    laid({ "titlebar.right": others });
    expect(placed(bar)).toEqual(["|", ...others]);
    expect(bar.querySelector(shown)).toBeNull();
    laid({ "titlebar.left": [id], "titlebar.right": others });
    expect(placed(bar)).toEqual([id, "|", ...others]);
    expect(bar.querySelector(`[data-layout-id="${id}"] ${shown}`)).not.toBeNull();
    laid({ "titlebar.right": [...others, id] });
    expect(placed(bar).at(-1)).toBe(id);
  }
  // Another bar's element, or a plugin's, shows nothing here.
  laid({ "titlebar.left": ["statusbar.version", "dock.n"] });
  expect(placed(bar)).toEqual(["|", ...list("titlebar.right")]);
});

/** What each status bar element shows, once connected with a usage window. */
const STATUS_SHOWN: Record<string, string> = {
  "statusbar.connection": ".connection",
  "statusbar.usage": ".session-usage",
  "statusbar.version": ".app-version",
};

test("each status bar element is hidden, and moved to either side (31.2e)", () => {
  render(<StatusBar />);
  act(() => apply({ type: "welcome", version: "0.1.0", distro: null }));
  const bar = screen.getByRole("contentinfo");
  const left = ["[statusbar.left]", ...list("statusbar.left")];
  const right = ["[statusbar.right]", ...list("statusbar.right")];
  expect(placed(bar)).toEqual([...left, ...right]);
  for (const [id, shown] of Object.entries(STATUS_SHOWN)) {
    expect(bar.querySelector(`[data-layout-id="${id}"] ${shown}`)).not.toBeNull();
  }
  const all = [...list("statusbar.left"), ...list("statusbar.right")];
  for (const id of all) {
    const others = all.filter((x) => x !== id);
    laid({ "statusbar.left": [], "statusbar.right": others });
    expect(placed(bar)).toEqual(["[statusbar.left]", "[statusbar.right]", ...others]);
    if (STATUS_SHOWN[id]) expect(bar.querySelector(STATUS_SHOWN[id])).toBeNull();
    laid({ "statusbar.left": [id], "statusbar.right": others });
    expect(placed(bar)).toEqual(["[statusbar.left]", id, "[statusbar.right]", ...others]);
    laid({ "statusbar.left": [], "statusbar.right": [id, ...others] });
    expect(placed(bar)[2]).toBe(id);
  }
});

test("each element is in a box of its own that names it", () => {
  render(<LayoutSlot slot="statusbar.right" items={{ "statusbar.version": () => "v" }} />);
  const item = document.querySelector('[data-layout-id="statusbar.version"]');
  expect(item?.className).toBe("layout-item");
  expect(item?.textContent).toBe("v");
});

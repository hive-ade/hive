import { afterEach, expect, test } from "bun:test";
import { changeText, DEFAULT_LAYOUT, elementName, inSlot, type Layout } from "./layout";
import { apply } from "./reduce";
import { initialState, useHive } from "./store";

// 31.2e: the layout the service resolves, kept as sent and applied as order and visibility.

afterEach(() => useHive.setState(initialState, true));

const moved: Layout = {
  slots: {
    ...DEFAULT_LAYOUT.slots,
    "statusbar.left": ["statusbar.version", "statusbar.connection"],
    "statusbar.right": ["statusbar.joined", "statusbar.account", "statusbar.usage"],
  },
  changes: [
    { id: "titlebar.update", by: "tidy-bar", to: null, order: 0 },
    { id: "statusbar.version", by: "", to: "statusbar.left", order: 0 },
  ],
  problems: ["layout[0].hide: titlebar.brand is not an element that can be hidden or moved"],
};

test("every element is in its own slot until the service says otherwise", () => {
  expect(useHive.getState().layout).toBe(DEFAULT_LAYOUT);
  expect(inSlot(DEFAULT_LAYOUT, "titlebar.left")).toEqual([]);
  expect(inSlot(DEFAULT_LAYOUT, "statusbar.right").at(-1)).toBe("statusbar.version");
  expect(inSlot(DEFAULT_LAYOUT, "panel.rail")).toHaveLength(8);
  // A slot the service did not send has nothing, always the same list.
  const none = { slots: {}, changes: [], problems: [] };
  expect(inSlot(none, "panel.rail")).toEqual([]);
  expect(inSlot(none, "panel.rail")).toBe(inSlot(none, "titlebar.left"));
});

test("the local service's layout is kept; a remote's changes nothing", () => {
  apply({ type: "layout", ...moved });
  expect(useHive.getState().layout).toEqual(moved);
  apply({ type: "layout", ...DEFAULT_LAYOUT, host: "gpu" });
  expect(useHive.getState().layout).toEqual(moved);
  // This Mac's, while a remote host is shown, still applies.
  useHive.setState({ host: "gpu" });
  apply({ type: "layout", ...DEFAULT_LAYOUT });
  expect(useHive.getState().layout).toEqual(DEFAULT_LAYOUT);
  apply({ type: "layout", ...moved, host: "gpu" });
  expect(useHive.getState().layout).toEqual(DEFAULT_LAYOUT);
});

test("Settings names each element and says what its change does", () => {
  expect(elementName("titlebar.update")).toBe("Update button (titlebar.update)");
  expect(elementName("docker.running")).toBe("docker.running");
  const [hidden, version] = moved.changes;
  expect(changeText(hidden as Layout["changes"][number], moved)).toBe("Hidden");
  expect(changeText(version as Layout["changes"][number], moved)).toBe(
    "Moved to the status bar, left: 1 of 2",
  );
  // A slot the app does not know is named by its id; one not sent has no element.
  const elsewhere = { id: "x.y", by: "", to: "dock.top", order: 3 };
  expect(changeText(elsewhere, moved)).toBe("Moved to the dock.top: 0 of 0");
});

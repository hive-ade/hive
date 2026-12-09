import { afterEach, expect, test } from "bun:test";
import {
  changeText,
  DEFAULT_LAYOUT,
  ELEMENT_NAMES,
  elementName,
  inSlot,
  type Layout,
} from "./layout";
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

test("the default layout and the names follow the service's elements (layout::ELEMENTS)", async () => {
  const rust = await Bun.file(`${import.meta.dir}/../crates/hive/src/plugins/layout.rs`).text();
  const slots = /pub const SLOTS: \[&str; \d+\] = \[([^\]]*)\];/.exec(rust)?.[1] ?? "";
  const elements = /pub const ELEMENTS: \[\(&str, Kind, &str\); \d+\] = \[([\s\S]*?)\n\];/.exec(
    rust,
  )?.[1];
  const rows = [...(elements ?? "").matchAll(/\("([a-z.]+)", Kind::\w+, "([a-z.]+)"\)/g)];
  expect(rows.length).toBeGreaterThan(0);
  const expected: Record<string, string[]> = {};
  for (const [, slot] of slots.matchAll(/"([a-z.]+)"/g)) expected[slot as string] = [];
  for (const [, id, slot] of rows) expected[slot as string]?.push(id as string);
  expect(DEFAULT_LAYOUT.slots).toEqual(expected);
  // Every element of Hive's has a name in Settings, and nothing else does.
  for (const [, id] of rows) expect(elementName(id as string)).not.toBe(id);
  expect(Object.keys(ELEMENT_NAMES).sort()).toEqual(rows.map(([, id]) => id as string).sort());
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

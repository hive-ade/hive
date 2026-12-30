import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { App } from "../App";
import { LIMITS, savedWidths } from "../persist";
import { addTab, initialState, setRightPanel, setSplit, setWidth, useHive } from "../store";
import { ResizeHandle } from "./resize";

afterEach(() => {
  cleanup();
  useHive.setState(initialState, true);
  localStorage.clear();
});

const handle = (name: string) => screen.getByRole("separator", { name });

test("widths are remembered between runs, within their limits", () => {
  expect(savedWidths()).toEqual({ sidebarWidth: 264, panelWidth: 380, splitPercent: 50 });
  setWidth("sidebar", 9999);
  setWidth("panel", 1);
  expect(useHive.getState()).toMatchObject({
    sidebarWidth: LIMITS.sidebar.max,
    panelWidth: LIMITS.panel.min,
  });
  expect(savedWidths()).toEqual({ sidebarWidth: 480, panelWidth: 280, splitPercent: 50 });
  localStorage.setItem("hive.widths", JSON.stringify({ sidebarWidth: 300.4, panelWidth: "x" }));
  expect(savedWidths()).toEqual({ sidebarWidth: 300, panelWidth: 380, splitPercent: 50 });
  localStorage.setItem("hive.widths", "not json");
  expect(savedWidths()).toEqual({ sidebarWidth: 264, panelWidth: 380, splitPercent: 50 });
  expect(savedWidths(null)).toEqual({ sidebarWidth: 264, panelWidth: 380, splitPercent: 50 });
});

test("a storage that cannot be used only loses the preference", () => {
  const own = Object.getOwnPropertyDescriptor(window, "localStorage");
  Object.defineProperty(window, "localStorage", {
    configurable: true,
    get() {
      throw new Error("blocked");
    },
  });
  expect(savedWidths()).toEqual({ sidebarWidth: 264, panelWidth: 380, splitPercent: 50 });
  setWidth("sidebar", 320);
  expect(useHive.getState().sidebarWidth).toBe(320);
  if (own) Object.defineProperty(window, "localStorage", own);
  const full = {
    setItem: () => {
      throw new Error("full");
    },
  };
  Object.defineProperty(window, "localStorage", { configurable: true, get: () => full });
  setWidth("sidebar", 330);
  expect(useHive.getState().sidebarWidth).toBe(330);
  if (own) Object.defineProperty(window, "localStorage", own);
});

test("arrow keys move each edge, the right panel's from its left side", () => {
  render(<App />);
  act(() => setRightPanel("files"));
  const left = handle("Resize the sidebar");
  expect(left.getAttribute("aria-valuenow")).toBe("264");
  expect([left.getAttribute("aria-valuemin"), left.getAttribute("aria-valuemax")]).toEqual([
    "200",
    "480",
  ]);
  fireEvent.keyDown(left, { key: "ArrowRight" });
  expect(useHive.getState().sidebarWidth).toBe(280);
  fireEvent.keyDown(left, { key: "ArrowLeft" });
  fireEvent.keyDown(left, { key: "ArrowLeft" });
  expect(useHive.getState().sidebarWidth).toBe(248);
  fireEvent.keyDown(left, { key: "Enter" });
  expect(useHive.getState().sidebarWidth).toBe(248);
  expect((screen.getByRole("navigation", { name: "Projects" }) as HTMLElement).style.width).toBe(
    "248px",
  );
  const right = handle("Resize the side panel");
  fireEvent.keyDown(right, { key: "ArrowLeft" });
  expect(useHive.getState().panelWidth).toBe(396);
  fireEvent.keyDown(right, { key: "ArrowRight" });
  expect(useHive.getState().panelWidth).toBe(380);
});

/** One side's edge alone, in a side drawn `shown` px wide. */
function edgeOf(side: "sidebar" | "panel", shown: number) {
  render(
    <aside>
      <ResizeHandle side={side} />
    </aside>,
  );
  const edge = screen.getByRole("separator");
  const box = spyOn(edge.parentElement as HTMLElement, "getBoundingClientRect");
  box.mockReturnValue({ width: shown } as DOMRect);
  return edge;
}

// 38.16: `out` is the way that widens the side; the sidebar keeps 264, the panel 380.
for (const { side, kept, squeezed, out } of [
  { side: "sidebar", kept: 264, squeezed: 220, out: 1 },
  { side: "panel", kept: 380, squeezed: 339, out: -1 },
] as const) {
  const width = () => useHive.getState()[side === "sidebar" ? "sidebarWidth" : "panelWidth"];
  const saved = () => savedWidths()[side === "sidebar" ? "sidebarWidth" : "panelWidth"];
  const [wider, narrower] = out > 0 ? ["ArrowRight", "ArrowLeft"] : ["ArrowLeft", "ArrowRight"];

  test(`${side}: with room, a key moves the edge by a step each way`, () => {
    const edge = edgeOf(side, kept);
    fireEvent.keyDown(edge, { key: wider });
    expect([width(), saved()]).toEqual([kept + 16, kept + 16]);
    cleanup();
    fireEvent.keyDown(edgeOf(side, kept + 16), { key: narrower });
    expect([width(), saved()]).toEqual([kept, kept]);
  });

  test(`${side}: squeezed, a key narrows from the width shown and never widens`, () => {
    const edge = edgeOf(side, squeezed);
    fireEvent.keyDown(edge, { key: wider });
    expect([width(), saved()]).toEqual([kept, kept]);
    fireEvent.keyDown(edge, { key: narrower });
    expect([width(), saved()]).toEqual([squeezed - 16, squeezed - 16]);
  });

  test(`${side}: squeezed by less than a step, a wider key still keeps the width`, () => {
    fireEvent.keyDown(edgeOf(side, kept - 5), { key: wider });
    expect([width(), saved()]).toEqual([kept, kept]);
  });

  /** Drags the edge from where it is, `by` px wider (narrower if negative), in turn. */
  const drag = (edge: HTMLElement, shown: number, by: number[]) => {
    const at = (w: number) => (side === "sidebar" ? w : window.innerWidth - w);
    // Pressed 2 px inside the side: the grip is wider than the edge.
    fireEvent.pointerDown(edge, { pointerId: 1, clientX: at(shown - 2) });
    for (const n of by) {
      const clientX = at(shown - 2 + n);
      edge.dispatchEvent(new PointerEvent("pointermove", { clientX, bubbles: true }));
    }
    edge.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
  };

  test(`${side}: squeezed, a nudge or a drag wider keeps the width; a drag narrower sizes it`, () => {
    const edge = edgeOf(side, squeezed);
    for (const by of [[0], [1], [-1], [-3], [60], [-15, 0]]) {
      drag(edge, squeezed, by);
      expect([by, width(), saved()]).toEqual([by, kept, kept]);
    }
    drag(edge, squeezed, [-4]);
    expect([width(), saved()]).toEqual([squeezed - 6, squeezed - 6]);
  });

  test(`${side}: with room, a drag sizes it both ways from the first pixel`, () => {
    drag(edgeOf(side, kept), kept, [1]);
    expect(saved()).toBe(kept - 1);
    cleanup();
    drag(edgeOf(side, kept - 1), kept - 1, [40]);
    expect(saved()).toBe(kept + 37);
  });
}

test("squeezed by a narrow window, the right panel's edge tells and moves from the width shown", () => {
  let resized = () => {};
  const own = globalThis.ResizeObserver;
  const disconnect = mock(() => {});
  globalThis.ResizeObserver = class {
    constructor(callback: () => void) {
      resized = callback;
    }
    observe() {}
    unobserve() {}
    disconnect = disconnect;
  } as unknown as typeof ResizeObserver;
  try {
    render(
      <aside>
        <ResizeHandle side="panel" />
      </aside>,
    );
    const right = handle("Resize the side panel");
    expect(right.getAttribute("aria-valuenow")).toBe("380");
    const box = spyOn(right.parentElement as HTMLElement, "getBoundingClientRect");
    box.mockReturnValue({ width: 340.2 } as DOMRect);
    act(() => resized());
    expect(right.getAttribute("aria-valuenow")).toBe("340");
    // Narrower at the first press, not after the 40 px nobody sees.
    fireEvent.keyDown(right, { key: "ArrowRight" });
    expect(useHive.getState().panelWidth).toBe(324);
    cleanup();
    expect(disconnect).toHaveBeenCalledTimes(1);
  } finally {
    globalThis.ResizeObserver = own;
  }
});

test("dragging sizes a panel; dragging the right one much too narrow closes it", () => {
  render(<App />);
  act(() => setRightPanel("files"));
  const move = (target: HTMLElement, clientX: number) =>
    target.dispatchEvent(new PointerEvent("pointermove", { clientX, bubbles: true }));
  const left = handle("Resize the sidebar");
  fireEvent.pointerDown(left, { pointerId: 1, clientX: 264 });
  // Only the dragged edge is named, so only it is lit.
  expect(document.body.dataset.resizing).toBe("sidebar");
  move(left, 350);
  expect(useHive.getState().sidebarWidth).toBe(350);
  move(left, 10);
  expect(useHive.getState().sidebarWidth).toBe(200);
  left.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
  expect(document.body.dataset.resizing).toBeUndefined();
  move(left, 400);
  expect(useHive.getState().sidebarWidth).toBe(200);

  const right = handle("Resize the side panel");
  fireEvent.pointerDown(right, { pointerId: 2 });
  expect(document.body.dataset.resizing).toBe("panel");
  move(right, window.innerWidth - 500);
  expect(useHive.getState().panelWidth).toBe(500);
  // Narrower than its minimum, it stays at the minimum...
  move(right, window.innerWidth - 250);
  expect(useHive.getState().panelWidth).toBe(280);
  // ...and far past it, it closes, keeping its last width for next time.
  act(() => {
    move(right, window.innerWidth - 150);
  });
  expect(useHive.getState().rightPanel).toBeNull();
  expect(useHive.getState().panelWidth).toBe(280);
  expect(document.body.dataset.resizing).toBeUndefined();
  // Only the view closed (26.12): the rail stays, the edge goes with the view.
  expect(screen.getByRole("tablist", { name: "Panel" })).toBeDefined();
  expect(screen.queryByRole("separator", { name: "Resize the side panel" })).toBeNull();
  // A cancelled drag ends too.
  fireEvent.pointerDown(left, { pointerId: 3 });
  left.dispatchEvent(new PointerEvent("pointercancel", { bubbles: true }));
  expect(document.body.dataset.resizing).toBeUndefined();
});

test("dragging the split terminals' divider sets the left pane's share, remembered", () => {
  render(<App />);
  act(() => {
    addTab(1, "/w");
    addTab(2, "/w");
    setSplit({ left: 1, right: 2 });
  });
  const divider = handle("Resize the split terminals");
  const area = divider.parentElement as HTMLElement;
  area.getBoundingClientRect = () => ({ left: 100, width: 1000 }) as DOMRect;
  fireEvent.pointerDown(divider, { pointerId: 1 });
  expect(document.body.dataset.resizing).toBe("split");
  const move = (clientX: number) =>
    act(() => {
      divider.dispatchEvent(new PointerEvent("pointermove", { clientX, bubbles: true }));
    });
  move(400);
  expect(useHive.getState().splitPercent).toBe(30);
  move(1050);
  expect(useHive.getState().splitPercent).toBe(LIMITS.split.max);
  act(() => {
    divider.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
  });
  expect(savedWidths().splitPercent).toBe(80);
  fireEvent.keyDown(divider, { key: "ArrowRight" });
  expect(useHive.getState().splitPercent).toBe(80);
  fireEvent.keyDown(divider, { key: "ArrowLeft" });
  expect(useHive.getState().splitPercent).toBe(78);
});

test("a drag writes the storage once, on release; each key press writes it once", () => {
  render(<App />);
  const left = handle("Resize the sidebar");
  const own = Object.getOwnPropertyDescriptor(window, "localStorage");
  const writes: string[] = [];
  const counting = {
    getItem: () => writes.at(-1) ?? null,
    setItem: (_: string, v: string) => writes.push(v),
  };
  Object.defineProperty(window, "localStorage", { configurable: true, get: () => counting });
  try {
    fireEvent.pointerDown(left, { pointerId: 1 });
    act(() => {
      for (const x of [300, 310, 320, 330])
        left.dispatchEvent(new PointerEvent("pointermove", { clientX: x, bubbles: true }));
    });
    expect(writes).toEqual([]);
    expect(useHive.getState().sidebarWidth).toBe(330);
    act(() => {
      left.dispatchEvent(new PointerEvent("pointerup", { bubbles: true }));
    });
    expect(writes).toHaveLength(1);
    expect(savedWidths().sidebarWidth).toBe(330);
    fireEvent.keyDown(left, { key: "ArrowRight" });
    fireEvent.keyDown(left, { key: "ArrowRight" });
    expect(writes).toHaveLength(3);
    expect(savedWidths().sidebarWidth).toBe(362);
  } finally {
    if (own) Object.defineProperty(window, "localStorage", own);
  }
});

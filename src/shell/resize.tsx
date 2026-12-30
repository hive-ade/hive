import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { LIMITS, PANEL_CLOSE_AT, type Side, saveWidths, widthKey } from "../persist";
import { setRightPanel, setWidth, useHive } from "../store";

/** How far an arrow key moves the edge (pixels; percent for the split). */
const STEP = { sidebar: 16, panel: 16, split: 2 };
const LABEL = {
  sidebar: "Resize the sidebar",
  panel: "Resize the side panel",
  split: "Resize the split terminals",
};

/** How far a drag narrows a squeezed side before it sizes it (px): less is a slip of the hand. */
const NUDGE = 4;

const widthOf = (panel: HTMLElement) => Math.round(panel.getBoundingClientRect().width);

/**
 * The draggable edge of the left sidebar (its right edge), of the right panel (its left edge)
 * or the divider of split terminals (in percent of its parent). Dragging sizes it within its
 * limits; dragging the right panel much narrower than its minimum closes it. ←/→ move the edge
 * from the keyboard. A narrow window squeezes a side below the width it keeps: narrowing goes from
 * the width shown, and widening, for which there is no room, leaves the one kept.
 */
export function ResizeHandle({ side }: { side: Side }) {
  const width = useHive((s) => s[widthKey(side)]);
  const label = LABEL[side];
  const edge = useRef<HTMLDivElement>(null);
  const [shown, setShown] = useState(0);
  useEffect(() => {
    const panel = edge.current?.parentElement;
    if (side === "split" || !panel) return;
    const observer = new ResizeObserver(() => setShown(widthOf(panel)));
    observer.observe(panel);
    return () => observer.disconnect();
  }, [side]);
  const drag = (event: PointerEvent<HTMLDivElement>) => {
    event.preventDefault();
    const handle = event.currentTarget;
    handle.setPointerCapture?.(event.pointerId);
    // Names the dragged edge, so only that one stays lit.
    document.body.dataset.resizing = side;
    const parent = handle.parentElement as HTMLElement;
    const area = parent.getBoundingClientRect();
    const squeezed = side !== "split" && (widthOf(parent) || width) < width;
    const move = (e: globalThis.PointerEvent) => {
      const wanted =
        side === "split"
          ? ((e.clientX - area.left) / area.width) * 100
          : side === "sidebar"
            ? e.clientX
            : window.innerWidth - e.clientX;
      if (side === "panel" && wanted < PANEL_CLOSE_AT) {
        stop();
        return setRightPanel(null);
      }
      const narrowed = (e.clientX - event.clientX) * (side === "panel" ? 1 : -1);
      setWidth(side, squeezed && narrowed < NUDGE ? width : wanted, false);
    };
    // Storage is written once per drag, on release, not on every pointer move.
    const stop = () => {
      saveWidths(useHive.getState());
      delete document.body.dataset.resizing;
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", stop);
      handle.removeEventListener("pointercancel", stop);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", stop);
    handle.addEventListener("pointercancel", stop);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const step = { ArrowLeft: -STEP[side], ArrowRight: STEP[side] }[event.key];
    if (!step) return;
    event.preventDefault();
    // The right panel's edge is its left one: moving it right makes it narrower.
    const panel = side !== "split" && event.currentTarget.parentElement;
    const from = (panel && widthOf(panel)) || width;
    const by = side === "panel" ? -step : step;
    if (by > 0 && from < width) return;
    setWidth(side, from + by);
  };
  return (
    // biome-ignore lint/a11y/useSemanticElements: a focusable, movable separator has no element.
    <div
      ref={edge}
      className="resize-handle"
      data-side={side}
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={shown || width}
      aria-valuemin={LIMITS[side].min}
      aria-valuemax={LIMITS[side].max}
      tabIndex={0}
      onPointerDown={drag}
      onKeyDown={onKeyDown}
    />
  );
}

import type { ReactNode } from "react";
import { inSlot, type Slot } from "../layout";
import { useHive } from "../store";

/**
 * A slot's elements in the layout's order (31.2e): each of `items` the service put in `slot`,
 * in a box of its own that takes no room (`display: contents`) and names it
 * (`data-layout-id`). An element in no slot is hidden; an id `items` lacks (another bar's, or a
 * plugin's, 31.2h) shows nothing here.
 */
export function LayoutSlot({
  slot,
  items,
}: {
  slot: Slot;
  items: Record<string, () => ReactNode>;
}) {
  const ids = useHive((s) => inSlot(s.layout, slot));
  return ids.map((id) => {
    const Item = items[id];
    return Item ? (
      <span key={id} className="layout-item" data-layout-id={id}>
        <Item />
      </span>
    ) : null;
  });
}

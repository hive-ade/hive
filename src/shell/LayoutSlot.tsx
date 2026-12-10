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
  plugin,
}: {
  slot: Slot;
  items: Record<string, () => ReactNode>;
  /** What shows a plugin's element `<plugin>.<id>` here (31.2h). */
  plugin?: (id: string) => ReactNode;
}) {
  const ids = useHive((s) => inSlot(s.layout, slot));
  return ids.map((id) => {
    const Item = items[id];
    const theirs = !Item && plugin && id.includes(".") ? plugin : null;
    return Item || theirs ? (
      <span key={id} className="layout-item" data-layout-id={id}>
        {Item ? <Item /> : theirs?.(id)}
      </span>
    ) : null;
  });
}

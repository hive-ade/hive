import type { ReactNode } from "react";

// The side panel's views share one grammar (35.2, identity §5.3): a group's heading with its
// count, a row's meta line, a note (empty, loading) and a failure's reason (`.panel-error`).

/**
 * A group's heading in a view: its name, then how many it holds as a quieter number (Open 4,
 * Jobs 2). `as` is its level in the view's outline.
 */
export function PanelHead(props: {
  title: string;
  count?: number;
  as?: "h3" | "h4";
  className?: string;
}) {
  const Tag = props.as ?? "h3";
  return (
    <Tag className={props.className ? `panel-head ${props.className}` : "panel-head"}>
      {props.title}
      {/* A space, so a screen reader says "Open 4". */}
      {props.count !== undefined && (
        <>
          {" "}
          <span className="panel-count">{props.count}</span>
        </>
      )}
    </Tag>
  );
}

/**
 * A row's meta line: its facts joined by " · ", each kept whole, so a narrow panel wraps between
 * them and a separator never starts a line ("· Approved"). Empty facts are left out.
 */
export function Meta({ items, className }: { items: ReactNode[]; className?: string }) {
  const shown = items.filter(
    (item) => item !== null && item !== undefined && item !== false && item !== "",
  );
  return (
    <span className={className ?? "session-meta"}>
      {shown.map((item, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: a fact's place is its key
        <span key={i}>
          {i > 0 && " "}
          <span className="meta-item">
            {item}
            {i < shown.length - 1 && " ·"}
          </span>
        </span>
      ))}
    </span>
  );
}

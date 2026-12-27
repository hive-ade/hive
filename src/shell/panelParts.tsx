import type { ReactNode } from "react";

// The side panel's views share one grammar (35.2, identity §5.3): a group's heading with its
// count, a row's meta line, a note (empty, loading) and a failure's reason (`.panel-error`).

/**
 * A group's heading in a view: its name, then how many it holds as a quieter number (Open 4,
 * Jobs 2). `as` is its level in the view's outline.
 */
export function PanelHead(props: { title: string; count?: number; as?: "h3" | "h4" }) {
  const Tag = props.as ?? "h3";
  return (
    <Tag className="panel-head">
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
 * Why GitHub's `list` has nothing: a failure's line, announced; or, when the service says that no
 * remote is on GitHub (`no_remote`, never told from the words, #37), a quiet note (36.5).
 */
export function ListError(props: {
  list: { error: string | null; no_remote?: boolean } | undefined;
}) {
  const { error, no_remote } = props.list ?? {};
  if (!error) return null;
  if (no_remote) return <div className="hint">{error}</div>;
  return (
    <p className="panel-error" role="alert">
      {error}
    </p>
  );
}

/**
 * A row's meta line: its facts joined by " · ", each kept whole, so a narrow panel wraps between
 * them and a separator never starts a line ("· Approved"). Empty facts are left out.
 */
export function Meta({ items }: { items: ReactNode[] }) {
  const shown = items.filter(
    (item) => item !== null && item !== undefined && item !== false && item !== "",
  );
  return (
    <span className="session-meta">
      {shown.map((item, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: two facts may read the same (a branch and an event "push"), and none moves or keeps state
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

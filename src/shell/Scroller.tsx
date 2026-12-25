import { type HTMLAttributes, useLayoutEffect, useRef, useState } from "react";

/**
 * A box whose text may not fit (code, a log, a table). While it does not, the keyboard reaches it,
 * to scroll it with the arrows, and it says what it holds (`label`); one that fits is no stop of
 * Tab's (35.2). `atEnd` shows its end first, as a log's.
 */
export function Scroller({
  as: Tag = "div",
  label,
  atEnd = false,
  className = "",
  children,
  ...props
}: HTMLAttributes<HTMLElement> & { as?: "div" | "pre"; label: string; atEnd?: boolean }) {
  const ref = useRef<HTMLElement>(null);
  const [scrolls, setScrolls] = useState(false);
  // biome-ignore lint/correctness/useExhaustiveDependencies: new contents may fit or not
  useLayoutEffect(() => {
    const box = ref.current as HTMLElement;
    const measure = () =>
      setScrolls(box.scrollWidth > box.clientWidth || box.scrollHeight > box.clientHeight);
    if (atEnd) box.scrollTop = box.scrollHeight;
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    measure();
    return () => observer.disconnect();
  }, [children, atEnd]);
  return (
    <Tag
      {...props}
      ref={ref as never}
      className={`scroller ${className}`}
      {...(scrolls && { tabIndex: 0, role: "group", "aria-label": label })}
    >
      {children}
    </Tag>
  );
}

import { type ComponentProps, type RefObject, useEffect, useRef, useState } from "react";
import { transport } from "../transport";
import { keepKeys } from "./keepKeys";

/**
 * How often a page may take the keyboard before it is closed, since the user last used it. Once
 * may be an honest page that loads again and focuses its field; what is typed may be a password,
 * so there is no third time, however long after.
 */
const THEFTS = 2;

/**
 * The frame of a page that is not Hive's: a dev server's, an HTML file's, a PDF. Its page has the
 * keyboard only while the user gave it (38.25, `keepKeys`); one that keeps taking it is closed
 * until the user loads it again. `pointing`: the element layer lies over it, whose own guard then
 * is the only one, and closes it itself.
 */
export function PreviewFrame({
  pointing = false,
  frame,
  ...page
}: ComponentProps<"iframe"> & {
  pointing?: boolean;
  frame?: RefObject<HTMLIFrameElement | null>;
}) {
  const own = useRef<HTMLIFrameElement>(null);
  const ref = frame ?? own;
  // The address of the page closed: another one shows.
  const [closed, setClosed] = useState<string | null>(null);
  const shown = pointing || closed !== page.src;
  const { src } = page;
  useEffect(() => {
    if (!shown || pointing || !ref.current) return;
    return keepKeys(ref.current, {
      limit: () => THEFTS,
      taken: () => setClosed(src ?? null),
      sincePress: () => transport.sincePress(),
    });
  }, [shown, pointing, ref, src]);
  if (shown) return <iframe ref={ref} {...page} />;
  return (
    <div className="hint page-closed">
      <span role="alert">This page kept taking the keyboard, so Hive closed it.</span>
      <button type="button" className="secondary" onClick={() => setClosed(null)}>
        Load it again
      </button>
    </div>
  );
}

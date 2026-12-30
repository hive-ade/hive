import {
  type ComponentProps,
  type RefObject,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
} from "react";
import { transport } from "../transport";
import { keepKeys } from "./keepKeys";

/**
 * How often a page may take the keyboard from what is typed before it is closed, since the user
 * last used it, however far apart: what is typed may be a password. While nothing is typed it may
 * be an honest page that loads again and focuses its field, which counts a quarter (`keepKeys`).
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
  const taken = useEffectEvent(() => setClosed(page.src ?? null));
  /**
   * The frame that had a guard, or the layer's. One guard goes on through its addresses: a file
   * saved has another, and the user is still in its page.
   */
  const guarded = useRef<HTMLIFrameElement>(null);
  useEffect(() => {
    const first = guarded.current !== ref.current;
    guarded.current = ref.current;
    if (!shown || pointing || !ref.current) return;
    return keepKeys(ref.current, {
      first,
      limit: () => THEFTS,
      taken: () => taken(),
      sincePress: () => transport.sincePress(),
    });
  }, [shown, pointing, ref]);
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

/** Thefts of the keyboard count together within this long (ms). */
export const SPAN = 5000;

/** What shows another document, which then has the keys. */
const FRAMES = "iframe, object, embed";

/**
 * Keeps the keyboard in the app while `frame`'s page would take it: a page the user has clicked
 * in once may focus itself at any time, `inert` or not, and be given what is typed for Hive. The
 * focus goes back to what had it, or to `home` when that is gone.
 *
 * What is typed between the two still reaches the page, so `taken` is told once there are
 * `limit` thefts within [`SPAN`], to close it. A page may hold the thread, read the keys that
 * wait and give the focus back before anything here runs: so a theft is that the window lost the
 * focus and the app still has it, not that the frame does.
 */
export function keepKeys(
  frame: HTMLIFrameElement,
  options: { home: () => HTMLElement | null; limit: () => number; taken: () => void },
): () => void {
  let last: Element | null = document.activeElement;
  let thefts: number[] = [];
  let timer: ReturnType<typeof setTimeout> | undefined;
  const moved = (e: FocusEvent) => {
    if (!(e.target as Element).matches(FRAMES)) last = e.target as Element;
  };
  const back = () => {
    const now = document.activeElement as HTMLElement | null;
    // Left first: else the frame still gets the keys.
    if (now?.matches(FRAMES)) now.blur();
    const to = last?.isConnected && !last.matches(`body, ${FRAMES}`) ? last : options.home();
    (to as HTMLElement | null)?.focus();
  };
  const lost = () => {
    // Not to the page: another app has it, or a dialog or menu of the system's.
    if (!frame.isConnected || !document.hasFocus()) return;
    // Nor to it: the user clicked in another frame, where the pointer is.
    const now = document.activeElement;
    if (now !== frame && now?.matches(`:is(${FRAMES}):hover`)) return;
    back();
    const at = performance.now();
    thefts = [...thefts.filter((theft) => at - theft < SPAN), at];
    if (thefts.length >= options.limit()) options.taken();
  };
  // Not within the event: the frame is not yet the one with the focus.
  const left = () => {
    clearTimeout(timer);
    timer = setTimeout(lost);
  };
  document.addEventListener("focusin", moved);
  window.addEventListener("blur", left);
  // The user was in the page: no theft.
  if (document.activeElement === frame) back();
  return () => {
    clearTimeout(timer);
    document.removeEventListener("focusin", moved);
    window.removeEventListener("blur", left);
  };
}

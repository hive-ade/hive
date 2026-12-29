import { watchFocus } from "../window";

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
 * focus and the app still has it, not that the frame does. Nor is another frame's page innocent:
 * this one may give it the focus, to take it again from there unseen.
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
  const framed = () => document.activeElement?.matches(FRAMES);
  const lost = () => {
    if (!frame.isConnected) return;
    // Another app has it, or a dialog or menu of the system's; but the page may take its place
    // here meanwhile, for when the user comes back.
    if (!framed() && !document.hasFocus()) return;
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
  // The user was in a page: no theft.
  if (framed()) back();
  // Taken while the app was not in front, which may tell nothing at the time.
  const unwatch = watchFocus((focused) => {
    if (focused && framed()) left();
  });
  return () => {
    clearTimeout(timer);
    unwatch();
    document.removeEventListener("focusin", moved);
    window.removeEventListener("blur", left);
  };
}

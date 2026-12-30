import { watchFocus } from "../window";

/** Thefts of the keyboard count together within this long (ms). */
export const SPAN = 5000;

/** What shows another document, which then has the keys. */
const FRAMES = "iframe, object, embed";

/** A press of the mouse gives a page the keyboard within this long, Tab within the shorter (ms). */
const PRESSED = 1000;
const TABBED = 100;
/** The app is waited for this long (ms) to say when the mouse was pressed. */
const ASKED = 250;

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
 *
 * With `sincePress` (38.25) a page is also the user's to use, and keeps the keyboard they gave
 * it: with Tab, or by pressing the mouse over it. The frame's focus says nothing of how it came,
 * and that the pointer is over it is no proof, since a page is told of the pointer and may take
 * the focus as it passes: so the app is asked how long ago the mouse was pressed (ms), which must
 * be after the last key or press Hive itself got. Null, it cannot tell: the pointer is all there
 * is. Each preview then has a guard of its own, which counts the thefts of its own page, and
 * those of none, since the user last used it, however far apart.
 */
export function keepKeys(
  frame: HTMLIFrameElement,
  options: {
    home?: () => HTMLElement | null;
    limit: () => number;
    taken: () => void;
    sincePress?: () => Promise<number | null>;
  },
): () => void {
  const { sincePress } = options;
  let last: Element | null = document.activeElement;
  let thefts: number[] = [];
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  const framed = () => {
    const now = document.activeElement;
    return now?.matches(FRAMES) ? (now as HTMLElement) : null;
  };
  /** The frame whose page the user gave the keyboard, until Hive has it again. */
  let used = sincePress ? framed() : null;
  /** What the pointer was last seen over, once it was; when Hive last got a key or a press. */
  let over: EventTarget | null = null;
  let input = Number.NEGATIVE_INFINITY;
  let tab: { event: Event; at: number } | null = null;
  const moved = (e: FocusEvent) => {
    if ((e.target as Element).matches(FRAMES)) return;
    last = e.target as Element;
    used = null;
    tab = null;
  };
  const back = () => {
    // Left first: else the frame still gets the keys.
    framed()?.blur();
    const to = last?.isConnected && !last.matches(`body, ${FRAMES}`) ? last : options.home?.();
    (to as HTMLElement | null | undefined)?.focus();
    // With nothing to give it to, WebKit leaves it in the frame.
    if (framed()) window.focus();
  };
  /** Whether the user gave `held`'s page the keyboard, which it got at `at`. */
  const given = async (held: Element, at: number, ask: () => Promise<number | null>) => {
    // Tab in a terminal or the editor is a key of theirs, and leads nowhere.
    if (tab && at - tab.at < TABBED && !tab.event.defaultPrevented) return true;
    if (over && over !== held) return false;
    const asked = performance.now();
    const never = new Promise<number>((done) => setTimeout(done, ASKED, Number.POSITIVE_INFINITY));
    const ago = await Promise.race([ask().catch(() => Number.POSITIVE_INFINITY), never]);
    // From when it was asked, so never later than it was: a press in Hive stays Hive's.
    const pressed = asked - (ago ?? 0);
    return ago === null || (pressed > input && at - pressed < PRESSED);
  };
  const lost = async (at: number) => {
    if (!frame.isConnected) return;
    const held = framed();
    // Another app has it, or a dialog or menu of the system's; but the page may take its place
    // here meanwhile, for when the user comes back.
    if (!held && !document.hasFocus()) return;
    if (held && sincePress) {
      if (held === used) return;
      const theirs = await given(held, at, sincePress);
      if (stopped) return;
      if (theirs) {
        if (framed() === held) used = held;
        if (held === frame) thefts = [];
        return;
      }
    }
    back();
    if (sincePress && held && held !== frame) return;
    const now = performance.now();
    thefts = [...thefts.filter((theft) => sincePress || now - theft < SPAN), now];
    if (thefts.length >= options.limit()) options.taken();
  };
  // Not within the event: the frame is not yet the one with the focus.
  const left = () => {
    clearTimeout(timer);
    timer = setTimeout(lost, 0, performance.now());
  };
  // The keys are Hive's again without a focus of its own: a press on its page.
  const here = () => {
    if (!framed()) used = null;
  };
  const got = (e: Event) => {
    input = performance.now();
    tab = (e as KeyboardEvent).key === "Tab" ? { event: e, at: input } : null;
  };
  const pointed = (e: Event) => {
    over = e.target;
  };
  document.addEventListener("focusin", moved);
  window.addEventListener("blur", left);
  window.addEventListener("focus", here);
  window.addEventListener("keydown", got, true);
  window.addEventListener("pointerdown", got, true);
  window.addEventListener("pointerover", pointed, true);
  // The user was in a page: no theft.
  if (framed() && !sincePress) back();
  // Taken while the app was not in front, which may tell nothing at the time.
  const unwatch = watchFocus((focused) => {
    if (focused && framed()) left();
  });
  return () => {
    stopped = true;
    clearTimeout(timer);
    unwatch();
    document.removeEventListener("focusin", moved);
    window.removeEventListener("blur", left);
    window.removeEventListener("focus", here);
    window.removeEventListener("keydown", got, true);
    window.removeEventListener("pointerdown", got, true);
    window.removeEventListener("pointerover", pointed, true);
  };
}

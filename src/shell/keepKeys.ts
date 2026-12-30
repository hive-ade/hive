import { isTauri } from "@tauri-apps/api/core";
import { watchFocus } from "../window";

/** Thefts of the keyboard count together within this long (ms). */
export const SPAN = 5000;

/** What shows another document, which then has the keys. */
const FRAMES = "iframe, object, embed";

/** A press of the mouse gives a page the keyboard within this long, Tab within the shorter (ms). */
const PRESSED = 1000;
/** One press is told by two clocks: one this close (ms) to Hive's last input is that input. */
const APART = 50;
const TABBED = 100;
/**
 * The app is waited for this long (ms) to say when the mouse was pressed; then a little more, as
 * a page that held the thread meanwhile kept its answer from coming in.
 */
const ASKED = 1000;
const LATE = 100;
/** Where only the pointer tells, a page gets nothing this soon (ms) after a key typed in Hive. */
const TYPING = 250;
/**
 * What a focus counts that may be no theft, or took no key: beside one, a theft. It is not nothing,
 * or a page could take the focus for free.
 */
const DOUBT = 0.25;
/** A page that took the focus and held the thread this long (ms) had keys to read. */
const HELD = 250;

/**
 * A guard, any preview's, gives Hive the focus back: that is no input of the user's, or a click in a
 * page just after would be refused.
 */
let returning = false;

const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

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
 * it, until Hive has it again: with Tab, or by pressing the mouse over it. The frame's focus says
 * nothing of how it came, and that the pointer is over it is no proof, since a page is told of the
 * pointer and may take the focus as it passes: so the app is asked how long ago the mouse was
 * pressed (ms), in any app. The press counts when Hive is in front, the pointer is not known to be
 * elsewhere, and Hive got no key, press or focus since, nor came to the front since. Null, it
 * cannot tell: the pointer is all there is.
 *
 * Each preview then has a guard of its own, which counts the thefts of its own page, and those of
 * none, since the user last used it, however far apart; one while nothing is typed counts less.
 * `first`: the frame had no guard before,
 * so a page that has the keyboard has it by the user.
 */
export function keepKeys(
  frame: HTMLIFrameElement,
  options: {
    home?: () => HTMLElement | null;
    limit: () => number;
    taken: () => void;
    sincePress?: () => Promise<number | null>;
    first?: boolean;
  },
): () => void {
  const { sincePress } = options;
  let last: Element | null = document.activeElement;
  let thefts: { at: number; counts: number }[] = [];
  let pending = false;
  let stopped = false;
  const framed = () => {
    const now = document.activeElement;
    return now?.matches(FRAMES) ? (now as HTMLElement) : null;
  };
  /** A page has the keyboard by the user, which one of them passes on or not. */
  let used = options.first === true && framed() !== null;
  /** It had, when a dialog opened, which gives it back as it closes. */
  let lent = false;
  /** What the pointer is over: null, not known; the document, nothing here. */
  let over: EventTarget | null = null;
  /** When Hive last got a key, a press or the focus, or came to the front. */
  let input = performance.now();
  /** The last key that types something. */
  let typed = Number.NEGATIVE_INFINITY;
  let behind = false;
  /** Out of the app: it was seen without the focus. */
  let away = false;
  /** The app tells of another in front before the page itself knows. */
  const inFront = () => !behind && document.hasFocus();
  let tab: Event | null = null;
  const dialog = () => document.querySelector("dialog[open]") !== null;
  const leave = () => {
    lent = dialog() && (lent || used);
    used = false;
  };
  const moved = (e: FocusEvent) => {
    if ((e.target as Element).matches(FRAMES)) return;
    last = e.target as Element;
    leave();
    if (!returning) input = e.timeStamp;
    tab = null;
  };
  const back = () => {
    // Left first: else the frame still gets the keys.
    framed()?.blur();
    const to = last?.isConnected && !last.matches(`body, ${FRAMES}`) ? last : options.home?.();
    returning = true;
    (to as HTMLElement | null | undefined)?.focus();
    returning = false;
    // With nothing to give it to, WebKit leaves it in the frame.
    if (framed()) window.focus();
  };
  /** Null when the user gave `held`'s page the keyboard, which it got at `at`; else what it counts. */
  const refused = async (held: Element, at: number, ask: () => Promise<number | null>) => {
    if (!inFront()) return 1;
    if (lent && !dialog()) return null;
    // Tab in a terminal or the editor is a key of theirs, and leads nowhere.
    if (tab && at - tab.timeStamp < TABBED && !tab.defaultPrevented) return null;
    if (over instanceof Element && !over.isConnected) over = null;
    if (over && over !== held) return 1;
    const asked = performance.now();
    const ago = await Promise.race([
      ask().catch(() => "failed" as const),
      wait(ASKED).then(() => wait(LATE)),
    ]);
    if (ago === "failed") return DOUBT;
    // The page may hold the thread for that, and read what is typed.
    if (ago === undefined) return at - typed > SPAN ? DOUBT : 1;
    if (!inFront()) return 1;
    if (ago === null) return at - typed < TYPING ? 1 : over ? null : DOUBT;
    // From when it was asked, so never later than it was: a press in Hive stays Hive's.
    const pressed = asked - ago;
    return pressed > input + APART && at - pressed < PRESSED ? null : 1;
  };
  const lost = async (at: number) => {
    if (!frame.isConnected) return;
    const held = framed();
    // Another app has it, or a dialog or menu of the system's; but the page may take its place
    // here meanwhile, for when the user comes back.
    if (!held && !inFront()) return;
    let counts = 1;
    if (held && sincePress) {
      if (used) return;
      const why = await refused(held, at, sincePress);
      if (stopped) return;
      if (why === null) {
        used = framed() !== null;
        lent = false;
        if (held === frame) thefts = [];
        return;
      }
      counts = why;
    }
    back();
    if (sincePress && held && held !== frame) return;
    const now = performance.now();
    // As a page does that loads again and focuses its field.
    const idle = held && at - typed > SPAN && now - at < HELD;
    if (sincePress && idle) counts = Math.min(counts, DOUBT);
    thefts = [
      ...thefts.filter((theft) => sincePress || now - theft.at < SPAN),
      { at: now, counts },
    ];
    if (thefts.reduce((sum, theft) => sum + theft.counts, 0) >= options.limit()) options.taken();
  };
  // Not within the event: the frame is not yet the one with the focus. A check under way is
  // never put off, or a page that takes the focus again and again would never be looked at.
  const left = () => {
    if (pending || stopped) return;
    pending = true;
    const at = performance.now();
    setTimeout(async () => {
      if (!stopped) await lost(at);
      pending = false;
      // Taken again meanwhile.
      if (sincePress && !used && inFront() && framed()) left();
    });
  };
  // The keys are Hive's again without a focus of its own: a press on its page.
  const here = () => {
    if (!framed()) leave();
  };
  /**
   * A key sent to Hive's page after a frame took the focus and before it has the keys, for which
   * nothing here has the focus: it goes to what had it. What is done with a key not handled there
   * the browser does where the focus then is.
   */
  const handed = (e: KeyboardEvent) => {
    back();
    if (framed()) return;
    e.stopImmediatePropagation();
    const again = new KeyboardEvent("keydown", e);
    if (!(document.activeElement ?? document.body).dispatchEvent(again)) e.preventDefault();
  };
  const got = (e: Event) => {
    // When it was made: a page that holds the thread has it handled late.
    input = e.timeStamp;
    const { key } = e as KeyboardEvent;
    if (key?.length === 1) typed = input;
    tab = key === "Tab" ? e : null;
    lent = lent && dialog();
    if (key && !e.defaultPrevented && !used && framed()) handed(e as KeyboardEvent);
  };
  const pointed = (e: Event) => {
    over = e.target;
  };
  const gone = (e: Event) => {
    if (!(e as PointerEvent).relatedTarget) over = document;
  };
  document.addEventListener("focusin", moved);
  window.addEventListener("blur", left);
  window.addEventListener("focus", here);
  window.addEventListener("keydown", got, true);
  window.addEventListener("pointerdown", got, true);
  window.addEventListener("pointerover", pointed, true);
  window.addEventListener("pointerout", gone, true);
  // The user was in a page: no theft.
  if (framed() && !used) back();
  // Taken while the app was not in front, which may tell nothing at the time.
  const unwatch = watchFocus((focused) => {
    if (!focused) {
      // Out of the app the page's own events are all there is, and a frame that takes the focus
      // from Hive is not another app.
      if (!isTauri() && document.hasFocus()) return;
      // There hasFocus() alone tells, as no event may say that Hive is back.
      behind = isTauri();
      away = true;
      over = null;
      return;
    }
    // There a frame that gives the focus back says so too.
    if (isTauri() || away) input = performance.now();
    behind = false;
    away = false;
    if (framed()) left();
  });
  return () => {
    stopped = true;
    unwatch();
    document.removeEventListener("focusin", moved);
    window.removeEventListener("blur", left);
    window.removeEventListener("focus", here);
    window.removeEventListener("keydown", got, true);
    window.removeEventListener("pointerdown", got, true);
    window.removeEventListener("pointerover", pointed, true);
    window.removeEventListener("pointerout", gone, true);
  };
}

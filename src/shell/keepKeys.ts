/** How often a page may take the keyboard before `taken` is told: a page loading again may once. */
export const TAKEN = 3;

/**
 * Keeps the keyboard in the app while `frame`'s page would take it (38.14): a page the user has
 * clicked in once may focus itself at any time, `inert` or not, and be given what is typed for
 * Hive. The focus goes back to what had it, or to `home` when that is gone. A key may still fall
 * between the two, so `taken` is told of a page that does it again and again, to close it.
 */
export function keepKeys(
  frame: HTMLIFrameElement,
  home: () => HTMLElement | null,
  taken: () => void,
): () => void {
  let last: Element | null = document.activeElement;
  let times = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const moved = (e: FocusEvent) => {
    if (e.target !== frame) last = e.target as Element;
  };
  const back = () => {
    // The window lost the keys, not to the page: the user went to another app.
    if (document.activeElement !== frame) return;
    // Left first: else the frame still gets the keys.
    frame.blur();
    const to = last?.isConnected && last !== frame && last !== document.body ? last : home();
    (to as HTMLElement | null)?.focus();
    times++;
    if (times === TAKEN) taken();
  };
  // Not within the event: the frame is not yet the one with the focus.
  const left = () => {
    clearTimeout(timer);
    timer = setTimeout(back);
  };
  document.addEventListener("focusin", moved);
  window.addEventListener("blur", left);
  // It may have them already.
  left();
  return () => {
    clearTimeout(timer);
    document.removeEventListener("focusin", moved);
    window.removeEventListener("blur", left);
  };
}

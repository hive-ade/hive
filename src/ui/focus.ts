// What has the keyboard as a menu or a dialog opens, to give it back when that closes.

const FOCUSABLE = "a[href], button, input, select, textarea, [tabindex]";

/** What the pointer was last pressed on that can have the focus; none once a key is pressed. */
let pressed: HTMLElement | null = null;

window.addEventListener(
  "pointerdown",
  (event) => {
    pressed = (event.target as Element).closest?.<HTMLElement>(FOCUSABLE) ?? null;
  },
  { capture: true },
);
window.addEventListener(
  "keydown",
  () => {
    pressed = null;
  },
  { capture: true },
);

/**
 * The element with the focus; or, with none, the button or row just pressed: WebKit gives a
 * clicked button no focus and takes it from what had it, where Chromium focuses the button.
 */
export function focusHolder(): HTMLElement | null {
  const now = document.activeElement as HTMLElement | null;
  if (now && now !== document.body) return now;
  return pressed?.isConnected ? pressed : null;
}

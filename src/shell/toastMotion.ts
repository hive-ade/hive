/**
 * The toasts' motion (33.23, docs/review/design/motion.md), beside the stylesheet's arrival: a
 * toast taken away fades where it was, as a picture that takes no clicks (its notice is gone from
 * the store at once), and the others glide to their new place, from wherever they are by then.
 * The stylesheet has the durations and, under reduced motion, no glide. Focus that was on what
 * left goes to the next toast, else back where it came from.
 */
export function moveToasts(region: HTMLElement): () => void {
  /** How far above the region's bottom each toast sits, and where on screen. */
  let was = new Map<Element, { rise: number; box: DOMRect }>();
  let clicked: EventTarget | null = null;
  let held: { toast: Node | null; before: HTMLElement | null } = { toast: null, before: null };
  const toastOf = (target: EventTarget | null) => (target as Element).closest(".toast");

  const note = () => {
    was = new Map(
      [...region.children].map((el) => {
        const { offsetTop } = el as HTMLElement;
        return [el, { rise: region.offsetHeight - offsetTop, box: el.getBoundingClientRect() }];
      }),
    );
  };
  const glide = (el: HTMLElement, rise: number) => {
    const { transform } = getComputedStyle(el);
    const now = transform && transform !== "none" ? new DOMMatrixReadOnly(transform).m42 : 0;
    const from = now + region.offsetHeight - el.offsetTop - rise;
    if (from === now) return;
    // Put where it was drawn, then let go: the stylesheet's transition takes it to its place.
    el.style.transitionProperty = "opacity, translate";
    el.style.transform = `translateY(${from}px)`;
    void el.offsetHeight;
    el.style.transitionProperty = "";
    el.style.transform = "";
  };
  const fade = (el: HTMLElement, box: DOMRect) => {
    const picture = el.cloneNode(true) as HTMLElement;
    picture.classList.add("leaving");
    picture.setAttribute("aria-hidden", "true");
    picture.inert = true;
    picture.style.left = `${box.left}px`;
    picture.style.top = `${box.top}px`;
    (region.parentElement as HTMLElement).append(picture);
    // The stylesheet's fade; with none, there is nothing to wait for.
    void Promise.allSettled(picture.getAnimations().map((a) => a.finished)).then(() =>
      picture.remove(),
    );
  };

  const changed = new MutationObserver((records) => {
    for (const el of records.flatMap((r) => [...r.removedNodes]) as HTMLElement[]) {
      const place = was.get(el);
      // A confirmation whose life ended has faded already.
      if (place && (el.dataset.kind !== "info" || el === clicked)) fade(el, place.box);
      if (el === held.toast && document.activeElement === document.body) {
        const { before } = held;
        (region.querySelector<HTMLElement>(".toast-close") ?? before)?.focus();
        held.before = before;
      }
    }
    for (const el of region.children) {
      const place = was.get(el);
      if (place) glide(el as HTMLElement, place.rise);
    }
    note();
  });
  const onClick = (e: Event) => {
    clicked = toastOf(e.target);
  };
  const onFocus = (e: FocusEvent) => {
    const from = e.relatedTarget as HTMLElement | null;
    const before = from && region.contains(from) ? held.before : from;
    held = { toast: toastOf(e.target), before };
  };
  note();
  changed.observe(region, { childList: true });
  region.addEventListener("click", onClick, true);
  region.addEventListener("focusin", onFocus);
  return () => {
    changed.disconnect();
    region.removeEventListener("click", onClick, true);
    region.removeEventListener("focusin", onFocus);
  };
}

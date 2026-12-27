import { afterEach, beforeEach, expect, spyOn, test } from "bun:test";
import { moveToasts } from "./toastMotion";

const ROW = 40;
let page: HTMLElement;
let region: HTMLElement;
let stop: () => void;
const spies: { mockRestore: () => void }[] = [];

/** A toast in the region, `kind` as `Toasts` marks it. */
function toast(kind: "error" | "info" = "error"): HTMLElement {
  const el = document.createElement("div");
  el.className = "toast";
  el.dataset.kind = kind;
  el.innerHTML = '<button class="toast-close">×</button>';
  region.append(el);
  return el;
}
const close = (el: HTMLElement) => el.querySelector("button") as HTMLButtonElement;
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));
const pictures = () => [...page.querySelectorAll<HTMLElement>(".leaving")];

beforeEach(() => {
  document.body.innerHTML = '<button id="before"></button><div id="page"><div></div></div>';
  page = document.getElementById("page") as HTMLElement;
  region = page.firstElementChild as HTMLElement;
  // Stacked rows of 40px, as the browser would lay them out.
  spies.push(
    spyOn(HTMLElement.prototype, "offsetTop", "get").mockImplementation(function (
      this: HTMLElement,
    ) {
      return [...region.children].indexOf(this) * ROW;
    }),
    spyOn(region, "offsetHeight", "get").mockImplementation(() => region.children.length * ROW),
    spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
      left: 10,
      top: 20,
    } as DOMRect),
  );
});

afterEach(() => {
  stop();
  for (const spy of spies.splice(0)) spy.mockRestore();
  document.body.innerHTML = "";
});

/** The transforms an element was given, in turn. */
function given(el: HTMLElement): string[] {
  const seen: string[] = [];
  const style = {
    transitionProperty: "",
    set transform(value: string) {
      seen.push(value);
    },
  };
  Object.defineProperty(el, "style", { value: style });
  return seen;
}

test("one taken away fades as a picture where it was; the ones above it glide down to their place", async () => {
  // Kept until its fade ends.
  let end = () => {};
  const fades = spyOn(HTMLElement.prototype, "getAnimations").mockReturnValue([
    { finished: new Promise<void>((resolve) => (end = resolve)) } as unknown as Animation,
  ]);
  spies.push(fades);
  const [above, gone, under] = [toast(), toast(), toast()];
  stop = moveToasts(region);
  const [up, down] = [given(above), given(under)];
  gone.remove();
  await settled();
  const [picture] = pictures();
  expect(picture?.style.cssText).toBe("left: 10px; top: 20px;");
  expect([picture?.inert, picture?.getAttribute("aria-hidden")]).toEqual([true, "true"]);
  // Put where it was, then let go to its place; the one under it never moved.
  expect(up).toEqual([`translateY(-${ROW}px)`, ""]);
  expect(down).toEqual([]);
  expect(above.style.transitionProperty).toBe("");
  end();
  await settled();
  expect(pictures()).toEqual([]);
});

test("one still gliding starts from where it is by then", async () => {
  const [above, gone] = [toast(), toast()];
  stop = moveToasts(region);
  const style = spyOn(globalThis, "getComputedStyle").mockReturnValue({
    transform: "matrix(1, 0, 0, 1, 0, -12)",
  } as CSSStyleDeclaration);
  spies.push(style);
  const up = given(above);
  gone.remove();
  await settled();
  expect(up).toEqual([`translateY(-${ROW + 12}px)`, ""]);
});

test("a confirmation whose life ended leaves no picture; one dismissed does", async () => {
  const appended = spyOn(page, "append");
  spies.push(appended);
  const [first, second] = [toast("info"), toast("info")];
  stop = moveToasts(region);
  first.remove();
  await settled();
  expect(appended).not.toHaveBeenCalled();
  close(second).click();
  second.remove();
  await settled();
  expect(appended).toHaveBeenCalledTimes(1);
});

test("the focus of one dismissed goes to the next toast, then back where it came from", async () => {
  const before = document.getElementById("before") as HTMLElement;
  const [first, second] = [toast(), toast()];
  stop = moveToasts(region);
  before.focus();
  close(first).focus();
  first.remove();
  await settled();
  expect(document.activeElement).toBe(close(second));
  second.remove();
  await settled();
  expect(document.activeElement).toBe(before);
  // A toast that leaves while the focus is elsewhere moves nothing.
  const third = toast();
  await settled();
  third.remove();
  await settled();
  expect(document.activeElement).toBe(before);
});

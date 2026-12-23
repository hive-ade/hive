import { mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, type Page, test } from "@playwright/test";

// SCRATCH SPEC OF 33.23 (never committed under e2e/): today's motion, measured in the running
// app on the mock transport. Every animation and transition the page has at a few moments, read
// with `document.getAnimations()` (what really runs, not what the style sheet says), focused,
// out of focus and under `prefers-reduced-motion`. Writes MOTION_OUT/measure-<browser>.json.
// `getAnimations()` sees only what runs at the moment it is called, and the computed transitions
// "at rest" only what an element has before any event: a transition declared on a class that an
// event adds (xterm's scrollbar, `.visible` / `.invisible.fade`) escapes both. So the spec also reads
// every rule of every style sheet the page loads (its own, xterm's, CodeMirror's injected ones) for a
// transition or an animation (`declared`), and scrolls a terminal to catch the scrollbar's fade.
const OUT = resolve(process.env.MOTION_OUT ?? "target/motion");

type Row = {
  scene: string;
  target: string;
  kind: string;
  name: string;
  duration: number | string;
  delay: number;
  easing: string;
  iterations: number | string;
  properties: string[];
  playState: string;
};

/** Every animation and transition running in the page now. */
const inventory = (page: Page, scene: string) =>
  page.evaluate((scene) => {
    const where = (el: Element | null): string => {
      if (!el) return "?";
      const cls = [...el.classList].slice(0, 2).join(".");
      const state = el.getAttribute("data-state");
      return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${state ? `[data-state=${state}]` : ""}`;
    };
    return document.getAnimations().map((a) => {
      const effect = a.effect as KeyframeEffect;
      const timing = effect.getComputedTiming();
      const target = effect.target as Element | null;
      const pseudo = effect.pseudoElement ?? "";
      const props = [
        ...new Set(
          effect
            .getKeyframes()
            .flatMap((k) => Object.keys(k))
            .filter((k) => !["offset", "easing", "composite", "computedOffset"].includes(k)),
        ),
      ];
      return {
        scene,
        target: where(target) + pseudo,
        kind: a.constructor.name,
        name:
          (a as CSSAnimation).animationName ?? (a as CSSTransition).transitionProperty ?? "(waapi)",
        duration: timing.duration as number,
        delay: timing.delay ?? 0,
        easing: effect.getTiming().easing ?? "",
        iterations: timing.iterations === Infinity ? "infinite" : (timing.iterations ?? 1),
        properties: props,
        playState: a.playState,
      };
    });
  }, scene);

const focus = (page: Page, type: "focus" | "blur") =>
  page.evaluate((type) => window.dispatchEvent(new Event(type)), type);

/** Every element of the page whose computed transition is not none/0s (what could animate). */
const transitions = (page: Page) =>
  page.evaluate(() => {
    const found = new Map<string, string>();
    for (const el of document.querySelectorAll("*")) {
      const cs = getComputedStyle(el);
      const d = cs.transitionDuration.split(",").some((x) => Number.parseFloat(x) > 0);
      if (!d) continue;
      const key = `${el.tagName.toLowerCase()}.${[...el.classList].slice(0, 2).join(".")}`;
      found.set(key, `${cs.transitionProperty} ${cs.transitionDuration} ${cs.transitionTimingFunction}`);
    }
    return Object.fromEntries(found);
  });

test("motion: today's animations, measured", async ({ page, browserName }) => {
  test.setTimeout(120_000);
  const rows: Row[] = [];
  const notes: Record<string, unknown> = {};

  // 1. The states mock: working agents spin.
  await page.goto("/?mock=states");
  await expect(page.locator(".statusbar")).toContainText("connected");
  await focus(page, "focus");
  await page.waitForTimeout(300);
  rows.push(...(await inventory(page, "states, focused")));
  await focus(page, "blur");
  await page.waitForTimeout(100);
  rows.push(...(await inventory(page, "states, out of focus")));
  await focus(page, "focus");
  notes.transitionsAtRest = await transitions(page);

  // 2. The same under prefers-reduced-motion.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.waitForTimeout(200);
  rows.push(...(await inventory(page, "states, reduced motion")));
  await page.emulateMedia({ reducedMotion: "no-preference" });

  // 3. An indeterminate progress bar on a terminal's tab.
  await page.goto("/");
  await expect(page.locator(".statusbar")).toContainText("connected");
  await focus(page, "focus");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login", exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".xterm-helper-textarea").last()).toBeFocused();
  await page.keyboard.type("progress indeterminate 0");
  await page.keyboard.press("Enter");
  await expect(page.locator(".tab-progress[data-state=indeterminate]")).toBeVisible();
  rows.push(...(await inventory(page, "busy tab bar")));
  await page.keyboard.type("progress normal 40");
  await page.keyboard.press("Enter");
  await page.waitForTimeout(100);
  notes.determinate = await page
    .locator(".tab-progress")
    .first()
    .evaluate((el) => ({
      style: el.getAttribute("style"),
      background: getComputedStyle(el).backgroundImage,
      transition: getComputedStyle(el).transition,
    }));

  // 4. A dialog: opens and closes at once; glides only when it grows while open.
  await tree.getByRole("button", { name: "fix-login", exact: true }).click({ button: "right" });
  const menuRows = await inventory(page, "context menu open");
  rows.push(...menuRows);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Meta+,");
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings).toBeVisible();
  rows.push(...(await inventory(page, "dialog just opened")));
  notes.dialog = await settings.evaluate((el) => ({
    transition: getComputedStyle(el).transition,
    placed: el.hasAttribute("data-placed"),
    backdrop: getComputedStyle(el, "::backdrop").transition,
  }));
  await page.keyboard.press("Escape");

  // 5. Toasts: an error and a confirmation.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive, withNotice } = await import(/* @vite-ignore */ url);
    useHive.setState((s: never) => withNotice(s, "error", "Could not remove shop: close its terminals first."));
    useHive.setState((s: never) => withNotice(s, "info", "Copied the path."));
  });
  await expect(page.locator(".toast")).toHaveCount(2);
  rows.push(...(await inventory(page, "two toasts")));

  // 6. The editor's caret (CodeMirror draws its own and blinks it).
  await page.getByRole("region", { name: "Files" }).getByRole("treeitem", { name: "README.md" }).click();
  const view = page.getByRole("region", { name: "README.md" });
  await view.locator(".cm-line").first().click();
  await page.waitForTimeout(200);
  rows.push(...(await inventory(page, "editor focused")));

  // 7. A terminal scrolled: xterm's scrollbar fades in, then out 500 ms after the last scroll.
  await page.getByRole("tab", { name: /^fix-login/ }).first().click();
  const term = page.locator(".xterm").last();
  await term.click();
  for (let i = 0; i < 80; i++) await page.keyboard.press("Enter");
  await term.hover();
  await page.mouse.wheel(0, -400);
  await page.waitForTimeout(160);
  rows.push(...(await inventory(page, "terminal scrolled")));
  await page.mouse.move(5, 5);
  await page.waitForTimeout(700);
  rows.push(...(await inventory(page, "terminal, 700 ms after the scroll")));
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.waitForTimeout(1000);
  await term.hover();
  await page.mouse.wheel(0, 300);
  await page.waitForTimeout(160);
  rows.push(...(await inventory(page, "terminal, reduced motion, scrolled")));
  await page.mouse.move(5, 5);
  await page.waitForTimeout(700);
  rows.push(...(await inventory(page, "terminal, reduced motion, 700 ms after the scroll")));
  await page.emulateMedia({ reducedMotion: "no-preference" });

  // 8. Every rule that declares motion, in every style sheet the page has loaded by now.
  notes.declared = await page.evaluate(() => {
    const out: string[] = [];
    const walk = (rules: CSSRuleList, media: string) => {
      for (const rule of rules) {
        if (rule instanceof CSSKeyframesRule) {
          out.push(`@keyframes ${rule.name}${media ? ` (${media})` : ""}`);
          continue;
        }
        if (rule instanceof CSSStyleRule) {
          // The declarations as written: a shorthand with a var() has no longhands to read.
          const motion = rule.style.cssText
            .split(";")
            .map((d) => d.trim())
            .filter((d) => /^(transition|animation)[a-z-]*:/.test(d) && !/:\s*(none|0s)$/.test(d));
          if (motion.length) out.push(`${rule.selectorText}${media ? ` (${media})` : ""}: ${motion.join("; ")}`);
        }
        // Nested rules (CSS nesting, @media, @supports, @layer).
        const inner = (rule as CSSGroupingRule).cssRules;
        if (inner) walk(inner, rule instanceof CSSMediaRule ? rule.conditionText : media);
      }
    };
    for (const sheet of document.styleSheets) {
      try {
        walk(sheet.cssRules, "");
      } catch {
        out.push(`(unreadable sheet ${sheet.href})`);
      }
    }
    return out;
  });

  mkdirSync(OUT, { recursive: true });
  writeFileSync(
    `${OUT}/measure-${browserName}.json`,
    `${JSON.stringify({ browser: browserName, rows, notes }, null, 1)}\n`,
  );
});

import { expect, type Locator, type Page, test } from "@playwright/test";

// 19.14 (D19.8) against the mock transport: the endless animations rest while Hive is not
// focused, and run again when it is.

/** The play state of the first animation on `el` or its pseudo-elements. */
const playState = (el: Locator) =>
  el.evaluate((node) => node.getAnimations({ subtree: true })[0]?.playState);

const focus = (page: Page, event: "focus" | "blur") =>
  page.evaluate((type) => window.dispatchEvent(new Event(type)), event);

test("animations: the working cell breathes only while Hive is focused", async ({ page }) => {
  await page.goto("/?mock=states");
  const icon = page.locator(".tree-row.agent .state-icon[data-state=working]");
  await focus(page, "focus");
  await expect.poll(() => playState(icon)).toBe("running");
  await focus(page, "blur");
  await expect.poll(() => playState(icon)).toBe("paused");
  await focus(page, "focus");
  await expect.poll(() => playState(icon)).toBe("running");
});

test("animations: the busy tab bar slides on the compositor and rests out of focus", async ({
  page,
}) => {
  await page.goto("/");
  const tab = page.getByRole("tablist").getByRole("tab", { name: "fix-login" });
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(tab).toHaveAttribute("aria-selected", "true");
  await page.keyboard.type("progress indeterminate 0");
  await page.keyboard.press("Enter");
  const bar = tab.getByRole("progressbar");
  await expect(bar).toHaveAttribute("data-state", "indeterminate");
  // A transform, never a repainted background.
  const moved = await bar.evaluate((node) => {
    const keyframes = (node.getAnimations({ subtree: true })[0] as CSSAnimation)
      .effect as KeyframeEffect;
    return keyframes.getKeyframes().flatMap((frame) => Object.keys(frame));
  });
  expect(moved).toContain("transform");
  expect(moved).not.toContain("backgroundPosition");
  await focus(page, "focus");
  await expect.poll(() => playState(bar)).toBe("running");
  await focus(page, "blur");
  await expect.poll(() => playState(bar)).toBe("paused");
  await focus(page, "focus");
  await expect.poll(() => playState(bar)).toBe("running");
});

test("animations: a plugin's progress with no value sweeps as a tab's; still, it is no 0 %", async ({
  page,
}) => {
  await page.goto("/?views=on");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login", exact: true })
    .click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tab", { name: "Containers" }).click();
  const bar = (name: string) =>
    panel.locator(".plugin-progress-bar", { has: page.getByRole("progressbar", { name }) });
  const busy = bar("Waiting for the registry");
  await focus(page, "focus");
  await expect.poll(() => playState(busy)).toBe("running");
  await focus(page, "blur");
  await expect.poll(() => playState(busy)).toBe("paused");
  expect(await playState(bar("Pulling images"))).toBeUndefined();
  // Reduced motion: no sweep, and what is drawn is a ramp over the bar, not the bare track.
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(() => playState(busy)).toBeUndefined();
  const drawn = await busy.evaluate((node) => {
    const { backgroundImage, width, height } = getComputedStyle(node, "::after");
    return { ramp: backgroundImage.startsWith("linear-gradient"), width, height };
  });
  const box = (await busy.boundingBox()) as { width: number };
  expect(drawn).toEqual({ ramp: true, width: `${box.width * 4}px`, height: "4px" });
});

// 34.2: the motion of 33.23 (docs/review/design/motion.md) in the tabs and the terminals.

/** fix-login selected and a terminal open in it, its tab returned. */
async function oneTerminal(page: Page) {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  const tab = page.getByRole("tablist").getByRole("tab", { name: "fix-login" });
  await expect(tab).toHaveAttribute("aria-selected", "true");
  return tab;
}

/** What the service would say: agent `id` in terminal 1, in `state`, with `alert` or none. */
const status = (page: Page, state: string, alert: string | null) =>
  page.evaluate(
    async ({ state, alert }) => {
      const [reduce, mock] = ["/src/reduce.ts", "/src/transport/mock.ts"];
      const { apply } = await import(/* @vite-ignore */ reduce);
      const { agentStatus } = await import(/* @vite-ignore */ mock);
      apply({ type: "agent_state", id: "a", ...agentStatus(state, null, 0, alert), subagents: [] });
    },
    { state, alert },
  );

/** The properties the animations running on `el` change, by animation name. */
const animated = (el: Locator) =>
  el.evaluate((node) =>
    node.getAnimations().map((a) => ({
      name: (a as CSSAnimation).animationName,
      props: ((a.effect as KeyframeEffect).getKeyframes() ?? []).flatMap((f) =>
        Object.keys(f).filter(
          (k) => !["offset", "easing", "composite", "computedOffset"].includes(k),
        ),
      ),
      state: a.playState,
    })),
  );

/**
 * Holds each arrival of a tab's cell at its start, from now on: as the cell is drawn, before any
 * frame, so what is read of it does not depend on how fast the page is. The list has each one with
 * the play state it had.
 */
const holdArrivals = (page: Page) =>
  page.evaluateHandle(() => {
    const held: { arrival: Animation; state: AnimationPlayState }[] = [];
    new MutationObserver(() => {
      const cells = document.querySelectorAll("[role=tablist] .state-icon[data-arrive]");
      for (const arrival of [...cells].flatMap((cell) => cell.getAnimations())) {
        if (held.some((h) => h.arrival === arrival)) continue;
        held.push({ arrival, state: arrival.playState });
        arrival.pause();
      }
    }).observe(document.body, { subtree: true, childList: true, attributeFilter: ["data-arrive"] });
    return held;
  });

for (const reduced of [false, true]) {
  test(`animations: a tab's cell arrives once, only for a status with an alert${reduced ? ", by its opacity under reduced motion" : ""}`, async ({
    page,
  }) => {
    if (reduced) await page.emulateMedia({ reducedMotion: "reduce" });
    await oneTerminal(page);
    await page.evaluate(async (reduce) => {
      const { apply } = await import(/* @vite-ignore */ reduce);
      apply({
        type: "agent_detected",
        channel: 1,
        id: "a",
        project: null,
        worktree: null,
        cwd: null,
      });
    }, "/src/reduce.ts");
    const cell = page.getByRole("tablist").locator(".state-icon");
    // The first state, and one that changes with no alert: drawn at once.
    await status(page, "working", null);
    await expect(cell).toHaveAttribute("data-state", "working");
    await expect(cell).not.toHaveAttribute("data-arrive");
    // Out of focus too, a call arrives: 140 ms of `--ease-out`, scale and opacity (opacity only
    // reduced), then still.
    await focus(page, "blur");
    const arrivals = await holdArrivals(page);
    await status(page, "waiting_permission", "action");
    await expect(cell).toHaveAttribute("data-arrive", "true");
    // One, that ran by itself until it was held.
    const states = () => arrivals.evaluate((held) => held.map((h) => h.state));
    await expect.poll(states).toEqual(["running"]);
    const style = await cell.evaluate((node) => {
      const s = getComputedStyle(node);
      return [
        s.animationName,
        s.animationDuration,
        s.animationTimingFunction,
        s.animationIterationCount,
      ];
    });
    expect(style).toEqual([
      reduced ? "arrive-still" : "arrive",
      "0.14s",
      "cubic-bezier(0.2, 0, 0, 1)",
      "1",
    ]);
    const props = [...new Set((await animated(cell)).flatMap((a) => a.props))].sort();
    expect(props).toEqual(reduced ? ["opacity"] : ["opacity", "scale"]);
    // Let go, it ends by itself.
    await arrivals.evaluate((held) => held[0]?.arrival.play());
    await expect.poll(async () => (await animated(cell)).length).toBe(0);
    // Answered: at once, nothing moves.
    await focus(page, "focus");
    await status(page, "working", null);
    await expect(cell).toHaveAttribute("data-state", "working");
    expect(await animated(cell)).toEqual([]);
    expect(await states()).toHaveLength(1);
  });
}

test("animations: a program's progress fill steps by a transform; the terminal's scrollbar never fades", async ({
  page,
}) => {
  const tab = await oneTerminal(page);
  await page.keyboard.type("progress normal 20");
  await page.keyboard.press("Enter");
  const fill = tab.locator(".tab-progress-fill");
  await expect(fill).toHaveCSS("transform", "matrix(0.2, 0, 0, 1, 0, 0)");
  expect(
    await fill.evaluate((node) => {
      const s = getComputedStyle(node);
      return [s.transitionProperty, s.transitionDuration, s.transitionTimingFunction];
    }),
  ).toEqual(["transform", "0.12s", "cubic-bezier(0.2, 0, 0, 1)"]);
  // The scrollbar xterm shows after a scroll: no transition either way (33.23 Q8).
  await page.evaluate(async (url) => {
    const { terminal } = await import(/* @vite-ignore */ url);
    const lines = Array.from({ length: 300 }, (_, i) => `line ${i}`).join("\r\n");
    await new Promise<void>((done) => terminal(1).write(lines, done));
  }, "/src/terminals.ts");
  const bar = page.locator(
    ".terminal-pane:visible .xterm-scrollable-element > .scrollbar.vertical",
  );
  await expect(bar).toHaveCount(1);
  await expect(bar).toHaveCSS("transition-duration", "0s");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect(fill).toHaveCSS("transition-duration", "0s");
});

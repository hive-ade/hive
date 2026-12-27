import { expect, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 15.3: the session usage as a ring in the status bar, its tooltip on hover and keyboard focus.
for (const theme of ["one-dark", "one-light"]) {
  test(`usage: the session ring and its tooltip in ${theme} (15.3)`, async ({ page }) => {
    await page.goto("/");
    // The mock's windows: 42% of the session, 41% of the week.
    const name = /^Session 42% · resets \d\d:\d\d, Week 41% · resets \w{3} \d\d:\d\d$/;
    const ring = page.locator(".statusbar").getByRole("button", { name });
    await expect(ring).toBeVisible();
    await pickTheme(page, theme);
    const token = (name: string) =>
      page.evaluate(
        (n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim(),
        name,
      );
    const style = (selector: string, property: string) =>
      page
        .locator(selector)
        .evaluate((el, p) => getComputedStyle(el).getPropertyValue(p), property);
    const rgb = (hex: string) =>
      `rgb(${[1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16)).join(", ")})`;

    // The icons' size, a track and an arc to 42%, in the theme's colours.
    const box = await ring.locator("svg").boundingBox();
    expect([box?.width, box?.height]).toEqual([14, 14]);
    expect(await style(".usage-track", "stroke")).toBe(rgb(await token("--text-4")));
    expect(await style(".usage-arc", "stroke")).toBe(rgb(await token("--text-2")));
    await expect(ring.locator(".usage-arc")).toHaveAttribute("stroke-dasharray", "42 100");

    // Hidden until hovered; then above the bar, inside the window, in the panel colours.
    const tip = ring.locator(".usage-tip");
    await expect(tip).toBeHidden();
    await ring.hover();
    await expect(tip).toBeVisible();
    await expect(tip.locator("span")).toHaveText([
      /^Session 42% · resets \d\d:\d\d$/,
      /^Week 41% · resets \w{3} \d\d:\d\d$/,
    ]);
    const [shown, bar, view] = [
      await tip.boundingBox(),
      await page.locator(".statusbar").boundingBox(),
      page.viewportSize(),
    ];
    if (!shown || !bar || !view) throw new Error("no layout");
    expect(shown.y + shown.height).toBeLessThanOrEqual(bar.y);
    expect(shown.x + shown.width).toBeLessThanOrEqual(view.width);
    expect(await style(".usage-tip", "background-color")).toBe(rgb(await token("--panel")));
    expect(await style(".usage-tip", "color")).toBe(rgb(await token("--text")));
    await page.screenshot({ path: `target/e2e/usage-${theme}.png` });
    await page.mouse.move(0, 0);
    await expect(tip).toBeHidden();

    // From the keyboard too.
    await ring.focus();
    await expect(tip).toBeVisible();
    await ring.blur();
    await expect(tip).toBeHidden();
  });
}

// 36.17: how long the prompt cache of an agent waiting for you lasts, on its row in the sidebar.
for (const theme of ["Hive Dark", "Hive Light"]) {
  const slug = theme.toLowerCase().replace(" ", "-");
  test(`usage: a waiting agent's prompt cache counts down in ${theme} (36.17)`, async ({
    page,
  }) => {
    await page.clock.install();
    await page.goto("/?mock=states");
    await pickTheme(page, slug);
    const tree = page.getByRole("navigation", { name: "Projects" });
    const line = (state: string) =>
      tree.locator(".tree-row.agent .state-line", {
        has: page.locator(`.state-label[data-state=${state}]`),
      });
    // The mock's: 8.5 minutes left of 46k tokens, and a large session gone cold.
    const warm = line("waiting_permission").locator(".state-cache");
    const cold = line("waiting_you").locator(".state-cache");
    await expect(warm).toHaveText("cache 8 min");
    await expect(warm).toHaveAttribute("title", /goes cold in 8 min: .* reads 46k tokens again$/);
    await expect(cold).toHaveText("cache cold");
    await expect(cold).toHaveAttribute("title", /the next prompt reads 124k tokens again$/);
    // Only on the agents that wait; a screen reader reads it with the row's name.
    await expect(tree.locator(".state-cache")).toHaveCount(2);
    await expect(tree.getByRole("button", { name: /waiting for you.*cache cold/ })).toBeVisible();
    // Whole, between the state and its time, on one line.
    for (const note of [warm, cold]) {
      const [text, time] = [
        await note.boundingBox(),
        await note.locator("xpath=../*[contains(@class, 'state-time')]").boundingBox(),
      ];
      if (!text || !time) throw new Error("no layout");
      expect(text.x + text.width).toBeLessThanOrEqual(time.x);
      expect(Math.abs(text.y - time.y)).toBeLessThan(2);
    }
    const whole = (el: Element) => el.scrollWidth <= el.clientWidth;
    const state = line("waiting_you").locator(".state-label");
    expect(await state.evaluate(whole)).toBe(true);
    await expectNoAxeViolations(page, [".state-line"]);
    await page.screenshot({ path: `target/e2e/cache-${slug}.png` });
    // In the narrowest sidebar the state's name keeps the line and the cache leaves it.
    const edge = page.getByRole("separator", { name: "Resize the sidebar" });
    await edge.focus();
    for (let i = 0; i < 6; i++) await edge.press("ArrowLeft");
    await expect(warm).toBeHidden();
    await expect(cold).toBeHidden();
    expect(await state.evaluate(whole)).toBe(true);
    for (let i = 0; i < 6; i++) await edge.press("ArrowRight");
    await expect(cold).toBeVisible();
    // Its last minute, then nothing: a small session.
    await page.clock.fastForward("08:00");
    await expect(warm).toHaveText("cache <1 min");
    await page.clock.fastForward("01:00");
    await expect(warm).toHaveCount(0);
    await expect(cold).toHaveText("cache cold");
  });
}

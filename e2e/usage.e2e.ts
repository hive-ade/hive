import { expect, type Locator, test } from "@playwright/test";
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
    await expect(cold).toHaveText("cache cold");
    const tooltip = (note: Locator) =>
      note.locator("xpath=ancestor::*[contains(@class, 'tree-row')]");
    await expect(tooltip(warm)).toHaveAttribute("title", /cold in 8 min: .* 46k tokens again$/);
    await expect(tooltip(cold)).toHaveAttribute("title", /next prompt reads 124k tokens again$/);
    // What it runs with comes before it (36.18), a subagent's own on its line.
    const runs = /\nModel: claude-opus-5-5 · Effort: high\nThe prompt cache/;
    await expect(tooltip(warm)).toHaveAttribute("title", runs);
    const explore = tree.locator(".subagent-line", { hasText: "Searching useSession" });
    await expect(explore).toHaveAttribute("title", "Model: claude-haiku-4-5 · Effort: low");
    // Only on the agents that wait; a screen reader reads it with the row's name.
    await expect(tree.locator(".state-cache")).toHaveCount(2);
    await expect(tree.getByRole("button", { name: /waiting for you.*cache cold/ })).toBeVisible();
    // The state's line: its name's box and text, whether its cache shows, and what follows.
    const layout = (state: string) =>
      line(state).evaluate((el) => {
        const box = (selector: string) => el.querySelector(selector)?.getBoundingClientRect();
        const [name, note, time] = [".state-label", ".state-cache", ".state-time"].map(box);
        const range = document.createRange();
        range.selectNodeContents(el.querySelector(".state-label") as Element);
        if (!name || !time) throw new Error("no layout");
        const shown = !!note && Math.abs(note.y - time.y) < 2;
        return {
          name: name.width,
          whole: range.getBoundingClientRect().width <= name.width + 0.02,
          shown,
          apart: !shown || (note.x >= name.right && note.right <= time.x),
          room: time.x - name.x,
        };
      });
    const edge = page.getByRole("separator", { name: "Resize the sidebar" });
    // The default 264 px: no name is cut; the longer one leaves the cache no room.
    const [permission, you] = ["waiting_permission", "waiting_you"];
    expect(await layout(permission)).toMatchObject({ whole: true, shown: false });
    expect(await layout(you)).toMatchObject({ whole: true, shown: true, apart: true });
    await expectNoAxeViolations(page, [".state-line"]);
    await page.screenshot({ path: `target/e2e/cache-${slug}.png` });
    // Wider, both caches show.
    await edge.focus();
    for (let i = 0; i < 6; i++) await edge.press("ArrowRight");
    expect(await layout(permission)).toMatchObject({ whole: true, shown: true, apart: true });
    // The least: no cache. The longer name is cut there with or without one: it has the whole line
    // up to the time (and its 6 px gap), and no name has less than without a cache.
    for (let i = 0; i < 12; i++) await edge.press("ArrowLeft");
    await expect(edge).toHaveAttribute("aria-valuenow", "200");
    const least = [await layout(permission), await layout(you)];
    expect(least).toMatchObject([{ shown: false }, { whole: true, shown: false }]);
    expect(least[0]?.name).toBeCloseTo((least[0]?.room ?? 0) - 6, 1);
    await page.evaluate(async (reduce) => {
      const { apply } = await import(/* @vite-ignore */ reduce);
      const gone = (id: string) => apply({ type: "agent_cache", id, cache: null });
      for (const id of ["mock-state-2", "mock-state-3"]) gone(id);
    }, "/src/reduce.ts");
    await expect(tree.locator(".state-cache")).toHaveCount(0);
    const without = [await layout(permission), await layout(you)];
    for (const [i, { name }] of without.entries())
      expect(least[i]?.name).toBeGreaterThanOrEqual(name - 0.02);
  });

  test(`usage: a prompt cache's last minute, then cold in ${theme} (36.17)`, async ({ page }) => {
    await page.clock.install();
    await page.goto("/?mock=states");
    await pickTheme(page, slug);
    const notes = page.getByRole("navigation", { name: "Projects" }).locator(".state-cache");
    await expect(notes).toHaveText(["cache 8 min", "cache cold"]);
    // A small session says nothing once cold.
    await page.clock.fastForward("08:00");
    await expect(notes).toHaveText(["cache <1 min", "cache cold"]);
    await page.clock.fastForward("01:00");
    await expect(notes).toHaveText(["cache cold"]);
  });
}

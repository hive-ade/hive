import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// 34.2 (`docs/review/design/identity.md` §5.2, the combination R): the tab strip is the window's
// frame, the terminals an inset pane, and the open tab a piece of that pane joined to it; under
// load the other tabs shrink before the strip scrolls (33.2 Q9 item 4, on probation).

const tabs = (page: Page) => page.getByRole("tablist", { name: "Open terminals and files" });
const plus = (page: Page) => page.getByRole("button", { name: "New terminal or file" });

/** fix-login selected, with `count` terminals open in it. */
async function terminals(page: Page, count: number) {
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  for (let i = 1; i <= count; i++) {
    await plus(page).click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(tabs(page).getByRole("tab")).toHaveCount(i);
  }
}

/** The colour `value` resolves to, inside `within` (the page by default). */
const colourOf = (page: Page, value: string, within = "body") =>
  page.evaluate(
    ([value, within]) => {
      const probe = document.createElement("i");
      probe.style.color = value.startsWith("--") ? `var(${value})` : value;
      document.querySelector(within)?.append(probe);
      const colour = getComputedStyle(probe).color;
      probe.remove();
      return colour;
    },
    [value, within] as const,
  );

for (const theme of ["hive-dark", "hive-light", "one-dark", "one-light"]) {
  test(`tab bar: the open tab is the pane's ear, the strip the frame, in ${theme}`, async ({
    page,
  }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    await terminals(page, 2);
    const open = page.locator('.tab[data-active="true"]');
    const other = page.locator('.tab[data-active="false"]');
    const body = page.locator(".terminal-body");
    await expect(page.locator(".terminals")).toHaveCSS(
      "background-color",
      await colourOf(page, "--window"),
    );
    await expect(body).toHaveCSS("background-color", await colourOf(page, "--pane"));
    await expect(open).toHaveCSS("background-color", await colourOf(page, "--pane"));
    await expect(other).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
    // Joined: the open tab ends on the pane's top edge, its border covered; one pixel taller.
    const [tab, pane, rest] = await Promise.all([
      open.boundingBox(),
      body.boundingBox(),
      other.boundingBox(),
    ]);
    expect(tab && pane && tab.y + tab.height).toBe(pane && pane.y + 1);
    expect(tab && rest && tab.height - rest.height).toBe(1);
    // Every word of the strip and the open tab is AA (the inactive tabs' on the frame).
    await expectNoAxeViolations(page, [".tab", ".new-tab"]);
  });
}

/** The pane's top-left corner radius (`0px` square, the theme's `--radius-lg` curved). */
const corner = (page: Page) =>
  page.locator(".terminal-body").evaluate((el) => getComputedStyle(el).borderTopLeftRadius);

/** How far the centre of "+" is from the centre of a tab's height (`--tab-h`). */
const offAxis = (page: Page) =>
  page.evaluate(() => {
    const centre = (el: Element) => {
      const box = el.getBoundingClientRect();
      return box.y + box.height / 2;
    };
    const tab = document.querySelector('.tab:not([data-active="true"])') as HTMLElement;
    const plus = document.querySelector(".new-tab") as HTMLElement;
    return Math.abs(centre(plus) - centre(tab));
  });

// 35.5: the first tab starts at the pane's left edge; while it has an outline (it is the open one,
// or half of a pair, shown or hidden) the pane's top-left corner is square, so the outline's side
// and the pane's are one line.
for (const theme of ["hive-dark", "one-light"]) {
  test(`tab bar: the first tab is flush with the pane, its corner square under an open tab or a pair, in ${theme}`, async ({
    page,
  }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    await terminals(page, 1);
    const body = page.locator(".terminal-body");
    const first = page.locator(".tab").first();
    const [tab, pane] = await Promise.all([first.boundingBox(), body.boundingBox()]);
    expect(tab).not.toBeNull();
    expect(pane).not.toBeNull();
    expect(tab?.x).toBe(pane?.x);
    await expect.poll(() => corner(page)).toBe("0px");
    await plus(page).click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(tabs(page).getByRole("tab")).toHaveCount(2);
    // Another tab open: the corner keeps its curve under the inactive first tab.
    const radius = await page.evaluate(() =>
      getComputedStyle(document.documentElement).getPropertyValue("--radius-lg").trim(),
    );
    await expect.poll(() => corner(page)).toBe(radius);
    await first.click();
    await expect.poll(() => corner(page)).toBe("0px");
    // A pair as the first tab: square while it is shown, whichever half has the focus.
    await page.keyboard.press(`${mod}+Shift+D`);
    await expect(page.locator(".tab[data-pair]")).toHaveCount(2);
    await expect.poll(() => corner(page)).toBe("0px");
    await page.locator(".tab").nth(1).click();
    await expect(first).toHaveAttribute("data-split", "view");
    await expect.poll(() => corner(page)).toBe("0px");
    // A third tab open hides the pair, which keeps its outline: still square under it.
    await plus(page).click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(tabs(page).getByRole("tab")).toHaveCount(3);
    await expect(first).toHaveAttribute("data-split", "paired");
    await expect.poll(() => corner(page)).toBe("0px");
  });
}

test('tab bar: "+" floats centred on the tabs\' height, with the side panel open or closed', async ({
  page,
}) => {
  await page.goto("/");
  await terminals(page, 2);
  expect(await offAxis(page)).toBeLessThanOrEqual(0.5);
  const side = page.getByRole("complementary", { name: "Side panel" });
  await side.getByTitle(/^Close/).click();
  await expect(page.locator(".right-panel.view-closed")).toHaveCount(1);
  expect(await offAxis(page)).toBeLessThanOrEqual(0.5);
});

test("tab bar: under load the other tabs shrink by their names only, the open one keeps its name, then the strip scrolls", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 600 });
  await page.goto("/");
  await terminals(page, 3);
  const strip = page.locator(".tabs");
  const all = tabs(page).getByRole("tab");
  const widths = () =>
    page
      .locator(".tab")
      .evaluateAll((els) => els.map((el) => Math.round(el.getBoundingClientRect().width)));
  const roomy = await widths();
  // Room for all: each as wide as its name.
  expect(new Set(roomy).size).toBe(1);
  // The first gets a label and a program's progress, the second ends (an exit clears a label):
  // words that must stay whole however narrow their tabs get.
  for (const [i, lines] of [
    [0, ["hive badge deploy", "progress normal 40"]],
    [1, ["exit"]],
  ] as const) {
    await all.nth(i).click();
    for (const line of lines) {
      await page.keyboard.type(line);
      await page.keyboard.press("Enter");
    }
  }
  await expect(all.nth(0)).toHaveAccessibleName("fix-login deploy 40");
  await expect(all.nth(1)).toHaveAccessibleName("fix-login exited");
  await all.nth(2).click();
  // Nine more: the inactive ones shrink to their least width before anything scrolls, while
  // the open tab keeps its full width; "+" stays in view, outside the tablist.
  for (let i = 4; i <= 12; i++) {
    await plus(page).click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(all).toHaveCount(i);
  }
  await expect(tabs(page).getByRole("button", { name: "New terminal or file" })).toHaveCount(0);
  const least = await page.evaluate(() =>
    Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--tab-min-w")),
  );
  const crowded = await widths();
  const active = await page
    .locator(".tab")
    .evaluateAll((els) => els.findIndex((el) => el.getAttribute("data-active") === "true"));
  expect(active).toBe(11);
  expect(crowded[active]).toBe(roomy[0] as number);
  for (const [i, width] of crowded.entries()) if (i > 1 && i !== active) expect(width).toBe(least);
  // The labelled and the ended tab at their least: the name is cut, the chip, the progress and
  // the note are whole, so those tabs are wider by them.
  const parts = await page.locator(".tab").evaluateAll((all) =>
    all.slice(0, 2).map((tab) => {
      const label = tab.querySelector(".tab-label") as HTMLElement;
      const name = tab.querySelector(".tab-name") as HTMLElement;
      const edge = label.getBoundingClientRect().right;
      const whole = [".label-badge", ".tab-progress", ".tab-note"].flatMap((sel) => {
        const el = tab.querySelector(sel) as HTMLElement | null;
        return el
          ? [el.getBoundingClientRect().right <= edge && el.scrollWidth <= el.clientWidth]
          : [];
      });
      return { cut: name.scrollHeight > name.clientHeight, whole };
    }),
  );
  expect(parts).toEqual([
    { cut: true, whole: [true, true] },
    { cut: true, whole: [true] },
  ]);
  expect(crowded[0]).toBeGreaterThan(least);
  expect(crowded[1]).toBeGreaterThan(least);
  const [scroll, client] = await strip.evaluate((el) => [el.scrollWidth, el.clientWidth]);
  expect(scroll).toBeGreaterThan(client);
  await expect(plus(page)).toBeInViewport();
  // Crowded, "+" still floats on the tabs' axis (35.5).
  expect(await offAxis(page)).toBeLessThanOrEqual(0.5);
  // Its menu, by the side panel's edge, is above everything there (the panel's resize handle).
  await plus(page).click();
  for (const item of await page.getByRole("menuitem").all()) {
    const box = await item.boundingBox();
    const hit = await page.evaluate(
      ({ x, y }) => document.elementFromPoint(x, y)?.closest('[role="menuitem"]')?.textContent,
      { x: (box?.x ?? 0) + (box?.width ?? 0) - 2, y: (box?.y ?? 0) + (box?.height ?? 0) / 2 },
    );
    expect(hit).toBe(await item.textContent());
  }
});

test("tab bar: \"+\" looks pressed while its menu is open, in the frame's step; its menu in the theme's", async ({
  page,
}) => {
  await page.goto("/");
  await terminals(page, 1);
  const rest = await plus(page).evaluate((el) => getComputedStyle(el).backgroundColor);
  // On the frame (34.1): 8 % of the text's ink over the window, not the theme's `--selected`.
  const step = (share: number) =>
    colourOf(page, `color-mix(in srgb, var(--text) ${share}%, var(--window))`, ".terminals");
  await plus(page).hover();
  await expect(plus(page)).toHaveCSS("background-color", await step(4));
  await plus(page).click();
  await expect(plus(page)).toHaveAttribute("aria-expanded", "true");
  await expect(plus(page)).toHaveCSS("background-color", await step(8));
  const item = page.getByRole("menuitem").first();
  await item.hover();
  await expect(item).toHaveCSS("background-color", await colourOf(page, "--selected"));
  await page.keyboard.press("Escape");
  await expect(plus(page)).toHaveAttribute("aria-expanded", "false");
  await expect(plus(page)).toBeFocused();
  await page.mouse.move(0, 0);
  await expect(plus(page)).toHaveCSS("background-color", rest);
});

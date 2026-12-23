import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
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

/** The computed colour of CSS variable `name` (`rgb(…)`). */
const colourOf = (page: Page, name: string) =>
  page.evaluate((name) => {
    const probe = document.createElement("i");
    probe.style.color = `var(${name})`;
    document.body.append(probe);
    const colour = getComputedStyle(probe).color;
    probe.remove();
    return colour;
  }, name);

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

test("tab bar: under load the other tabs shrink, the open one keeps its name, then the strip scrolls", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1440, height: 600 });
  await page.goto("/");
  await terminals(page, 3);
  const strip = page.locator(".tabs");
  const widths = () =>
    page
      .locator(".tab")
      .evaluateAll((els) => els.map((el) => Math.round(el.getBoundingClientRect().width)));
  const roomy = await widths();
  // Room for all: each as wide as its name.
  expect(new Set(roomy).size).toBe(1);
  // Seven more: the inactive ones shrink to their least width before anything scrolls, while
  // the open tab keeps its full width; "+" stays in view, outside the tablist.
  for (let i = 4; i <= 12; i++) {
    await plus(page).click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(tabs(page).getByRole("tab")).toHaveCount(i);
  }
  await expect(tabs(page).getByRole("button", { name: "New terminal or file" })).toHaveCount(0);
  const least = await page.evaluate(() =>
    Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--tab-min-w")),
  );
  const crowded = await widths();
  const active = await page
    .locator(".tab")
    .evaluateAll((els) => els.findIndex((el) => el.getAttribute("data-active") === "true"));
  expect(crowded[active]).toBe(roomy[0] as number);
  for (const [i, width] of crowded.entries()) if (i !== active) expect(width).toBe(least);
  const [scroll, client] = await strip.evaluate((el) => [el.scrollWidth, el.clientWidth]);
  expect(scroll).toBeGreaterThan(client);
  await expect(plus(page)).toBeInViewport();
});

test('tab bar: "+" looks pressed while its menu is open', async ({ page }) => {
  await page.goto("/");
  await terminals(page, 1);
  const rest = await plus(page).evaluate((el) => getComputedStyle(el).backgroundColor);
  await plus(page).click();
  await expect(plus(page)).toHaveAttribute("aria-expanded", "true");
  await expect(plus(page)).toHaveCSS("background-color", await colourOf(page, "--selected"));
  await page.keyboard.press("Escape");
  await expect(plus(page)).toHaveAttribute("aria-expanded", "false");
  await expect(plus(page)).toBeFocused();
  await page.mouse.move(0, 0);
  await expect(plus(page)).toHaveCSS("background-color", rest);
});

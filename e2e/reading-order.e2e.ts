import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// 37.14: the Diff's files in reading order, what holds nothing to read folded.

/** Opens feat-checkout's Diff, its changes of every class (`?mock=noise`). */
async function openDiff(page: Page) {
  await page.goto("/?mock=noise");
  const projects = page.getByRole("navigation", { name: "Projects" });
  await projects.getByRole("button", { name: "feat-checkout" }).click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Diff" }).click();
  const files = panel.getByRole("tree", { name: "Files" });
  await expect(panel.locator(".files-seen-count")).toHaveText("0 of 5 seen");
  return { panel, files, count: panel.locator(".files-seen-count") };
}

/** Runs the palette's command `name`, from the keyboard. */
async function command(page: Page, name: string) {
  await page.keyboard.press(`${mod}+Shift+P`);
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await palette.getByRole("combobox", { name: /Search commands/ }).fill(name);
  await expect(palette.getByRole("option").first()).toContainText(name);
  await page.keyboard.press("Enter");
  await expect(palette).toHaveCount(0);
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`diff: reading order by keyboard alone, the noise folded (${theme})`, async ({ page }) => {
    const { panel, files, count } = await openDiff(page);
    await pickTheme(page, theme);
    const groups = files.locator("[data-group]");
    await expect(groups).toHaveText([
      /^Code\s*2$/,
      /^Tests\s*1$/,
      /^Docs and settings\s*2$/,
      /^Generated\s*2\+508−394$/,
      /^Renamed only\s*1$/,
    ]);
    await expectNoAxeViolations(page, [".files-tree", ".files-info"]);
    await page.screenshot({ path: `target/e2e/reading-order-${theme}.png` });

    // The tree is one Tab stop: End of the list by arrows, the folded group opened there.
    await files.focus();
    const active = async () =>
      files.locator(`[id="${await files.getAttribute("aria-activedescendant")}"]`);
    for (let i = 0; i < 7; i++) await page.keyboard.press("ArrowDown");
    await expect(await active()).toHaveText(/^Generated/);
    await expect(await active()).toHaveAttribute("aria-expanded", "false");
    await page.keyboard.press("ArrowRight");
    await expect(await active()).toHaveAttribute("aria-expanded", "true");
    await expect(files.getByRole("treeitem", { name: /bun\.lock/ })).toBeVisible();
    await page.keyboard.press("ArrowLeft");
    await expect(files.getByRole("treeitem", { name: /bun\.lock/ })).toHaveCount(0);

    // Next unseen file opens the first one's diff and shows its row.
    await command(page, "Next unseen file");
    await expect(
      page.getByRole("region", { name: "src/checkout/CheckoutSummary.tsx" }),
    ).toBeVisible();
    await expect(await active()).toHaveText(/^CheckoutSummary\.tsx/);
    await expect(await active()).toBeVisible();

    // A group is marked at once; the next unseen file is then the next group's.
    await command(page, "Mark the group as seen: Code");
    await expect(count).toHaveText("2 of 5 seen");
    await expect(panel.getByRole("button", { name: "Seen: the group Code" })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await command(page, "Next unseen file");
    await expect(page.getByRole("region", { name: "src/checkout/shipping.test.ts" })).toBeVisible();
  });
}

test("diff: the path order is the list of before, kept for the next run", async ({ page }) => {
  const { panel, files, count } = await openDiff(page);
  const order = panel.getByRole("button", { name: "Reading order" });
  await order.focus();
  await page.keyboard.press("Enter");
  await expect(order).toHaveAttribute("aria-pressed", "false");
  await expect(files.locator("[data-group]")).toHaveCount(0);
  await expect(files.getByRole("treeitem")).toHaveText([/^docs/, /^src/, /^bun\.lock/, /^package/]);
  await expect(count).toHaveText("0 of 8 seen");
  await page.reload();
  await expect(count).toHaveText("0 of 8 seen");
  await expect(files.locator("[data-group]")).toHaveCount(0);
});

test("diff: at its narrowest the panel cuts no control of the groups", async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 500 });
  await page.addInitScript(() =>
    localStorage.setItem("hive.widths", JSON.stringify({ panelWidth: 280, rightPanel: "files" })),
  );
  const { panel, files, count } = await openDiff(page);
  // A comment on a folded file is said on its group.
  await page.evaluate(async () => {
    const url = "/src/reduce.ts";
    const { apply } = await import(/* @vite-ignore */ url);
    const path = "/home/user/projects/shop/.claude/worktrees/feat-checkout";
    const comment = { id: 1, file: "bun.lock", from: 1, to: 1, body: "Why?", code: [], ms: 0 };
    const comments = [{ ...comment, before: [], after: [], author: "you", resolved: false }];
    apply({ type: "comments", path, comments });
  });
  const generated = files.locator("[data-group]").filter({ hasText: "Generated" });
  await expect(generated.getByRole("img", { name: "1 comment" })).toBeVisible();
  const edge = await panel.evaluate((el) => el.getBoundingClientRect());
  for (const control of [
    panel.getByRole("button", { name: "Reading order" }),
    count,
    generated.locator(".seen-mark"),
    files.locator("[data-group]").nth(2).locator(".panel-count"),
  ]) {
    const box = await control.boundingBox();
    expect(box?.x).toBeGreaterThanOrEqual(edge.left);
    expect((box?.x ?? 0) + (box?.width ?? 0)).toBeLessThanOrEqual(edge.right);
  }
  // Nothing scrolls sideways, and the groups' eyes are in the files' column.
  expect(await files.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  const eyes = await files
    .locator(".seen-mark")
    .evaluateAll(
      (all) => new Set(all.map((e) => Math.round(e.getBoundingClientRect().right))).size,
    );
  expect(eyes).toBe(1);
  await page.screenshot({ path: "target/e2e/reading-order-narrow.png" });
});

import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 37.6 against the mock transport: its typed stand-ins `stuck repeating <times>` and
// `stuck long <minutes>` send what the service makes of an agent's tool calls.

async function run(page: Page, line: string) {
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`an agent that looks stuck has a quiet sign that only informs (${theme})`, async ({
    page,
  }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    const tree = page.getByRole("navigation", { name: "Projects" });
    const tab = page.getByRole("tablist").getByRole("tab", { name: "fix-login" });
    await tree.getByRole("button", { name: "fix-login" }).click();
    await page.getByTitle("New terminal or file").click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(tab).toHaveAttribute("aria-selected", "true");
    await run(page, "claude");
    const row = tree.locator(".tree-row.agent");
    await expect(row).toHaveCount(1);
    const sign = row.locator(".stuck-sign");
    await expect(sign).toHaveCount(0);

    await run(page, "stuck repeating 5");
    const again = "Same command 5× in 3 min";
    await expect(sign).toHaveAttribute("aria-label", again);
    await expect(row).toHaveAttribute("title", new RegExp(`\n${again}$`));
    await expect(tab.locator("..")).toHaveAttribute("title", new RegExp(`\n${again}$`));
    await expect(row.getByRole("button", { name: again })).toBeVisible();
    await page.screenshot({ path: `target/e2e/stuck-repeating-${theme}.png` });

    await run(page, "stuck long 40");
    await expect(sign).toHaveAttribute("aria-label", "40 min in the same command");
    // An activity too long for the row gives way: the sign and the time stay whole.
    const activity = row.locator(".state-activity");
    expect(await activity.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
    const [box, mark, time] = [
      await row.boundingBox(),
      await sign.boundingBox(),
      await row.locator(".state-time").boundingBox(),
    ];
    if (!box || !mark || !time) throw new Error("not shown");
    expect(mark.width).toBe(12);
    expect(mark.x + mark.width).toBeLessThanOrEqual(time.x);
    expect(time.x + time.width).toBeLessThanOrEqual(box.x + box.width);
    await expectNoAxeViolations(page, [".sidebar"]);
    await page.screenshot({ path: `target/e2e/stuck-long-${theme}.png` });

    // It asks nothing of the user.
    await expect(page.locator(".pending-count")).toHaveCount(0);
    // It goes with the call.
    await run(page, "state waiting_you");
    await expect(sign).toHaveCount(0);
  });
}

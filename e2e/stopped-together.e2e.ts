import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 36.11: agents stopped by one cause are one row of the bell's list, which opens to them.

/** Starts an agent in `worktree`'s terminal, named `title`, then types `line` to it. */
async function agentIn(page: Page, worktree: string, title: string, line: string) {
  const tree = page.getByRole("navigation", { name: "Projects" });
  const agents = tree.locator(".tree-row.agent");
  const count = await agents.count();
  await tree.getByRole("button", { name: worktree, exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(agents).toHaveCount(count + 1);
  await page.keyboard.insertText(`title ${title}`);
  await page.keyboard.press("Enter");
  await expect(tree.getByText(title, { exact: true })).toBeVisible();
  await page.keyboard.insertText(line);
  await page.keyboard.press("Enter");
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`agents stopped by one limit are one row, opened with the keyboard (${theme})`, async ({
    page,
  }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    await agentIn(page, "fix-login", "first", "state error rate_limit");
    await agentIn(page, "feat-checkout", "second", "state error rate_limit");
    await agentIn(page, "fix-login", "other", "state waiting_permission make");
    const bell = page.locator(".pending-bell");
    // The count goes by agents.
    await expect(bell.locator(".pending-count")).toHaveText("3");
    await bell.focus();
    await page.keyboard.press("Enter");
    const list = page.getByRole("menu", { name: "Notifications" });
    const name = "2 agents stopped: Work's limit";
    const row = list.locator(".inbox-group").first();
    await expect(row).toContainText(name);
    await expect(row).toHaveAttribute("aria-expanded", "false");
    await expect(list.locator(".inbox-pending")).toHaveCount(1);
    await expectNoAxeViolations(page, [".context-menu"]);
    await page.screenshot({ path: `target/e2e/stopped-${theme}.png` });
    // The list opens on its first row, the longest pending; the group is one of its two.
    for (let i = 0; i < 2 && !(await row.evaluate((el) => el.matches(":focus"))); i++) {
      await page.keyboard.press("ArrowDown");
    }
    await expect(row).toBeFocused();
    await page.keyboard.press("ArrowRight");
    const group = list.getByRole("group", { name });
    const own = group.getByRole("menuitem");
    await expect(own).toHaveText([/^first\s*error\d+s$/, /^second\s*error\d+s$/]);
    await expect(row).toHaveAttribute("aria-expanded", "true");
    await expectNoAxeViolations(page, [".context-menu"]);
    await page.screenshot({ path: `target/e2e/stopped-open-${theme}.png` });
    // Its agents' rows are set in, and nothing leaves the list.
    const [cell, inner, inside, outside] = [
      await row.locator(".state-icon").boundingBox(),
      await own.first().locator(".state-icon").boundingBox(),
      await own.first().boundingBox(),
      await list.boundingBox(),
    ];
    if (!cell || !inner || !inside || !outside) throw new Error("not drawn");
    expect(inner.x).toBeGreaterThan(cell.x);
    expect(inside.x + inside.width).toBeLessThanOrEqual(outside.x + outside.width);
    // ← hides them; opened again, one of them is gone to.
    await page.keyboard.press("ArrowRight");
    await expect(own.first()).toBeFocused();
    await page.keyboard.press("ArrowLeft");
    await expect(row).toBeFocused();
    await expect(group).toHaveCount(0);
    await page.keyboard.press("Enter");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    await expect(own.nth(1)).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(list).toHaveCount(0);
    await expect(page.getByRole("tablist").getByRole("tab", { name: "second" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    // It works again: the other is alone, a plain row; the alerts still say what happened.
    await page.locator(".xterm-helper-textarea:visible").focus();
    await page.keyboard.insertText("go on");
    await page.keyboard.press("Enter");
    await bell.click();
    await expect(list.locator(".inbox-pending")).toHaveCount(2);
    await expect(list.locator(".inbox-group")).toHaveCount(1);
  });
}

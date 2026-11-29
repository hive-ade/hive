import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";

// Shared review (29.17a) on the mock: the other people's counts of seen files in the diff header,
// and a comment of the user's own edited in place.

const CHECKOUT = "/home/user/projects/shop/.claude/worktrees/feat-checkout";

/** Adds a comment through the mock service, as the file view's Comment would. */
async function addComment(page: Page, file: string, body: string) {
  await page.evaluate(
    async ([worktree, path, text]) => {
      const url = "/src/transport/index.ts";
      const { transport } = await import(/* @vite-ignore */ url);
      await transport.addComment(worktree, path, 1, 1, text);
    },
    [CHECKOUT, file, body],
  );
}

for (const theme of ["one-dark", "one-light"]) {
  test(`the others' seen counts and an own comment edited in place (${theme})`, async ({
    page,
  }) => {
    await page.goto("/");
    const tree = page.getByRole("navigation", { name: "Projects" });
    await expect(tree).toBeVisible();
    // The settings have loaded by now, so the theme set here stays.
    await page.evaluate((t) => {
      document.documentElement.dataset.theme = t;
    }, theme);
    await tree.getByRole("button", { name: "feat-checkout" }).click();
    const panel = page.getByRole("complementary", { name: "Side panel" });
    const tabs = panel.getByRole("tablist", { name: "Panel" });
    await tabs.getByRole("tab", { name: "Diff" }).click();
    const files = panel.getByRole("tree", { name: "Files" });
    for (const name of ["src", "checkout"]) {
      await files
        .getByRole("treeitem")
        .filter({ has: page.getByText(name, { exact: true }) })
        .click();
    }
    await files.getByRole("treeitem", { name: /shipping\.ts/ }).click();

    // Bob saw one of the two changed files: a chip before the header's Seen box.
    const view = page.getByRole("region", { name: "src/checkout/shipping.ts" });
    const chip = view.getByRole("img", { name: "bob saw 1 of 2" });
    await expect(chip).toHaveText("B");
    await expect(chip).toHaveAttribute("title", "bob saw 1 of 2");
    await expectNoAxeViolations(page, [".seen-label"]);

    // The user's own comment: Edit, then Enter saves the new text.
    await addComment(page, "src/checkout/shipping.ts", "first take");
    await tabs.getByRole("tab", { name: "Comments" }).click();
    const item = panel.getByRole("region", { name: "Open" }).getByRole("listitem");
    await expect(item.locator(".comment-body")).toHaveText("first take");
    await expect(item.getByRole("button", { name: "Delete comment" })).toBeVisible();
    await item.getByRole("button", { name: "Edit" }).click();
    const field = item.getByRole("textbox", { name: "Edit comment" });
    await expect(field).toBeFocused();
    await expect(field).toHaveValue("first take");
    await expectNoAxeViolations(page, [".comment-edit", ".comment-actions"]);
    await field.fill("second take");
    await page.keyboard.press("Enter");
    await expect(field).toBeHidden();
    await expect(item.locator(".comment-body")).toHaveText("second take");
    // Escape leaves it as it was.
    await item.getByRole("button", { name: "Edit" }).click();
    await item.getByRole("textbox", { name: "Edit comment" }).fill("dropped");
    await page.keyboard.press("Escape");
    await expect(item.locator(".comment-body")).toHaveText("second take");
  });
}

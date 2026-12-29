import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";

// Hover (30.4a) on the fake service: after a pause over a name, the language server's Markdown in
// a tooltip; nothing while no server runs for the file.

/** Rests the pointer on the word "server" of the file's first line ("// server line 1"). */
async function restOnName(page: Page, view: Locator) {
  const line = view.locator(".cm-line").first();
  await expect(line).toHaveText("// server line 1");
  const box = await line.evaluate((el) => {
    // The line's text may be split (a diagnostic's underline, 30.4b): the node holding `at`.
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    const nodes: Text[] = [];
    for (let n = walker.nextNode(); n; n = walker.nextNode()) nodes.push(n as Text);
    const place = (at: number): [Text, number] => {
      let left = at;
      for (const node of nodes) {
        if (left <= node.length) return [node, left];
        left -= node.length;
      }
      return [nodes.at(-1) as Text, 0];
    };
    const range = document.createRange();
    range.setStart(...place(4));
    range.setEnd(...place(6));
    const r = range.getBoundingClientRect();
    return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
  });
  await page.mouse.move(box.x, box.y);
}

test("hover: the server's text after a pause over a name, none without a server", async ({
  page,
}) => {
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login" }).click();
  const panel = page.getByRole("region", { name: "Files" });
  const src = panel.getByRole("treeitem", { name: /^src\b/ });
  if ((await src.getAttribute("aria-expanded")) !== "true") await src.click();
  await panel.getByRole("treeitem", { name: "server.ts" }).click();
  const view = page.getByRole("region", { name: "src/server.ts" });
  await expect(view.locator(".cm-content")).toBeVisible();
  const tooltip = page.locator(".cm-tooltip-hover .hover-info");

  // Not allowed yet: no server, no tooltip (no text fallback).
  await restOnName(page, view);
  await page.waitForTimeout(800);
  await expect(tooltip).toHaveCount(0);

  await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
  // Ready: no state to say (the line keeps the file's diagnostics, 30.4b).
  await expect(view.locator(".code-status").getByRole("status")).toHaveText("");
  await page.mouse.move(0, 0);
  await restOnName(page, view);
  await expect(tooltip).toBeVisible();
  await expect(tooltip.locator("pre")).toContainText("function greet(name: string): string");
  await expect(tooltip.locator("strong")).toHaveText("name");
  await expectNoAxeViolations(page, [".cm-tooltip-hover"]);

  // The pointer gone, the tooltip goes.
  await page.mouse.move(0, 0);
  await expect(tooltip).toHaveCount(0);
});

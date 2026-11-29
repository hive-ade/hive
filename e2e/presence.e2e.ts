import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";

// 29.15: on alice's Hive (`?mock=guest`), her chip in the title bar, on the row of the worktree
// she is in and on the tab she has open; following her goes where she goes (a worktree, a line
// of a file, a tab) until a key or a scroll, in both themes.

// Where the axe checks look: what 29.15 added.
const AXE_PRESENCE = [".titlebar-presence", ".presence-marks"];

/** Opens alice's Hive as a Viewer in `theme`, her space shown. */
async function joined(page: Page, theme: string) {
  await page.goto("/?mock=guest");
  await expect(page.locator(".hosts-item")).toHaveText("2 hosts");
  await page.evaluate((t) => {
    document.documentElement.dataset.theme = t;
  }, theme);
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name: "Default · alice@gpu-box", exact: true }).click();
  const tree = page.getByRole("navigation", { name: "Projects" });
  await expect(tree.getByRole("button", { name: "web", exact: true })).toBeVisible();
  return tree;
}

/** Alice goes to her next place (the mock's script): no click or key here, which would stop a follow. */
async function aliceMoves(page: Page) {
  await page.evaluate(async () => {
    const url = "/src/transport/mockGuest.ts";
    const { mockPresence } = await import(/* @vite-ignore */ url);
    mockPresence.next();
  });
}

/** A line of the file shown, by its text. */
const line = (page: Page, n: number) =>
  page.locator(".code-view .cm-line").getByText(`// server line ${n}`, { exact: true });

for (const theme of ["one-dark", "one-light"]) {
  test(`following alice goes to her worktree, her file's line and her tab, until a key (${theme})`, async ({
    page,
  }) => {
    const tree = await joined(page, theme);
    const people = page.getByRole("list", { name: "People here" });
    const chip = people.getByRole("button", { name: /^Follow Alice Liddell/ });
    await expect(chip).toHaveText("AL");
    await expect(chip).toHaveAccessibleName("Follow Alice Liddell · main · src/server.ts:1 · AL");
    // Her worktree's row marks her.
    const main = tree.locator(".tree-row.worktree", { hasText: "main" });
    await expect(main.getByRole("img", { name: "Alice Liddell is here" })).toBeVisible();
    await page.screenshot({ path: `target/e2e/presence-${theme}.png` });
    await expectNoAxeViolations(page, AXE_PRESENCE);
    // Following: her file, at her line.
    await chip.click();
    const bar = page.locator(".following-bar");
    await expect(bar).toHaveText("Following Alice Liddell · Stop");
    const tab = page.getByRole("tab", { name: /server\.ts/ });
    await expect(tab).toHaveAttribute("aria-selected", "true");
    await expect(tab.getByRole("img", { name: "Alice Liddell is here" })).toBeVisible();
    await expect(line(page, 1)).toBeInViewport();
    // She scrolls down: her top line comes to the top here.
    await aliceMoves(page);
    await expect(line(page, 200)).toBeInViewport();
    await expect(line(page, 1)).not.toBeInViewport();
    // She goes to another worktree's file: here too.
    await aliceMoves(page);
    const redesign = tree.locator(".tree-row.worktree", { hasText: "redesign" });
    await expect(redesign.getByRole("button", { name: "redesign", exact: true })).toHaveAttribute(
      "aria-current",
      "true",
    );
    await expect(page.getByRole("tab", { name: /README\.md/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await expect(redesign.getByRole("img", { name: "Alice Liddell is here" })).toBeVisible();
    await expect(main.getByRole("img")).toHaveCount(0);
    // Her terminal (hers alone until 29.14): her worktree stays shown, still followed.
    await aliceMoves(page);
    await expect(chip).toHaveAccessibleName("Follow Alice Liddell · redesign · a terminal · AL");
    await expect(bar).toBeVisible();
    await page.screenshot({ path: `target/e2e/presence-following-${theme}.png` });
    await expectNoAxeViolations(page, AXE_PRESENCE);
    // A key of the user's own: the follow stops, and her next move is hers alone.
    // (A modifier alone is none.)
    await page.keyboard.press("Shift");
    await expect(bar).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(bar).toHaveCount(0);
    await aliceMoves(page);
    await expect(chip).toHaveAccessibleName("Follow Alice Liddell · main · src/server.ts:1 · AL");
    await expect(page.getByRole("tab", { name: /README\.md/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });
}

test("a scroll of the user's own, or Stop, ends a follow; the palette follows too", async ({
  page,
}) => {
  await joined(page, "one-dark");
  const chip = page.getByRole("button", { name: /^Follow Alice Liddell/ });
  await chip.click();
  const bar = page.locator(".following-bar");
  await expect(line(page, 1)).toBeInViewport();
  await page.locator(".code-view").hover();
  await page.mouse.wheel(0, 300);
  await expect(bar).toHaveCount(0);
  // The palette's "Follow…" follows her again; its Stop ends it.
  await page.keyboard.press(`${mod}+Shift+P`);
  await page.keyboard.type("Follow Alice");
  await page.keyboard.press("Enter");
  await expect(bar).toHaveText("Following Alice Liddell · Stop");
  await bar.getByRole("button", { name: "Stop" }).click();
  await expect(bar).toHaveCount(0);
});

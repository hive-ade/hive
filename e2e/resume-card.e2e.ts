import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mac } from "./host";
import { pickTheme } from "./theme";

// The resume card (36.12): over an agent's terminal after ten minutes away, never moving it.

const strip = (page: Page) => page.getByRole("region", { name: "Resume card" });
const tabs = (page: Page) =>
  page.getByRole("tablist", { name: "Open terminals and files" }).getByRole("tab");

/** Terminal 1's size: its columns and rows, and its element's box. */
const size = (page: Page) =>
  page.evaluate(async () => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const { cols, rows, element } = terminal(1);
    const { x, y, width, height } = element.getBoundingClientRect();
    return { cols, rows, x, y, width, height };
  });

/** Whether the keyboard is in a terminal. */
const inTerminal = (page: Page) =>
  page.evaluate(() => document.activeElement?.classList.contains("xterm-helper-textarea"));

async function newTerminal(page: Page) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
}

/** An agent in terminal 1 (fix-login), then another terminal shown over it. */
async function agentLeft(page: Page) {
  await page.clock.install();
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: "fix-login", exact: true }).click();
  await newTerminal(page);
  await expect(tabs(page)).toHaveCount(1);
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(tree.locator(".tree-row.agent")).toHaveCount(1);
  await newTerminal(page);
  await expect(tabs(page)).toHaveCount(2);
}

/** Leaves terminal 1 for `ms`, then shows it again. */
async function away(page: Page, ms: number) {
  await page.clock.fastForward(ms);
  await tabs(page).first().click();
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`the card shows after a while, never moves the terminal, and closes by the keyboard (${theme})`, async ({
    page,
    browserName,
  }) => {
    await agentLeft(page);
    await pickTheme(page, theme);
    // A minute away: nothing to resume.
    await away(page, 60_000);
    await expect(strip(page)).toHaveCount(0);
    const before = await size(page);
    await tabs(page).last().click();
    await away(page, 10 * 60_000);

    // One line, over the terminal, which keeps its size and the keyboard.
    await expect(strip(page)).toContainText("You asked: Keep the original URL");
    const toggle = strip(page).getByRole("button", { name: /You asked/ });
    await expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect((await strip(page).boundingBox())?.height).toBeLessThanOrEqual(34);
    expect(await size(page)).toEqual(before);
    await expect.poll(() => inTerminal(page)).toBe(true);
    await expectNoAxeViolations(page, [".resume-strip"]);

    // Unfolded by the keyboard: the whole turn, still over the same terminal.
    await toggle.focus();
    await page.keyboard.press("Enter");
    await expect(toggle).toHaveAttribute("aria-expanded", "true");
    await expect(strip(page)).toContainText("The redirect now keeps the original URL");
    await expect(strip(page)).toContainText("src/auth/session.ts");
    expect(await size(page)).toEqual(before);
    await expectNoAxeViolations(page, [".resume-strip"]);

    // A note, saved on Enter: also the agent's tooltip.
    // WebKit's Tab skips buttons on macOS, unless the user's keyboard settings say otherwise.
    const tab = mac && browserName === "webkit" ? "Alt+Tab" : "Tab";
    // Past the close button and the turn, which scrolls.
    for (let i = 0; i < 3; i++) await page.keyboard.press(tab);
    const note = page.getByRole("textbox", { name: "Note on this session" });
    await expect(note).toBeFocused();
    await page.keyboard.type("test the login");
    await page.keyboard.press("Enter");
    await expect(toggle).toContainText("Note: test the login");
    await expect(page.locator(".tree-row.agent")).toHaveAttribute(
      "title",
      /\nNote: test the login$/,
    );

    // Esc closes it and gives the terminal the keyboard back.
    await page.keyboard.press("Escape");
    await expect(strip(page)).toHaveCount(0);
    await expect.poll(() => inTerminal(page)).toBe(true);
    expect(await size(page)).toEqual(before);
  });
}

test("typing in the terminal puts the card away, and the key still gets there", async ({
  page,
}) => {
  await agentLeft(page);
  await away(page, 10 * 60_000);
  await expect(strip(page)).toBeVisible();
  await expect.poll(() => inTerminal(page)).toBe(true);
  await page.keyboard.type("zebra");
  await expect(strip(page)).toHaveCount(0);
  const printed = () =>
    page.evaluate(async () => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      const { active } = terminal(1).buffer;
      return Array.from({ length: active.length }, (_, i) =>
        active.getLine(i)?.translateToString(true),
      ).join("\n");
    });
  await expect.poll(printed).toContain("zebra");
});

test("a worktree's note is written from its menu and shown in its tooltip", async ({ page }) => {
  await page.goto("/");
  const row = page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login", exact: true });
  await row.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Note…" }).click();
  const field = page.getByRole("textbox", { name: "On the worktree fix-login" });
  await expect(field).toBeFocused();
  await page.keyboard.type("for the demo");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator(".tree-row.worktree", { hasText: "fix-login" })).toHaveAttribute(
    "title",
    /\nNote: for the demo$/,
  );
});

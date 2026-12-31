import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mac } from "./host";
import { pickTheme } from "./theme";

// 39.14: what the passes of Stage 38 proposed, in Hive's two themes and at the smallest window,
// with a very long name: nothing goes past its box and every word is AA.

const LONG = "a-very-long-branch-name-that-goes-on-and-on-until-nothing-is-left-of-the-room-it-has";

/** Sends the app `messages`, as the service would. */
const receive = (page: Page, ...messages: unknown[]) =>
  page.evaluate(async (messages) => {
    const url = "/src/connect.ts";
    const { onMessage } = await import(/* @vite-ignore */ url);
    for (const message of messages) onMessage(message);
  }, messages);

/** The text of `selector`'s elements that goes past their box or the window. */
const cut = (page: Page, selector: string) =>
  page.locator(selector).evaluateAll((all) =>
    all.flatMap((el) => {
      const { left, right, bottom } = el.getBoundingClientRect();
      const out = left < 0 || right > innerWidth + 0.5 || bottom > innerHeight + 0.5;
      return out || el.scrollWidth > el.clientWidth + 1 ? [el.textContent] : [];
    }),
  );

for (const theme of ["hive-dark", "hive-light"]) {
  test(`the approved proposals fit and are read, in ${theme} (39.14)`, async ({
    page,
    browserName,
  }) => {
    // WebKit on a Mac goes over buttons with ⌥Tab.
    const tab = mac && browserName === "webkit" ? "Alt+Tab" : "Tab";
    await page.goto("/");
    const tree = page.getByRole("navigation", { name: "Projects" });
    await tree.getByRole("button", { name: "fix-login" }).click();
    await pickTheme(page, theme);
    const look = async (shot: string, include: string[]) => {
      await expectNoAxeViolations(page, include);
      await page.screenshot({ path: `target/e2e/proposals-${shot}-${theme}.png` });
      await page.setViewportSize({ width: 640, height: 500 });
      await page.screenshot({ path: `target/e2e/proposals-${shot}-${theme}-small.png` });
    };
    const large = () => page.setViewportSize({ width: 1440, height: 900 });

    // A worktree without terminals: New chat is one Tab after New terminal, and opens `claude`.
    const none = page.locator(".empty-state-actions");
    await look("no-terminals", [".terminals"]);
    expect(await cut(page, ".empty-state-actions > button")).toEqual([]);
    await large();
    await none.getByRole("button", { name: /^New terminal/ }).focus();
    await page.keyboard.press(tab);
    await expect(none.getByRole("button", { name: "New chat" })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(tree.locator(".tree-row.agent")).toHaveCount(1);
    await page.keyboard.type("state waiting_permission");
    await page.keyboard.press("Enter");
    await expect(page.locator(".pending-count")).toHaveText("1");

    // A claude Hive cannot follow, in the next tab, until it is over.
    await page.getByRole("button", { name: "New terminal or file" }).click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    const note = page.locator(".tabs").getByText("not followed");
    await receive(page, { type: "unhooked_agent", channel: 2 });
    await expect(note).toBeVisible();
    await look("not-followed", [".terminals > .bar"]);
    await expect(note).toBeInViewport();
    await large();
    await receive(page, { type: "unhooked_agent_over", channel: 2 });
    await expect(note).toHaveCount(0);

    // The bell's two keys, under a pending agent.
    const bell = page.getByRole("button", { name: /notifications/i });
    await bell.click();
    const head = page.locator(".inbox-head");
    await expect(head).toContainText("next pending");
    await expect(head).toContainText("go back");
    await look("bell", ['[role="menu"]']);
    // A resize closes it: opened again in the small window.
    await expect(head).toHaveCount(0);
    await bell.click();
    await expect(head).toContainText("go back");
    await page.screenshot({ path: `target/e2e/proposals-bell-${theme}-small.png` });
    expect(await cut(page, ".inbox-head, .inbox-head *")).toEqual([]);
    await page.keyboard.press("Escape");
    await large();

    // The open comments' count under their icon, and a comment's buttons in the narrow panel.
    const comment = (id: number) => ({
      ...{ id, file: `src/${LONG}.ts`, from: 1, to: 1, body: LONG, code: [LONG], before: [] },
      ...{ after: [], author: LONG, ms: 0, resolved: false, outdated: false, can_edit: true },
      can_delete: true,
    });
    const path = await page.evaluate(async () => {
      const url = "/src/store.ts";
      const { panelWorktree, useHive } = await import(/* @vite-ignore */ url);
      return panelWorktree(useHive.getState()).worktree.path;
    });
    const comments = Array.from({ length: 120 }, (_, i) => comment(i + 1));
    const icon = page.getByRole("tab", { name: "Comments, 99+ open" });
    await receive(page, { type: "comments", path, comments });
    await expect(icon).toHaveText("99+");
    await look("comments-closed", [".panel-rail"]);
    expect(await cut(page, ".panel-rail [role=tab], .rail-count")).toEqual([]);
    await large();
    await icon.click();
    await expect(page.getByRole("button", { name: "Paste all open (120)" })).toBeVisible();
    await look("comments", [".panel-rail", ".comments"]);
    // The first one's: the others are further down the list.
    expect(await cut(page, ".comment-actions >> nth=0 >> button")).toEqual([]);
  });
}

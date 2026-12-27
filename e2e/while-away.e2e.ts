import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// 36.13: after a while without the focus, the bell's list has one summary of what happened.

/** Starts an agent in `worktree`'s terminal, named `title`. */
async function agentIn(page: Page, worktree: string, title: string) {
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
}

/** Goes to the agent `title` in the tree and types `line` to it. */
async function tell(page: Page, title: string, line: string) {
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByText(title, { exact: true }).click();
  await expect(page.getByRole("tablist").getByRole("tab", { name: title })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await page.keyboard.insertText(line);
  await page.keyboard.press("Enter");
}

/** The window loses the focus, or has it back: the page of a test never does by itself. */
const windowFocus = (page: Page, type: "blur" | "focus") =>
  page.evaluate((type) => window.dispatchEvent(new Event(type)), type);

/** fix-login's pull request ended, as the service says it: the mock never does. */
const pullEnded = (page: Page) =>
  page.evaluate(async () => {
    const [connect, store] = ["/src/connect.ts", "/src/store.ts"];
    const { onMessage } = await import(/* @vite-ignore */ connect);
    const { useHive } = await import(/* @vite-ignore */ store);
    const projects = Object.values(useHive.getState().projects) as {
      id: string;
      worktrees: { id: string; name: string }[];
    }[];
    for (const project of projects) {
      const worktree = project.worktrees.find((w) => w.name === "fix-login");
      if (!worktree) continue;
      const ended = { number: 12, title: "Fix the login", state: "merged" };
      onMessage({ type: "pull_ended", project: project.id, worktree: worktree.id, ...ended });
    }
  });

/** Four agents; then the window is left for 25 minutes, in which each comes to something. */
async function leave(page: Page) {
  await page.clock.install();
  await page.goto("/");
  await agentIn(page, "fix-login", "login form");
  await agentIn(page, "feat-checkout", "checkout");
  await agentIn(page, "fix-login", "schema");
  await agentIn(page, "feat-checkout", "payments");
  await windowFocus(page, "blur");
  await tell(page, "login form", "state waiting_you");
  await tell(page, "checkout", "state waiting_permission bun run migrate --all");
  await tell(page, "schema", "state error rate_limit");
  await tell(page, "payments", "state error rate_limit");
  const cell = page.locator(".tree-row.agent .state-icon");
  await expect(cell.and(page.getByLabel("error"))).toHaveCount(2);
  await pullEnded(page);
}

const list = (page: Page) => page.getByRole("menu", { name: "Notifications" });
const summary = (page: Page) => list(page).getByRole("menuitem", { name: /^While you were away/ });
const lines = (page: Page) => list(page).getByRole("group", { name: "While you were away" });

for (const theme of ["hive-dark", "hive-light"]) {
  test(`the return offers a summary in the bell's list, a line opened with the keyboard (${theme})`, async ({
    page,
  }) => {
    await leave(page);
    await pickTheme(page, theme);
    const input = page.locator(".xterm-helper-textarea:focus");
    await expect(input).toHaveCount(1);
    await page.clock.fastForward("25:00");
    await windowFocus(page, "focus");
    // Nothing opens, and the terminal keeps the focus.
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await expect(list(page)).toHaveCount(0);
    await expect(input).toHaveCount(1);
    const bell = page.locator(".pending-bell");
    await expect(bell.locator(".pending-count")).toHaveText("4");
    await bell.focus();
    await page.keyboard.press("Enter");
    const row = summary(page);
    await expect(row).toContainText("1 waiting · 2 failed · 1 finished · 1 PR ended");
    await expect(row).toHaveAttribute("aria-expanded", "false");
    await expectNoAxeViolations(page, [".inbox"]);
    await page.screenshot({ path: `target/e2e/away-${theme}.png` });
    // Three rows of pending ones are above it.
    for (let i = 0; i < 3; i++) await page.keyboard.press("ArrowDown");
    await expect(row).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await expect(lines(page).getByRole("menuitem")).toHaveText([
      /^checkout\s*waiting for permission25mbun run migrate --all$/,
      /^2 agents stopped: Work's limit\s*25m ago$/,
      /^login form finished\s*25m ago$/,
      /^#12 merged: remove fix-login\?/,
    ]);
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowRight");
    await expect(lines(page).getByRole("menuitem")).toHaveCount(6);
    await expectNoAxeViolations(page, [".inbox"]);
    await page.screenshot({ path: `target/e2e/away-open-${theme}.png` });
    // The row's cell, its time and its mark are on its first line, the counts under it.
    const middles = await Promise.all(
      ["> svg:first-child", ".label", ".inbox-meta", "> svg:last-child"].map(async (part) => {
        const box = await row.locator(part).boundingBox();
        return box ? box.y + box.height / 2 : 0;
      }),
    );
    expect(Math.max(...middles) - Math.min(...middles)).toBeLessThanOrEqual(1);
    // Each group's rows are set in from its own, and nothing leaves the list.
    const cells = [
      row.locator("svg").first(),
      lines(page).locator(".inbox-group > .state-icon"),
      lines(page).locator(".inbox-group-rows .state-icon").first(),
    ];
    const lefts = await Promise.all(cells.map(async (cell) => (await cell.boundingBox())?.x ?? 0));
    expect(lefts).toEqual([...new Set(lefts)].sort((a, b) => a - b));
    expect(await list(page).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    // The first of those that stopped is gone to.
    await page.keyboard.press("ArrowRight");
    await expect(lines(page).getByRole("menuitem", { name: /payments failed/ })).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(list(page)).toHaveCount(0);
    await expect(page.getByRole("tablist").getByRole("tab", { name: "payments" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });
}

test("a line opened with the mouse goes to its agent, the pull request's to its dialog", async ({
  page,
}) => {
  await leave(page);
  await page.clock.fastForward("10:00");
  await windowFocus(page, "focus");
  const bell = page.locator(".pending-bell");
  await bell.click();
  await summary(page).click();
  await lines(page)
    .getByRole("menuitem", { name: /checkout/ })
    .click();
  await expect(list(page)).toHaveCount(0);
  await expect(page.getByRole("tablist").getByRole("tab", { name: "checkout" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  // Answered, it waits no more: the summary is without it.
  await expect(page.locator(".xterm-helper-textarea:focus")).toHaveCount(1);
  await page.keyboard.insertText("yes");
  await page.keyboard.press("Enter");
  const agent = page.locator(".tree-row.agent").filter({ hasText: "checkout" });
  await expect(agent.locator(".state-icon")).toHaveAttribute("aria-label", "working");
  await bell.click();
  await expect(summary(page)).toContainText("2 failed · 1 finished · 1 PR ended");
  await expect(summary(page)).not.toContainText("waiting");
  await summary(page).click();
  await lines(page)
    .getByRole("menuitem", { name: /#12 merged/ })
    .click();
  await expect(page.getByRole("dialog")).toContainText("fix-login");
});

test("a short absence offers none", async ({ page }) => {
  await leave(page);
  await page.clock.fastForward("09:00");
  await windowFocus(page, "focus");
  await page.locator(".pending-bell").click();
  await expect(list(page)).toContainText("login form finished");
  await expect(summary(page)).toHaveCount(0);
});

test("in the narrowest window the summary and its lines stay whole", async ({ page }) => {
  await leave(page);
  await page.setViewportSize({ width: 640, height: 500 });
  await page.clock.fastForward("25:00");
  await windowFocus(page, "focus");
  await page.locator(".pending-bell").click();
  await summary(page).click();
  const box = await list(page).boundingBox();
  if (!box) throw new Error("not shown");
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(640);
  expect(await list(page).evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  const note = summary(page).locator(".inbox-note");
  expect(await note.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await lines(page).getByRole("menuitem").last().scrollIntoViewIfNeeded();
  await page.screenshot({ path: "target/e2e/away-narrow.png" });
});

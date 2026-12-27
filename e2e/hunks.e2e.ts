import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// 37.15: staging a file change by change from its diff.

const PATH = "src/auth/session.ts";

/**
 * Opens fix-login's `session.ts` (an import and three lines changed) as its diff, compared with
 * its branch's base, as a worktree's diffs are at first.
 */
async function openDiff(page: Page) {
  await page.goto("/");
  const projects = page.getByRole("navigation", { name: "Projects" });
  await projects.getByRole("button", { name: "fix-login" }).click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Diff" }).click();
  const files = panel.getByRole("tree", { name: "Files" });
  for (const name of ["src", "auth"]) {
    await files
      .getByRole("treeitem")
      .filter({ has: page.getByText(name, { exact: true }) })
      .click();
  }
  await files.getByRole("treeitem", { name: /session\.ts/ }).click();
  const view = page.getByRole("region", { name: PATH });
  return { view, head: view.getByRole("note").getByRole("button", { name: "Compare with HEAD" }) };
}

const IMPORT = "the change at line 2 (1 line added, 1 removed)";
const TTL = "the change at line 39 (3 lines added, 1 removed)";

for (const theme of ["hive-dark", "hive-light"]) {
  test(`diff: a change staged and unstaged alone, by keyboard (${theme})`, async ({ page }) => {
    const { view, head } = await openDiff(page);
    await pickTheme(page, theme);
    // Against another base there are none; the line over the diff has the way to them.
    await expect(view.getByRole("note")).toContainText("only against HEAD");
    await expect(view.getByRole("button", { name: /^Stage the change/ })).toHaveCount(0);
    await expectNoAxeViolations(page, [".hunk-note"]);
    await page.screenshot({ path: `target/e2e/hunks-base-${theme}.png` });
    await head.press("Enter");
    await expect(view.getByRole("note")).toHaveCount(0);
    const stage = view.getByRole("button", { name: `Stage ${TTL}` });
    await expect(stage).toBeVisible();
    await expectNoAxeViolations(page, [".hunk-actions"]);
    // Over its change's first line, taking no height: the removed line is right under its top.
    const [button, removed] = [
      await stage.boundingBox(),
      await view.locator(".cm-deletedChunk").nth(1).boundingBox(),
    ];
    expect(Math.abs((button?.y ?? 0) - (removed?.y ?? 99))).toBeLessThanOrEqual(2);
    await stage.focus();
    await page.screenshot({ path: `target/e2e/hunks-${theme}.png` });
    await page.keyboard.press("Enter");
    // The keyboard stays there, on what can be done now.
    const unstage = view.getByRole("button", { name: `Unstage ${TTL}` });
    await expect(unstage).toBeFocused();
    await expect(view.getByRole("button", { name: `Stage ${IMPORT}` })).toBeVisible();
    await expectNoAxeViolations(page, [".hunk-actions"]);
    await page.keyboard.press("Enter");
    await expect(stage).toBeFocused();

    // Each of them, then the palette's.
    await view.getByRole("button", { name: `Stage ${IMPORT}` }).click();
    await stage.click();
    await expect(view.getByRole("button", { name: /^Unstage the change/ })).toHaveCount(2);

    await page.keyboard.press(`${mod}+Shift+P`);
    const palette = page.getByRole("dialog", { name: "Command palette" });
    await palette.getByRole("combobox", { name: /Search commands/ }).fill("unstage the change");
    await page.keyboard.press("Enter");
    await expect(view.getByRole("button", { name: /^Stage the change/ })).toHaveCount(1);
  });
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`diff: a change discarded and undone, by keyboard (${theme})`, async ({ page }) => {
    const { view, head } = await openDiff(page);
    await pickTheme(page, theme);
    await head.click();
    const added = view.locator(".cm-line.cm-changedLine");
    await expect(added).toHaveCount(4);
    // The Tab key alone, from the text: each button in view, then back.
    await expect(view.getByRole("button", { name: `Stage ${IMPORT}` })).toBeVisible();
    await view.locator(".cm-content").focus();
    for (const change of [IMPORT, TTL]) {
      for (const action of ["Stage", "Discard"]) {
        await page.keyboard.press("Tab");
        await expect(view.getByRole("button", { name: `${action} ${change}` })).toBeFocused();
      }
    }
    await page.keyboard.press("Shift+Tab");
    await expect(view.getByRole("button", { name: `Stage ${TTL}` })).toBeFocused();
    await page.keyboard.press("Tab");
    const discard = view.getByRole("button", { name: `Discard ${TTL}` });
    await page.keyboard.press("Enter");
    // Off the disk, with the other change left; its Undo says what it was.
    await expect(discard).toHaveCount(0);
    await expect(added).toHaveCount(1);
    // Enter again, or held, does nothing to another change.
    await expect(view.locator(".cm-content")).toBeFocused();
    const messages = page.getByRole("status", { name: "Messages" });
    await expect(messages).toContainText(
      "Discarded a change in session.ts (3 lines added, 1 removed)",
    );
    await expectNoAxeViolations(page, [".hunk-actions", ".toasts"]);
    await page.screenshot({ path: `target/e2e/hunks-discarded-${theme}.png` });
    // A second one is undone first, then the first.
    await view.getByRole("button", { name: `Discard ${IMPORT}` }).press("Enter");
    await expect(added).toHaveCount(0);
    await expect(messages).toContainText("and 1 more");
    const undo = messages.getByRole("button", { name: "Undo" });
    await undo.press("Enter");
    await expect(added).toHaveCount(1);
    await undo.press("Enter");
    await expect(discard).toBeVisible();
    await expect(added).toHaveCount(4);
    await expect(undo).toHaveCount(0);
  });
}

test("diff: the changes' buttons in the smallest window, over long lines", async ({ page }) => {
  const { view, head } = await openDiff(page);
  await head.click();
  await page.evaluate(async () => {
    const [store, service] = ["/src/store.ts", "/src/transport/index.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { transport } = await import(/* @vite-ignore */ service);
    useHive.setState({ panelWidth: 280, sidebarWidth: 180 });
    const { worktree, path, content, version } = useHive.getState().file;
    const long = `// ${"a very long line ".repeat(40)}`;
    await transport.saveFile(worktree, path, `${long}\n${content}`, version);
    await transport.listChanges(worktree, "head");
  });
  await page.setViewportSize({ width: 640, height: 500 });
  const stage = view.getByRole("button", { name: "Stage the change at line 1 (1 line added)" });
  await expect(stage).toBeVisible();
  const inside = async () => {
    const [box, edges] = [await stage.boundingBox(), await view.boundingBox()];
    if (!box || !edges) return false;
    return box.x >= edges.x && box.x + box.width <= edges.x + edges.width;
  };
  expect(await inside()).toBe(true);
  await page.screenshot({ path: "target/e2e/hunks-narrow.png" });
  // Scrolled sideways, they stay in view.
  await view.locator(".cm-scroller").evaluate((el) => {
    el.scrollLeft = 400;
  });
  expect(await inside()).toBe(true);
  await stage.click();
  await expect(
    view.getByRole("button", { name: "Unstage the change at line 1 (1 line added)" }),
  ).toBeVisible();
});

test("diff: the notice of a discard leaves the last change's buttons in reach", async ({
  page,
}) => {
  const { view, head } = await openDiff(page);
  await head.click();
  await page.evaluate(async () => {
    const [store, service] = ["/src/store.ts", "/src/transport/index.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { transport } = await import(/* @vite-ignore */ service);
    useHive.setState({ panelWidth: 280, sidebarWidth: 180 });
    const { worktree, path, content, version } = useHive.getState().file;
    // Taller than the window, its very last line changed too.
    const lines = `${content.trimEnd()} // the end`.split("\n");
    lines.splice(20, 0, ...Array.from({ length: 40 }, (_, i) => `// new ${i}`));
    await transport.saveFile(worktree, path, lines.join("\n"), version);
    await transport.listChanges(worktree, "head");
  });
  await page.setViewportSize({ width: 640, height: 500 });
  await view.getByRole("button", { name: `Discard ${IMPORT}` }).click();
  const toast = page.getByRole("status", { name: "Messages" }).locator(".toast");
  await expect(toast).toContainText("Discarded a change");
  // Scrolled to the end.
  const last = view.getByRole("button", { name: /^Discard the change/ }).last();
  const end = () =>
    view.locator(".cm-scroller").evaluate((el) => {
      el.scrollTop = el.scrollHeight;
    });
  await expect
    .poll(async () => {
      await end();
      const [button, notice] = [await last.boundingBox(), await toast.boundingBox()];
      return button && notice && Math.round(notice.y - button.y - button.height);
    })
    .toBeGreaterThanOrEqual(0);
  await last.click();
  await expect(toast).toContainText("and 1 more");
  await page.screenshot({ path: "target/e2e/hunks-notice-narrow.png" });
});

test("diff: a change's buttons and a moved block's label on one line, in the smallest window", async ({
  page,
}) => {
  await page.goto("/?mock=moved");
  const projects = page.getByRole("navigation", { name: "Projects" });
  await projects.getByRole("button", { name: "feat-checkout" }).click();
  const panel = page.getByRole("complementary", { name: "Side panel" });
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Diff" }).click();
  for (const row of [/^src/, /^checkout/, /cart\.ts/]) {
    await panel.getByRole("treeitem", { name: row }).click();
  }
  const view = page.getByRole("region", { name: "src/checkout/cart.ts" });
  await view.getByRole("note").getByRole("button", { name: "Compare with HEAD" }).click();
  await expect(view.locator(".cm-movedLink").first()).toBeVisible();
  await expect(view.locator(".hunk-actions").first()).toBeVisible();
  await page.evaluate(async () => {
    const store = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ store);
    useHive.setState({ panelWidth: 280, sidebarWidth: 180 });
  });
  await page.setViewportSize({ width: 640, height: 500 });
  await page.screenshot({ path: "target/e2e/hunks-moved-narrow.png" });
  const boxes = (selector: string) =>
    view
      .locator(selector)
      .evaluateAll((all) =>
        all
          .map((one) => one.getBoundingClientRect())
          .map((b) => [b.top, b.bottom, b.left, b.right]),
      );
  const [bars, labels] = [await boxes(".hunk-actions"), await boxes(".cm-movedLink")];
  // Some of both start at one line, so one of them had to give way.
  const near = bars.filter(([top = 0]) =>
    labels.some(([at = 0, end = 0]) => Math.abs(top - at) <= 2 * (end - at)),
  );
  expect(near.length).toBeGreaterThan(0);
  const under = bars.filter(([top = 0, bottom = 0, left = 0, right = 0]) =>
    labels.some(
      ([t = 0, b = 0, l = 0, r = 0]) =>
        top < b - 1 && bottom > t + 1 && left < r - 1 && right > l + 1,
    ),
  );
  expect(under).toEqual([]);
});

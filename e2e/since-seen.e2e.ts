import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// 37.12: a file's diff since it was marked seen.

const PATH = "src/auth/session.ts";

/** Opens fix-login's `session.ts` as its diff, marks it seen, and has an agent add a line. */
async function changedSinceSeen(page: Page) {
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
  await expect(view.locator(".cm-content")).toBeVisible();
  const seen = view.getByRole("checkbox", { name: "Seen" });
  await seen.click();
  await expect(seen).toBeChecked();
  await expect(view.getByRole("button", { name: "Since I saw it" })).toHaveCount(0);
  await addLine(page, "// added by the agent");
  await expect(seen).not.toBeChecked();
  return { view, seen, since: view.getByRole("button", { name: "Since I saw it" }) };
}

/**
 * Writes `line` at the end of the open file, as an agent would. Once `listed`, it waits for the
 * view to show it: the list of changes comes before the file's new text, and a line added to the
 * old text would be refused, as the file changed.
 */
async function addLine(page: Page, line: string, listed = true) {
  await page.evaluate(
    async ([line, listed]) => {
      const [store, service] = ["/src/store.ts", "/src/transport/index.ts"];
      const { useHive } = await import(/* @vite-ignore */ store);
      const { transport } = await import(/* @vite-ignore */ service);
      const { file, changes } = useHive.getState();
      const { worktree, path, content, version } = file;
      await transport.saveFile(worktree, path, `${content}${line}\n`, version);
      if (listed) await transport.listChanges(worktree, changes[worktree].base);
    },
    [line, listed] as const,
  );
  if (!listed) return;
  const lines = page.getByRole("region", { name: PATH }).locator(".cm-line");
  await expect(lines.filter({ hasText: line })).toHaveCount(1);
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`diff: only what changed since a file was seen, by keyboard (${theme})`, async ({
    page,
  }) => {
    const { view, seen, since } = await changedSinceSeen(page);
    await pickTheme(page, theme);
    const said = view.locator(".file-said");
    const added = view.locator(".cm-line.cm-changedLine");
    const whole = await added.count();
    expect(whole).toBeGreaterThan(1);
    await expect(since).toHaveAttribute("aria-pressed", "false");
    await since.focus();
    await page.keyboard.press("Enter");
    await expect(since).toHaveAttribute("aria-pressed", "true");
    await expect(said).toHaveText("Compared with the file as it was when you marked it as seen.");
    await expect(added).toHaveText(["// added by the agent"]);
    await expectNoAxeViolations(page, [".file-view-bar", ".file-said"]);
    await page.screenshot({ path: `target/e2e/since-seen-${theme}.png` });
    // An agent's next edit stays in it; the same key leaves it.
    await addLine(page, "// and another");
    await expect(added).toHaveText(["// added by the agent", "// and another"]);
    await since.focus();
    await page.keyboard.press("Enter");
    await expect(said).toBeEmpty();
    await expect.poll(() => added.count()).toBeGreaterThan(whole);

    // From the palette too; marked seen again, it starts over.
    await page.keyboard.press(`${mod}+Shift+P`);
    const palette = page.getByRole("dialog", { name: "Command palette" });
    await palette.getByRole("combobox", { name: /Search commands/ }).fill("since i saw it");
    await page.keyboard.press("Enter");
    await expect(since).toHaveAttribute("aria-pressed", "true");
    await seen.focus();
    await page.keyboard.press(" ");
    await expect(seen).toBeChecked();
    await expect(since).toHaveCount(0);
    await expect(said).toBeEmpty();
    await addLine(page, "// third");
    await expect(since).toHaveAttribute("aria-pressed", "false");
    await since.click();
    await expect(added).toHaveText(["// third"]);
  });
}

test("diff: a file is marked seen only as it was shown", async ({ page }) => {
  const { view, seen, since } = await changedSinceSeen(page);
  const lines = view.locator(".cm-line");
  // The agent's edit this view has not heard of yet.
  await addLine(page, "// not shown yet", false);
  await expect(lines.filter({ hasText: "// not shown yet" })).toHaveCount(0);
  await seen.click();
  await expect(view.locator(".file-said")).toContainText("so it was not marked as seen");
  await expect(seen).not.toBeChecked();
  await expect(lines.filter({ hasText: "// not shown yet" })).toHaveCount(1);
  await expectNoAxeViolations(page, [".file-view-bar", ".file-said"]);
  await page.screenshot({ path: "target/e2e/since-seen-refused.png" });
  // With what it was seen with before, still.
  await since.click();
  await expect(view.locator(".cm-line.cm-changedLine")).toHaveText([
    "// added by the agent",
    "// not shown yet",
  ]);
  await seen.click();
  await expect(seen).toBeChecked();
  await expect(view.locator(".file-said")).toBeEmpty();
});

test("diff: since it was seen, in the smallest window", async ({ page }) => {
  const { view, since } = await changedSinceSeen(page);
  // The side panel at its narrowest, as the widths kept between runs give it.
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    useHive.setState({ panelWidth: 280, sidebarWidth: 180 });
  });
  await page.setViewportSize({ width: 640, height: 500 });
  await since.click();
  await expect(view.locator(".file-said")).toContainText("Compared with the file");
  const edges = await view.evaluate((el) => el.getBoundingClientRect());
  for (const control of [since, view.getByRole("checkbox", { name: "Seen" })]) {
    const box = await control.boundingBox();
    expect(box?.x).toBeGreaterThanOrEqual(edges.left);
    expect((box?.x ?? 0) + (box?.width ?? 0)).toBeLessThanOrEqual(edges.right);
  }
  await page.screenshot({ path: "target/e2e/since-seen-narrow.png" });
});

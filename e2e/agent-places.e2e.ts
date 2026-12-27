import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mac, mod } from "./host";
import { pickTheme } from "./theme";

// 36.16: the switcher of the agents last visited, and the nine numbered places, by keyboard from a
// terminal and from the editor, and as the sidebar shows them.

const SWITCH = `${mod}+Shift+E`;
/** The keys that go to place `n` and that put the agent shown in it, by the digit's own key. */
const GO = (n: number) => `${mac ? "Control+Meta" : "Control+Shift"}+Digit${n}`;
const PUT = (n: number) => `Control+Alt+${mac ? "Meta+" : ""}Digit${n}`;

const projects = (page: Page) => page.getByRole("navigation", { name: "Projects" });
const tab = (page: Page, name: string) =>
  page.getByRole("tablist", { name: "Open terminals and files" }).getByRole("tab", { name });
const row = (page: Page, worktree: string) =>
  projects(page).getByRole("listitem").filter({ hasText: worktree }).locator(".tree-row.agent");

/** Opens a terminal in `worktree` and starts the fake agent in it. */
async function agentIn(page: Page, worktree: string) {
  await projects(page).getByRole("button", { name: worktree, exact: true }).click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(tab(page, worktree)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.type("claude");
  await page.keyboard.press("Enter");
  await expect(row(page, worktree).last()).toHaveAttribute("data-selected", "true");
}

/** The agents visited, as the store has them, once there are `n`. */
const visited = (page: Page, n: number) =>
  expect
    .poll(() =>
      page.evaluate(async () => {
        const store = "/src/store.ts";
        const { useHive } = await import(/* @vite-ignore */ store);
        return useHive.getState().agentVisits.length;
      }),
    )
    .toBe(n);

test("from a terminal and the editor: the switcher toggles, a place is put and gone to", async ({
  page,
}) => {
  await page.goto("/");
  await agentIn(page, "fix-login");
  await visited(page, 1);
  await page.keyboard.press(PUT(1));
  await expect(page.getByRole("status", { name: "Messages" })).toContainText("is in place 1");
  await agentIn(page, "feat-checkout");
  await visited(page, 2);

  // The keys, then Enter: the previous agent, whose terminal takes the keyboard.
  const switcher = page.getByRole("dialog", { name: "Switch agent" });
  await page.keyboard.press(SWITCH);
  await expect(switcher.getByRole("option")).toHaveCount(1);
  await expect(switcher.getByRole("option")).toHaveAttribute("aria-selected", "true");
  await expect(switcher.getByRole("option")).toContainText("idle · fix-login");
  await page.keyboard.press("Enter");
  await expect(switcher).toBeHidden();
  await expect(tab(page, "fix-login")).toHaveAttribute("aria-selected", "true");
  await expect(page.locator(".terminal-pane:not([hidden]) textarea")).toBeFocused();

  // From the editor.
  const main = projects(page).getByRole("button", { name: "main", exact: true }).first();
  await main.click();
  await page
    .getByRole("region", { name: "Files" })
    .getByRole("treeitem", { name: "README.md", exact: true })
    .dblclick();
  const editor = page.getByRole("region", { name: "README.md" }).locator(".cm-content");
  await expect(editor).not.toBeEmpty();
  await editor.click();
  const before = await editor.innerText();
  await page.keyboard.press(GO(1));
  await expect(tab(page, "fix-login")).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press(`${mod}+Shift+R`);
  await expect(editor).toBeFocused();
  expect(await editor.innerText()).toBe(before);
  await page.keyboard.press(SWITCH);
  await expect(switcher).toBeVisible();
});

/** Gives the states mock's agents a tab, a name, a place and a visit each; how many they are. */
async function placed(page: Page): Promise<number> {
  await expect(projects(page).locator(".tree-row.agent").first()).toBeVisible();
  return page.evaluate(async () => {
    const [store, places, reduce] = ["/src/store.ts", "/src/agentPlaces.ts", "/src/reduce.ts"];
    const { useHive } = await import(/* @vite-ignore */ store);
    const { putInPlace } = await import(/* @vite-ignore */ places);
    const { apply } = await import(/* @vite-ignore */ reduce);
    const agents: { id: string; terminal: number; cwd: string }[] = Object.values(
      useHive.getState().agents,
    );
    // The mock's agents run in no tab: each gets one, to be gone to.
    useHive.setState({ tabs: agents.map((a) => ({ id: a.terminal, cwd: a.cwd })) });
    for (const [i, a] of agents.entries()) {
      const title = i % 2 ? "fix login" : "rewrite the whole checkout flow of the shop, again";
      apply({ type: "agent_title", channel: a.terminal, id: a.id, title });
      if (i < 9) putInPlace(a.id, i + 1);
    }
    useHive.setState({ notices: [], agentVisits: agents.map((a) => a.id) });
    return agents.length;
  });
}

test("a pointer resting where the switcher opens picks nothing; one that moves does", async ({
  page,
}) => {
  await page.goto("/?mock=states");
  await placed(page);
  const switcher = page.getByRole("dialog", { name: "Switch agent" });
  const rows = switcher.locator(".picker-row");
  await page.keyboard.press(SWITCH);
  await rows.nth(1).hover();
  await expect(rows.nth(1)).toHaveAttribute("aria-selected", "true");
  await page.keyboard.press("Escape");
  // Unmounted, not only hidden: a shortcut pressed before that is lost.
  await expect(page.locator("dialog.palette")).toHaveCount(0);
  // Opened again under the same pointer: the previous agent is picked, and stays.
  await page.keyboard.press(SWITCH);
  await expect(rows.nth(1)).toBeVisible();
  // Long enough for a browser to tell the page what came under the pointer.
  await page.waitForTimeout(500);
  await expect(rows.first()).toHaveAttribute("aria-selected", "true");
  // The arrows scroll or move the pick with the pointer still there: it is theirs.
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(rows.nth(2)).toHaveAttribute("aria-selected", "true");
  const box = await rows.nth(1).boundingBox();
  await page.mouse.move((box?.x ?? 0) + 5, (box?.y ?? 0) + 5);
  await expect(rows.nth(1)).toHaveAttribute("aria-selected", "true");
});

for (const theme of ["one-dark", "one-light"]) {
  test(`a place's number shows whole beside a long name at the least width in ${theme}`, async ({
    page,
  }) => {
    await page.goto("/?mock=states");
    await pickTheme(page, theme);
    const tree = projects(page);
    const agents = await placed(page);
    const numbers = tree.locator(".agent-place");
    await expect(numbers.first()).toBeVisible();
    const edge = page.getByRole("separator", { name: "Resize the sidebar" });
    await edge.focus();
    for (let i = 0; i < 12; i++) await edge.press("ArrowLeft");
    await expect(edge).toHaveAttribute("aria-valuenow", "200");
    // Each number whole inside its name's box, on one line with it, the row no taller.
    const rows = await numbers.evaluateAll((all) =>
      all.map((el) => {
        const digit = el.querySelector("[aria-hidden]")?.getBoundingClientRect() as DOMRect;
        const label = (el.parentElement as Element).getBoundingClientRect();
        const row = el.closest(".tree-row")?.getBoundingClientRect() as DOMRect;
        const inside = digit.left >= label.left && digit.right <= label.right;
        return { inside, wide: digit.width > 3, label: label.height, row: row.height };
      }),
    );
    expect(rows).toHaveLength(agents);
    const plain = await tree
      .locator(".tree-row.agent .label")
      .first()
      .evaluate((label) => {
        label.querySelector(".agent-place")?.setAttribute("hidden", "");
        const height = label.closest(".tree-row")?.getBoundingClientRect().height;
        label.querySelector(".agent-place")?.removeAttribute("hidden");
        return height;
      });
    for (const r of rows) {
      expect(r).toMatchObject({ inside: true, wide: true, row: plain });
    }
    await expect(tree.getByRole("button", { name: /Place 2, fix login/ })).toBeVisible();
    await expectNoAxeViolations(page, [".agent-lines"]);
    await page.screenshot({ path: `target/e2e/places-row-${theme}.png` });

    // Its menu, and the switcher: a long name gives way before the state and the worktree.
    await tree.getByRole("button", { name: /Place 2, fix login/ }).click({ button: "right" });
    const menu = page.getByRole("menu");
    await expect(menu.getByRole("menuitemcheckbox", { name: "Place 2" })).toBeChecked();
    await expectNoAxeViolations(page, [".context-menu"]);
    await page.screenshot({ path: `target/e2e/places-menu-${theme}.png` });
    await page.keyboard.press("Escape");
    await page.keyboard.press(SWITCH);
    const switcher = page.getByRole("dialog", { name: "Switch agent" });
    await expect(switcher.locator(".picker-row").first()).toBeVisible();
    const cut = await switcher
      .locator(".picker-path")
      .evaluateAll((all) => all.filter((el) => el.scrollWidth > el.clientWidth).length);
    expect(cut).toBe(0);
    await expectNoAxeViolations(page, [".palette"]);
    await page.screenshot({ path: `target/e2e/places-switcher-${theme}.png` });
  });
}

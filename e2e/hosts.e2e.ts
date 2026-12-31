import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { mod } from "./host";
import { pickTheme } from "./theme";

// 26.18: a remote host in the interface, with the mock's second host `gpu-box` (`?mock=remote`):
// the space switcher lists its spaces, a terminal of a host that is down shows "Reconnecting to
// gpu-box…" with its input blocked, and quitting asks whether its agents keep running. In both
// themes; the screenshots in target/e2e are for the human's look (the ⏸ checkpoint).

/** Opens the page in `theme`, once the settings (which set it) are in. */
async function open(page: Page, theme: string) {
  await page.goto("/?mock=remote");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await expect(tree.getByRole("button", { name: "fix-login" })).toBeVisible();
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await pickTheme(page, theme);
  return tree;
}

/** A terminal in the selected worktree, as the tab bar's "+" opens one. */
async function newTerminal(page: Page) {
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
}

/** Types `line` and Enter into the focused terminal. */
async function type(page: Page, line: string) {
  await page.keyboard.type(line);
  await page.keyboard.press("Enter");
}

/** The text of terminal `id`'s buffer, read from the page's own terminal manager. */
function screen(page: Page, id: number): Promise<string> {
  return page.evaluate(async (id) => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const buffer = terminal(id).buffer.active;
    const lines: string[] = [];
    for (let y = 0; y < buffer.length; y++) lines.push(buffer.getLine(y).translateToString(true));
    return lines.join("\n");
  }, id);
}

/** Shows the space `name` ("Default · gpu-box") from the switcher. */
async function pick(page: Page, name: string) {
  await page.getByRole("combobox", { name: "Space" }).click();
  await page.getByRole("option", { name, exact: true }).click();
}

for (const theme of ["one-dark", "one-light"]) {
  test(`the switcher lists each connected host's spaces as "Space · host" (${theme})`, async ({
    page,
  }) => {
    const tree = await open(page, theme);
    const item = page.locator(".hosts-item");
    await expect(item).toHaveAttribute("data-status", "connected");
    await expect(item).toHaveText("1 host");
    const space = tree.getByRole("combobox", { name: "Space" });
    await expect(space).toHaveText("Default");
    await space.click();
    for (const name of ["Default", "Default · gpu-box", "New space…", "Edit space…"]) {
      await expect(page.getByRole("option", { name, exact: true })).toBeVisible();
    }
    await expect(page.locator(".space-host")).toHaveText(["This Mac", "gpu-box"]);
    await page.screenshot({ path: `target/e2e/hosts-switcher-${theme}.png` });
    await page.keyboard.press("Escape");

    // The host's spaces show its own projects, never this Mac's.
    await pick(page, "Default · gpu-box");
    await expect(space).toHaveText("Default · gpu-box");
    await expect(tree.getByRole("button", { name: "models", exact: true })).toBeVisible();
    await expect(tree.getByRole("button", { name: "shop", exact: true })).toHaveCount(0);
    await page.screenshot({ path: `target/e2e/hosts-remote-space-${theme}.png` });

    // A new space is made on the host picked in its dialog.
    await pick(page, "Default");
    await space.click();
    await page.getByRole("option", { name: "New space…" }).click();
    const dialog = page.getByRole("dialog", { name: "New space" });
    const where = dialog.getByRole("listbox", { name: "Where" });
    await expect(where.getByRole("option", { name: "This Mac" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await where.getByRole("option", { name: "gpu-box" }).click();
    await expect(where.getByRole("option", { name: "gpu-box" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await dialog.getByLabel("Name", { exact: true }).fill("Training");
    await dialog.getByLabel("Name", { exact: true }).press("Enter");
    await expect(space).toHaveText("Training · gpu-box");

    // And back to this Mac's.
    await pick(page, "Default");
    await expect(tree.getByRole("button", { name: "shop", exact: true })).toBeVisible();
    await expect(tree.getByRole("button", { name: "models", exact: true })).toHaveCount(0);
  });

  test(`a down host's terminal shows "Reconnecting to <host>…" and takes no input (${theme})`, async ({
    page,
  }) => {
    await open(page, theme);
    await pick(page, "Default · gpu-box");
    await newTerminal(page);
    await type(page, "echo up");
    const shown = () => screen(page, 1);
    await expect.poll(shown).toContain("echo up");

    await type(page, "drop-link");
    const overlay = page.locator(".host-overlay").filter({ hasText: "Reconnecting to gpu-box…" });
    await expect(overlay.first()).toBeVisible();
    // The sidebar's tree and the terminal both show it; it is said once (38.16).
    await expect(
      page.getByRole("status").filter({ hasText: "Reconnecting to gpu-box…" }),
    ).toHaveCount(1);
    const item = page.locator(".hosts-item");
    await expect(item).toHaveText("1 host down");
    // Down and still reconnecting: the dot its popover row shows (34.1).
    await expect(item).toHaveAttribute("data-status", "reconnecting");
    // Its buffer stays; what is typed goes nowhere.
    await page.keyboard.type("lost");
    await page.waitForTimeout(300);
    expect(await shown()).toContain("echo up");
    expect(await shown()).not.toContain("lost");
    await page.screenshot({ path: `target/e2e/hosts-overlay-${theme}.png` });

    await item.click();
    const popover = page.getByRole("dialog", { name: "Hosts" });
    await expect(popover).toContainText("reconnecting since");
    await popover.getByRole("button", { name: "Reconnect gpu-box" }).click();
    await expect(item).toHaveAttribute("data-status", "connected");
    await expect(item).toHaveText("1 host");
    await expect(page.locator(".host-overlay")).toHaveCount(0);
  });

  test(`quitting asks whether a host's agents keep running, keep first (${theme})`, async ({
    page,
  }) => {
    const tree = await open(page, theme);
    await pick(page, "Default · gpu-box");
    await newTerminal(page);
    await type(page, "claude");
    await type(page, "state working");
    await expect(tree.getByRole("img", { name: "working" })).toHaveCount(1);

    // ⌘Q from this Mac's terminal (the mock's `quit-app`): no local agent, yet it asks.
    await pick(page, "Default");
    await tree.getByRole("button", { name: "main", exact: true }).first().click();
    await newTerminal(page);
    await type(page, "quit-app");
    const dialog = page.getByRole("dialog", { name: "Close Hive?" });
    const keep = dialog.getByRole("checkbox", { name: "Keep 1 agent running on gpu-box?" });
    await expect(keep).toBeChecked();
    await page.screenshot({ path: `target/e2e/hosts-quit-${theme}.png` });
    await keep.uncheck();
    await dialog.getByRole("button", { name: "Close Hive" }).click();
    await expect
      .poll(() => page.evaluate(() => "closed" in document.documentElement.dataset))
      .toBe(true);
  });
}

test("a remote space's status bar shows its host's Claude account, or that it has no Claude (27.11)", async ({
  page,
}) => {
  await open(page, "one-dark");
  const bar = page.getByRole("contentinfo");
  // This Mac has only its default account: no name, the ring.
  await expect(bar.locator(".space-account")).toHaveCount(0);
  await expect(bar.locator(".session-usage")).toHaveCount(1);
  // gpu-box's own default account, logged in there, with its ring.
  await pick(page, "Default · gpu-box");
  await expect(bar.locator(".space-account")).toHaveText("Default");
  await expect(bar.locator(".space-account")).toHaveAttribute(
    "title",
    "Claude account of Default on gpu-box; change it in the space's settings",
  );
  await expect(bar.locator(".session-usage")).toHaveCount(1);
  // Claude Code gone from gpu-box: the bar says so, without a ring.
  await newTerminal(page);
  await type(page, "no-claude");
  await expect(bar.getByText("No Claude on gpu-box")).toBeVisible();
  await expect(bar.locator(".session-usage")).toHaveCount(0);
  await page.screenshot({ path: "target/e2e/hosts-no-claude.png" });
  // This Mac's is its own again.
  await pick(page, "Default");
  await expect(bar.getByText("No Claude on gpu-box")).toHaveCount(0);
  await expect(bar.locator(".session-usage")).toHaveCount(1);
});

test("Settings → Hosts adds a host by its alias, shows its link, tests and removes it", async ({
  page,
}) => {
  await open(page, "one-dark");
  await page.keyboard.press(`${mod}+Comma`);
  const dialog = page.getByRole("dialog", { name: "Settings" });
  await dialog.getByRole("button", { name: "Hosts" }).click();
  await expect(dialog.getByText("connected", { exact: true })).toBeVisible();
  await expect(dialog.getByLabel("Keep remote terminals (minutes)", { exact: true })).toHaveValue(
    "1440",
  );
  // An alias the mock cannot reach stops with ssh's reason.
  await dialog.getByLabel("Host alias").fill("lab");
  await dialog.getByRole("button", { name: "Add host" }).click();
  await expect(dialog.getByText(/disconnected: ssh: Could not resolve hostname lab/)).toBeVisible();
  await expect(page.locator(".hosts-item")).toHaveText("1 of 2 hosts down");
  await page.screenshot({ path: "target/e2e/hosts-settings.png" });
  await dialog.getByRole("button", { name: "Remove lab" }).click();
  await expect(page.locator(".hosts-item")).toHaveText("1 host");
  await expect(dialog.getByRole("button", { name: "Remove gpu-box" })).toBeVisible();
});

// 31.6: a remote whose service is older, with a long name, at the menu's narrowest (the sidebar
// at its narrowest): the header keeps the name whole and a short state beside it, never over it;
// the full sentence shows once, wrapped, in the hint below, and as the header's title.
const LONG_HOST = "visus-vps-production-eu";
const SENTENCE =
  "disconnected: version 0.34.0, this app 0.35.0: restart the remote service to update it";

for (const theme of ["one-dark", "one-light"]) {
  test(`the switcher's host line stays readable for an older remote with a long name (${theme})`, async ({
    page,
  }) => {
    await open(page, theme);
    await page.evaluate(async (host) => {
      const [store, persist] = ["/src/store.ts", "/src/persist.ts"];
      const [{ useHive }, { LIMITS }] = await Promise.all([
        import(/* @vite-ignore */ store),
        import(/* @vite-ignore */ persist),
      ]);
      useHive.setState((s: { links: Record<string, unknown> }) => ({
        sidebarWidth: LIMITS.sidebar.min,
        links: {
          ...s.links,
          [host]: {
            state: "disconnected",
            reason: "version",
            kind: "version",
            version: "0.34.0",
            app_version: "0.35.0",
            terminals: 0,
          },
        },
      }));
    }, LONG_HOST);
    await page.getByRole("combobox", { name: "Space" }).click();
    const list = page.locator(".space-list");
    await expect(list).toBeVisible();
    // The menu at its narrowest: no wider than its own width.
    expect((await list.boundingBox())?.width).toBeLessThanOrEqual(280);

    const header = list.locator(".space-host", { hasText: LONG_HOST });
    const name = header.locator(".select-value");
    const state = header.locator(".space-host-state");
    await expect(name).toHaveText(LONG_HOST);
    await expect(state).toBeVisible();
    await expect(header).toHaveAttribute("title", SENTENCE);
    // The name is whole, and the state sits after it, inside the header, never over it.
    expect(await name.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    const [row, nameBox, stateBox] = await Promise.all([
      header.boundingBox(),
      name.boundingBox(),
      state.boundingBox(),
    ]);
    if (!row || !nameBox || !stateBox) throw new Error("the host line is not laid out");
    expect(nameBox.x + nameBox.width).toBeLessThanOrEqual(stateBox.x);
    expect(stateBox.x + stateBox.width).toBeLessThanOrEqual(row.x + row.width);
    // The full sentence shows once: wrapped in the hint below, whole and inside the menu.
    await expect(list.getByText(SENTENCE)).toHaveCount(1);
    const hint = list.locator(".space-hint", { hasText: SENTENCE });
    await expect(hint).toBeVisible();
    expect(await hint.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
    const [menu, hintBox] = await Promise.all([list.boundingBox(), hint.boundingBox()]);
    if (!menu || !hintBox) throw new Error("the hint is not laid out");
    expect(hintBox.height).toBeGreaterThan(22);
    expect(hintBox.x + hintBox.width).toBeLessThanOrEqual(menu.x + menu.width);
    await page.screenshot({ path: `target/e2e/hosts-switcher-older-remote-${theme}.png` });
  });
}

for (const theme of ["hive-dark", "hive-light"]) {
  test(`a lost host's names keep their contrast, its icons alone dim (${theme}, 39.14)`, async ({
    page,
  }) => {
    const tree = await open(page, theme);
    await pick(page, "Default · gpu-box");
    await newTerminal(page);
    await type(page, "drop-link");
    await expect(page.locator(".hosts-item")).toHaveText("1 host down");
    const icon = page.locator(".sidebar-tree svg").first();
    await expect(icon).toHaveCSS("opacity", "0.5");
    await expect(page.locator(".sidebar-tree")).toHaveCSS("opacity", "1");
    await expectNoAxeViolations(page, [".sidebar-tree"]);
    // The switcher's list: the host's spaces, not to be picked, still read.
    await tree.getByRole("combobox", { name: "Space" }).click();
    const space = page.getByRole("option", { name: "Default · gpu-box", exact: true });
    await expect(space).toHaveAttribute("aria-disabled", "true");
    await expect(space).toHaveCSS("opacity", "1");
    await expectNoAxeViolations(page, [".space-list"]);
  });
}

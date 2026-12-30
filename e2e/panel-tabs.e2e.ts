import { expect, type Locator, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { keyLabel, mac, mod } from "./host";
import { pickTheme } from "./theme";

const LABELS = ["Files", "Diff", "Comments", "Scripts", "References", "PRs", "Actions", "Sessions"];
const RAIL_WIDTH = 36;

const rightPanel = (page: Page) => page.getByRole("complementary", { name: "Side panel" });

async function openAt(page: Page, panelWidth: number, worktree = "fix-login") {
  await page.addInitScript(
    (w) => localStorage.setItem("hive.widths", JSON.stringify({ panelWidth: w })),
    panelWidth,
  );
  await page.goto("/");
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.getByRole("button", { name: worktree, exact: true }).first().click();
}

/**
 * How far the shown view spills sideways, in pixels: a box past the view's right edge, or a text
 * past its own box (boxes alone missed "Preview" spilling out of a 24 px button). A text inside
 * a box that clips it is shortened on purpose, not spilled.
 */
const sideways = (page: Page) =>
  rightPanel(page)
    .locator(".panel-view")
    .evaluate((view) => {
      const edge = view.getBoundingClientRect().right;
      let worst = 0;
      for (const e of view.querySelectorAll("*")) {
        const r = e.getBoundingClientRect();
        if (r.width > 0) worst = Math.max(worst, r.right - edge);
      }
      const clipped = (from: Element) => {
        for (let e: Element | null = from; e && e !== view; e = e.parentElement) {
          // Not a scroller: it holds the view's lists, and clips nothing on purpose.
          if (["hidden", "clip"].includes(getComputedStyle(e).overflowX)) return true;
        }
        return false;
      };
      const texts = document.createTreeWalker(view, NodeFilter.SHOW_TEXT);
      for (let n = texts.nextNode(); n; n = texts.nextNode()) {
        const owner = n.parentElement as Element;
        if (!n.textContent?.trim() || clipped(owner)) continue;
        const range = document.createRange();
        range.selectNodeContents(n);
        const text = range.getBoundingClientRect();
        if (text.width > 0) {
          worst = Math.max(
            worst,
            text.right - owner.getBoundingClientRect().right,
            text.right - edge,
          );
        }
      }
      return Math.round(worst);
    });

/** What each view shows once the mock's data has arrived (it answers on a later tick). */
const CONTENT: Record<string, string> = {
  Files: '[role="treeitem"]',
  Diff: '[role="treeitem"]',
  Comments: ".comments .hint",
  Scripts: ".scripts ul li",
  References: ".search-hint",
  PRs: ".pull",
  Actions: ".session.run",
  Sessions: '.sessions-count:has-text("shown")',
};

// 25.3: the rail is the same at every width, the ones that clipped the old bar (420, 440) too;
// nothing in any view reaches past the panel.
for (const panelWidth of [280, 320, 380, 400, 420, 440, 460, 520, 640]) {
  test(`right panel: the rail and every view fit at ${panelWidth} px`, async ({ page }) => {
    await openAt(page, panelWidth);
    const panel = rightPanel(page);
    const rail = panel.getByRole("tablist", { name: "Panel" });
    await expect(rail.getByRole("tab")).toHaveCount(LABELS.length);
    const box = await panel.boundingBox();
    const railBox = await rail.boundingBox();
    expect(Math.round(box?.width ?? 0)).toBe(panelWidth);
    expect(railBox?.width).toBe(RAIL_WIDTH);
    expect(Math.round((railBox?.x ?? 0) + RAIL_WIDTH)).toBe(Math.round((box?.x ?? 0) + panelWidth));
    const places: (number | undefined)[] = [];
    for (const label of LABELS) {
      const tab = rail.getByRole("tab", { name: label });
      await expect(tab).toHaveAttribute("title", label);
      await tab.click();
      await expect(tab).toHaveAttribute("aria-selected", "true");
      await expect(panel.locator(".panel-title")).toHaveText(label);
      const region = panel.getByRole("region", { name: label });
      await expect(region).toBeVisible();
      await expect(region.locator(CONTENT[label] as string).first()).toBeVisible();

      // The bar: as wide as the panel leaves it, its title and the X inside and apart.
      const bar = await panel.locator(":scope > .bar").evaluate((b) => {
        const box = b.getBoundingClientRect();
        const title = (b.querySelector(".panel-title") as HTMLElement).getBoundingClientRect();
        const close = (b.querySelector(".ghost") as HTMLElement).getBoundingClientRect();
        return {
          width: Math.round(box.width),
          unscrolled: b.scrollWidth <= b.clientWidth,
          title: title.width > 0 && title.left >= box.left && title.right <= close.left,
          close: close.width > 0 && close.right <= box.right,
        };
      });
      expect(bar, label).toEqual({
        // The panel's border and the rail's 36 px.
        width: panelWidth - 1 - RAIL_WIDTH,
        unscrolled: true,
        title: true,
        close: true,
      });

      // Every icon a 28 px square of the frame, centred in the rail (identity §5.2, 35.2).
      const place = (await tab.boundingBox()) as {
        x: number;
        y: number;
        width: number;
        height: number;
      };
      expect([place.width, place.height]).toEqual([28, 28]);
      expect(
        Math.abs(place.x + place.width / 2 - ((railBox?.x ?? 0) + RAIL_WIDTH / 2)),
      ).toBeLessThanOrEqual(1);
      places.push(place.y);
      await expect.poll(() => sideways(page), { message: label }).toBe(0);
    }
    // In their order, each below the last, with the separators between the groups.
    for (let i = 1; i < places.length; i++) {
      expect(places[i] ?? 0).toBeGreaterThan(places[i - 1] ?? 0);
    }
    await expect(rail.locator(".panel-rail-separator")).toHaveCount(2);
    // Icons stay put whichever is selected.
    await rail.getByRole("tab", { name: "Files" }).click();
    expect((await rail.getByRole("tab", { name: "Sessions" }).boundingBox())?.y).toBe(
      places[LABELS.indexOf("Sessions")],
    );
  });
}

// 26.12: the X and Ctrl+Shift+B close only the view; the terminals take its width, the rail stays
// where it is, and each icon opens its view at the panel's last width.
for (const theme of ["one-light", "one-dark"]) {
  for (const panelWidth of [280, 320, 380, 400, 420, 440, 460, 520, 640]) {
    test(`the view closes and the rail stays at ${panelWidth} px, ${theme}`, async ({ page }) => {
      await openAt(page, panelWidth);
      const panel = rightPanel(page);
      const rail = panel.getByRole("tablist", { name: "Panel" });
      const terminals = page.getByRole("region", { name: "Terminals" });
      const title = panel.locator(".panel-title");
      const handle = panel.getByRole("separator", { name: "Resize the side panel" });
      const selected = rail.locator('[aria-selected="true"]');
      await expect(rail.getByRole("tab", { name: "Files" })).toHaveAttribute(
        "aria-selected",
        "true",
      );
      await pickTheme(page, theme);
      const look = () =>
        panel.evaluate((aside) => {
          const rail = aside.querySelector(".panel-rail") as HTMLElement;
          return {
            background: getComputedStyle(aside).backgroundColor,
            border: getComputedStyle(rail).borderLeftColor,
            icon: getComputedStyle(rail.querySelector('[aria-selected="false"]') as HTMLElement)
              .color,
          };
        });
      const openLook = await look();
      const openRail = await rail.boundingBox();
      const openTerminals = await terminals.boundingBox();
      const places = async () => {
        const boxes = [];
        for (const label of LABELS) {
          boxes.push(await rail.getByRole("tab", { name: label }).boundingBox());
        }
        return boxes;
      };
      const openPlaces = await places();

      const expectClosed = async () => {
        await expect(title).toHaveCount(0);
        await expect(handle).toHaveCount(0);
        await expect(panel.locator(".panel-view")).toHaveCount(0);
        await expect(selected).toHaveCount(0);
        await expect(rail.getByRole("tab")).toHaveCount(LABELS.length);
        const box = await panel.boundingBox();
        expect(box?.width).toBe(RAIL_WIDTH);
        // The rail in its place, at its width, each icon where it was.
        expect(await rail.boundingBox()).toEqual(openRail);
        expect(await places()).toEqual(openPlaces);
        // The terminals take the view's width, up to the rail.
        const area = await terminals.boundingBox();
        expect((area?.x ?? 0) + (area?.width ?? 0)).toBe(box?.x);
        expect(Math.round(area?.width ?? 0)).toBe(
          Math.round((openTerminals?.width ?? 0) + panelWidth - RAIL_WIDTH),
        );
        // The same look as beside the open view, in this theme.
        expect(await look()).toEqual(openLook);
      };
      const expectOpen = async (label: string) => {
        await expect(title).toHaveText(label);
        await expect(handle).toBeVisible();
        await expect(rail.getByRole("tab", { name: label })).toHaveAttribute(
          "aria-selected",
          "true",
        );
        await expect(selected).toHaveCount(1);
        expect(Math.round((await panel.boundingBox())?.width ?? 0)).toBe(panelWidth);
        expect(await rail.boundingBox()).toEqual(openRail);
        expect(await terminals.boundingBox()).toEqual(openTerminals);
      };

      const close = panel.getByTitle(keyLabel("Close (Ctrl+Shift+B)"));
      // Each icon opens its own view.
      for (const label of LABELS) {
        await close.click();
        await expectClosed();
        await rail.getByRole("tab", { name: label }).click();
        await expectOpen(label);
      }
      // The selected icon of an open view does nothing.
      await rail.getByRole("tab", { name: "Sessions" }).click();
      await expectOpen("Sessions");
      // The shortcut does as the X does, and brings back the last view.
      await page.keyboard.press(`${mod}+Shift+B`);
      await expectClosed();
      await page.keyboard.press(`${mod}+Shift+B`);
      await expectOpen("Sessions");
    });
  }
}

test("the rail: one Tab stop, then ↑/↓, Home and End, on the keyboard", async ({
  page,
  browserName,
}) => {
  await openAt(page, 380);
  const panel = rightPanel(page);
  const rail = panel.getByRole("tablist", { name: "Panel" });
  await panel.getByRole("separator", { name: "Resize the side panel" }).focus();
  await page.keyboard.press("Tab");
  await expect(rail.getByRole("tab", { name: "Files" })).toBeFocused();
  // The next Tab leaves the rail. On macOS, WebKit's Tab skips a button with no tabindex by
  // default, as Safari's does, so it goes past the X to the view's first field.
  await page.keyboard.press("Tab");
  if (browserName === "webkit" && mac) {
    await expect(panel.getByLabel("Find files")).toBeFocused();
  } else {
    await expect(panel.getByTitle(keyLabel("Close (Ctrl+Shift+B)"))).toBeFocused();
  }
  await rail.getByRole("tab", { name: "Files" }).focus();
  await page.keyboard.press("ArrowDown");
  const diff = rail.getByRole("tab", { name: "Diff" });
  await expect(diff).toBeFocused();
  await expect(diff).toHaveAttribute("aria-selected", "true");
  await expect(panel.locator(".panel-title")).toHaveText("Diff");
  await page.keyboard.press("End");
  await expect(rail.getByRole("tab", { name: "Sessions" })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(rail.getByRole("tab", { name: "Files" })).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await expect(rail.getByRole("tab", { name: "Sessions" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  // With the view closed the rail keeps its Tab stop, and moving along it opens the view.
  await page.keyboard.press(`${mod}+Shift+B`);
  await expect(panel.locator(".panel-title")).toHaveCount(0);
  await expect(rail.locator('[tabindex="0"]')).toHaveAttribute("aria-label", "Sessions");
  await rail.getByRole("tab", { name: "Sessions" }).focus();
  await page.keyboard.press("Home");
  await expect(rail.getByRole("tab", { name: "Files" })).toBeFocused();
  await expect(panel.locator(".panel-title")).toHaveText("Files");
});

test("the rail follows the sidebar's badges and the palette's commands", async ({ page }) => {
  await openAt(page, 280);
  const panel = rightPanel(page);
  const rail = panel.getByRole("tablist", { name: "Panel" });
  const tree = page.getByRole("navigation", { name: "Projects" });
  await tree.locator(".tree-row.worktree", { hasText: "fix-login" }).locator(".pull-badge").click();
  await expect(rail.getByRole("tab", { name: "PRs" })).toHaveAttribute("aria-selected", "true");
  await expect(panel.locator(".panel-title")).toHaveText("PRs");

  // The palette shows a view, opening it first when it is closed.
  await panel.getByTitle(keyLabel("Close (Ctrl+Shift+B)")).click();
  await expect(panel.locator(".panel-title")).toHaveCount(0);
  await expect(rail.locator('[aria-selected="true"]')).toHaveCount(0);
  await page.keyboard.press(`${mod}+Shift+P`);
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette.getByRole("combobox", { name: /Search commands/ })).toBeFocused();
  await page.keyboard.type("Show Diff");
  await page.keyboard.press("Enter");
  await expect(rail.getByRole("tab", { name: "Diff" })).toHaveAttribute("aria-selected", "true");
  await expect(panel.locator(".panel-title")).toHaveText("Diff");
});

test("Actions' toolbar reads whole at the panel's narrowest", async ({ page }) => {
  await openAt(page, 280);
  const panel = rightPanel(page);
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Actions" }).click();
  const updated = panel.locator(".pulls-updated");
  await expect(updated).toContainText("Updated");
  // Not cut: the text's own width fits its box.
  expect(await updated.evaluate((e) => e.scrollWidth <= e.clientWidth)).toBe(true);
  const refresh = (await panel.getByTitle("Refresh").boundingBox()) as { x: number; width: number };
  const view = (await panel.locator(".panel-view").boundingBox()) as { x: number; width: number };
  expect(refresh.x + refresh.width).toBeLessThanOrEqual(view.x + view.width);
  const box = (await updated.boundingBox()) as { x: number; width: number };
  expect(box.x + box.width).toBeLessThanOrEqual(refresh.x);
});

test("a long repository name shortens in the PRs bar; 'Updated …' stays whole", async ({
  page,
}) => {
  await openAt(page, 280);
  const panel = rightPanel(page);
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "PRs" }).click();
  const bar = panel.locator(".pulls-bar");
  await expect(bar.locator(".pulls-updated")).toContainText("Updated");
  const fit = await bar.evaluate((b) => {
    const link = b.querySelector(".link") as HTMLElement;
    link.textContent = "a-long-organisation-name/a-repository-with-a-very-long-name-indeed";
    const box = b.getBoundingClientRect();
    const updated = b.querySelector(".pulls-updated") as HTMLElement;
    const range = document.createRange();
    range.selectNodeContents(updated);
    const text = range.getBoundingClientRect();
    const own = updated.getBoundingClientRect();
    const refresh = (b.querySelector(".ghost.icon") as HTMLElement).getBoundingClientRect();
    return {
      shortened: link.scrollWidth > link.clientWidth,
      nameFirst: link.getBoundingClientRect().right <= own.left,
      wholeText: text.left >= own.left && text.right <= own.right,
      beforeRefresh: own.right <= refresh.left,
      refreshInside: refresh.right <= box.right,
      unscrolled: b.scrollWidth <= b.clientWidth,
    };
  });
  expect(fit).toEqual({
    shortened: true,
    nameFirst: true,
    wholeText: true,
    beforeRefresh: true,
    refreshInside: true,
    unscrolled: true,
  });
});

// Linux WebKit's search field asks for more room than macOS' does: a longer count takes the
// field down to where every engine must give way.
test("the Sessions search field gives way at the panel's narrowest", async ({ page }) => {
  await openAt(page, 280);
  const panel = rightPanel(page);
  await panel
    .getByRole("tablist", { name: "Panel" })
    .getByRole("tab", { name: "Sessions" })
    .click();
  await expect(panel.locator(".sessions-count")).toContainText("shown");
  const fit = await panel.locator(".sessions-search").evaluate((row) => {
    (row.querySelector(".sessions-count") as HTMLElement).textContent = "12345 of 67890 shown";
    const box = row.getBoundingClientRect();
    const field = (row.querySelector(".files-search-field") as HTMLElement).getBoundingClientRect();
    const refresh = (row.querySelector(".ghost") as HTMLElement).getBoundingClientRect();
    return { field: field.width > 0, inside: refresh.right <= box.right };
  });
  expect(fit).toEqual({ field: true, inside: true });
});

test("the Scripts view's ports read whole at the panel's narrowest", async ({ page }) => {
  await openAt(page, 280);
  const panel = rightPanel(page);
  await panel.getByRole("tablist", { name: "Panel" }).getByRole("tab", { name: "Scripts" }).click();
  const row = panel.locator(".scripts-ports");
  await expect(row).toContainText("Ports");
  // Each item is on its own lines inside the row, none cut and none over another.
  const fit = await row.evaluate((r) => {
    const box = r.getBoundingClientRect();
    const items = [...r.children].map((c) => c.getBoundingClientRect());
    return {
      inside: items.every(
        (i) =>
          i.left >= box.left && i.right <= box.right && i.top >= box.top && i.bottom <= box.bottom,
      ),
      apart: items.every((a, n) =>
        items
          .slice(n + 1)
          .every((b) => a.right <= b.left || b.right <= a.left || a.bottom <= b.top),
      ),
      lines: [...r.querySelectorAll("span")].every((s) => s.getClientRects().length === 1),
      // "Preview" is as wide as its word.
      word: [...r.querySelectorAll("button")].every((b) => b.scrollWidth <= b.clientWidth),
    };
  });
  expect(fit).toEqual({ inside: true, apart: true, lines: true, word: true });
});

test("a folder project's rail has its two icons", async ({ page }) => {
  await page.addInitScript(() =>
    localStorage.setItem("hive.widths", JSON.stringify({ panelWidth: 280 })),
  );
  await page.goto("/");
  await page.getByTitle(keyLabel("Add project (Ctrl+Shift+O)")).click();
  const dialog = page.getByRole("dialog", { name: "Add project" });
  const field = dialog.getByLabel("Folder", { exact: true });
  await field.fill("/home/user/projects/notes");
  await expect(dialog.getByRole("button", { name: /^Add project/ })).toBeEnabled();
  await field.press("Enter");
  await expect(dialog).toHaveCount(0);
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "notes", exact: true })
    .click();
  const panel = rightPanel(page);
  const rail = panel.getByRole("tablist", { name: "Panel" });
  await expect(rail.getByRole("tab")).toHaveCount(2);
  await rail.getByRole("tab", { name: "Sessions" }).click();
  await expect(panel.locator(".panel-title")).toHaveText("Sessions");
  expect(await sideways(page)).toBe(0);
});

test("in a narrow window the panel fits, and its edge moves from the width shown", async ({
  page,
}) => {
  await page.setViewportSize({ width: 800, height: 700 });
  await openAt(page, 380);
  const panel = rightPanel(page);
  const handle = panel.getByRole("separator", { name: "Resize the side panel" });
  const box = async () => (await panel.boundingBox()) as { x: number; width: number };
  const before = await box();
  expect(before.width).toBeLessThan(380);
  expect(before.x + before.width).toBe(800);
  // The width it tells is in whole pixels, and a step goes from that one.
  const told = Math.round(before.width);
  await expect(handle).toHaveAttribute("aria-valuenow", String(told));
  // No room to widen it: a key or a slip of the pointer keeps the width it has with room.
  const kept = () =>
    page.evaluate(() => JSON.parse(localStorage.getItem("hive.widths") ?? "{}").panelWidth);
  await handle.focus();
  await page.keyboard.press("ArrowLeft");
  expect(await kept()).toBe(380);
  const grip = (await handle.boundingBox()) as { x: number; width: number };
  await page.mouse.move(grip.x + grip.width / 2, 400);
  await page.mouse.down();
  await page.mouse.move(grip.x + grip.width / 2 + 1, 400);
  await page.mouse.up();
  expect(await kept()).toBe(380);
  expect((await box()).width).toBe(before.width);
  await handle.focus();
  await page.keyboard.press("ArrowRight");
  await expect.poll(async () => (await box()).width).toBe(told - 16);
  await expect(handle).toHaveAttribute("aria-valuenow", String(told - 16));
});

// 38.16: the view at its least width, the sidebar gives way next, then the terminals.
test("in the smallest window the sidebar gives way too, and its edge tells the width shown", async ({
  page,
}) => {
  await page.setViewportSize({ width: 640, height: 500 });
  await openAt(page, 380);
  expect((await rightPanel(page).boundingBox())?.width).toBe(280);
  const sidebar = page.getByRole("navigation", { name: "Projects" });
  expect((await sidebar.boundingBox())?.width).toBe(200);
  const edge = page.getByRole("separator", { name: "Resize the sidebar" });
  await expect(edge).toHaveAttribute("aria-valuenow", "200");
  await edge.focus();
  await page.keyboard.press("ArrowRight");
  expect(await sideways(page)).toBe(0);
  await page.setViewportSize({ width: 1280, height: 720 });
  await expect.poll(async () => (await sidebar.boundingBox())?.width).toBe(264);
});

/** Each row of the shown tree: its file or folder, and where its name and its staging box start. */
const treeBoxes = (page: Page) =>
  rightPanel(page)
    .getByRole("treeitem")
    .evaluateAll((rows) =>
      rows.map((row) => {
        const name = row.querySelector(".name") as HTMLElement;
        const box = row.querySelector(".stage-box");
        const start = row.getBoundingClientRect().left;
        return {
          name: name.textContent as string,
          x: name.getBoundingClientRect().left - start,
          box: box && box.getBoundingClientRect().left - start,
        };
      }),
    );

// 35.2: the Diff tree's boxes are one column under the commit box's; a name's indent follows its
// depth, not whether its row has a box. The Files tree has no box, the same steps.
test("the trees indent a step per depth; the staging boxes stay in one column", async ({
  page,
}) => {
  await openAt(page, 380, "refactor-auth");
  const panel = rightPanel(page);
  const step = await page.evaluate(() =>
    Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--indent-step")),
  );
  expect(step).toBeGreaterThan(8);
  const depths: Record<string, number> = {
    ...{ assets: 0, "logo.png": 1, src: 0, auth: 1, "token.ts": 2, legacy: 1, "jwt.ts": 2 },
    ...{ middleware: 1, "auth.ts": 2, "package.json": 0 },
  };
  for (const view of ["Diff", "Files"]) {
    await panel.getByRole("tab", { name: view }).click();
    for (const folder of ["assets", "src", "auth", "legacy", "middleware"]) {
      const row = panel
        .getByRole("treeitem")
        .filter({ has: page.locator(".name", { hasText: new RegExp(`^${folder}$`) }) });
      if ((await row.getAttribute("aria-expanded")) === "false") await row.click();
    }
    const rows = (await treeBoxes(page)).filter((r) => r.name in depths);
    expect(rows.map((r) => r.name).sort()).toEqual(Object.keys(depths).sort());
    const root = rows.find((r) => r.name === "package.json") as (typeof rows)[number];
    for (const { name, x, box } of rows) {
      expect(x - root.x, `${name}'s name in ${view}`).toBeCloseTo((depths[name] ?? 0) * step, 1);
      if (view === "Files" || !name.includes(".")) expect(box).toBeNull();
      else expect(box, `${name}'s box`).toBeCloseTo(root.box as number, 1);
    }
  }
});

test("a comment's long code and a pull request's wide table are the keyboard's to scroll", async ({
  page,
}) => {
  await openAt(page, 380);
  const panel = rightPanel(page);
  await panel.getByRole("tab", { name: "Comments" }).click();
  await page.evaluate(async () => {
    const urls = ["/src/store.ts", "/src/reduce.ts"];
    const [{ useHive }, { apply }] = await Promise.all(
      urls.map((url) => import(/* @vite-ignore */ url)),
    );
    const path = Object.keys(useHive.getState().changes).find((p) => p.endsWith("fix-login"));
    const comment = (id: number, code: string) => ({
      ...{ id, file: "src/auth/session.ts", from: id, to: id, body: "why?", code: [code] },
      ...{ before: [], after: [], author: "you", ms: Date.now(), resolved: false, outdated: false },
    });
    const comments = [comment(1, `const ttl = ${"longName + ".repeat(20)}1;`), comment(2, "ok();")];
    apply({ type: "comments", path, comments });
  });
  // The key held, as a person does: WebKit scrolls while it is down.
  const scrolls = async (box: Locator) => {
    await box.focus();
    await page.keyboard.down("ArrowRight");
    await expect.poll(() => box.evaluate((e) => e.scrollLeft)).toBeGreaterThan(0);
    await page.keyboard.up("ArrowRight");
  };
  const codes = panel.locator(".comment-code");
  await expect(codes).toHaveCount(2);
  const code = panel.getByRole("group", { name: "Code of src/auth/session.ts:1" });
  // The one that fits is no stop.
  await expect(codes.nth(1)).not.toHaveAttribute("tabindex");
  await expectNoAxeViolations(page, [".right-panel"]);
  await scrolls(code);

  await panel.getByRole("tab", { name: "PRs" }).click();
  await panel.getByRole("button", { name: /Fix the login redirect/ }).click();
  await expect(panel.locator(".pull-heading")).toBeVisible();
  await page.evaluate(async () => {
    const url = "/src/store.ts";
    const { useHive } = await import(/* @vite-ignore */ url);
    const open = useHive.getState().openPull;
    const row = `|${"averylongheadcell|".repeat(9)}`;
    const body = [row, `|${"-|".repeat(9)}`, row].join("\n");
    useHive.setState({ openPull: { ...open, detail: { ...open.detail, body } } });
  });
  const table = panel.getByRole("group", { name: "Table" });
  await expect(table).toBeVisible();
  // It scrolls in its box, which ends inside the panel.
  const right = async (box: Locator) => {
    const b = (await box.boundingBox()) as { x: number; width: number };
    return b.x + b.width;
  };
  expect(await right(table)).toBeLessThanOrEqual(await right(panel.locator(".pull-body")));
  await expectNoAxeViolations(page, [".right-panel"]);
  await scrolls(table);
});

test("every view passes axe's WCAG A and AA rules", async ({ page }) => {
  await openAt(page, 380);
  const panel = rightPanel(page);
  // What a view shows once it has its data; a run's details are its tab's second look.
  const shown: [string, string][] = [
    ["Files", ".file-row"],
    ["Diff", ".file-row[data-staging]"],
    ["PRs", ".pull"],
    ["Actions", ".run"],
    ["Sessions", ".session-files-toggle"],
  ];
  for (const [view, row] of shown) {
    await panel.getByRole("tab", { name: view }).click();
    await expect(panel.locator(row).first()).toBeVisible();
    await expectNoAxeViolations(page, [".right-panel"]);
  }
  await panel.getByRole("tab", { name: "Actions" }).click();
  await panel.locator(".run .session-main").first().click();
  await expect(panel.locator(".run-job-summary")).toHaveCount(2);
  await expectNoAxeViolations(page, [".right-panel"]);
});

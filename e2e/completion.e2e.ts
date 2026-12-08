import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// Completion while typing (31.5) on the fake service: the TypeScript server's items as a word is
// typed (the human's screenshot of Zed: `cons` puts `const` first, then `console` with its
// detail), the typed characters bold, the selected item's docs below; Ctrl+Space, Enter, Esc.

/** Opens src/server.ts of fix-login, its project allowed, the cursor at its end on a new line. */
async function openServer(page: Page) {
  await page.goto("/");
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const panel = page.getByRole("region", { name: "Files" });
  const src = panel.getByRole("treeitem", { name: /^src\b/ });
  if ((await src.getAttribute("aria-expanded")) !== "true") await src.click();
  await panel.getByRole("treeitem", { name: "server.ts" }).click();
  const view = page.getByRole("region", { name: "src/server.ts" });
  await expect(view.locator(".cm-content")).toBeVisible();
  return view;
}

/** Puts the cursor on a new line at the end of the file. */
async function newLine(page: Page, view: ReturnType<Page["getByRole"]>, at: "start" | "end") {
  await view.locator(".cm-line").first().click();
  const mac = process.platform === "darwin";
  if (at === "end") {
    await page.keyboard.press(mac ? "Meta+ArrowDown" : "Control+End");
    await page.keyboard.press("Enter");
    return;
  }
  await page.keyboard.press(mac ? "Meta+ArrowUp" : "Control+Home");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ArrowUp");
}

test("no server: typing a word shows no popup, never text guesses (31.5)", async ({ page }) => {
  const view = await openServer(page);
  await newLine(page, view, "end");
  await page.keyboard.type("cons");
  await page.waitForTimeout(500);
  await expect(page.locator(".cm-tooltip-autocomplete")).toHaveCount(0);
  await page.keyboard.press("Control+Space");
  await page.waitForTimeout(300);
  await expect(page.locator(".cm-tooltip-autocomplete")).toHaveCount(0);
});

for (const theme of ["one-dark", "one-light"]) {
  test(`typing opens the server's items, its docs below; accept and Esc, in ${theme} (31.5)`, async ({
    page,
  }) => {
    const view = await openServer(page);
    await view.locator(".code-status").getByRole("button", { name: "Allow" }).click();
    await expect(view.locator(".code-status")).toHaveAttribute("data-state", "ready");
    // The settings have loaded by now, so the theme set here stays.
    await pickTheme(page, theme);
    await newLine(page, view, "start");
    await page.keyboard.type("cons");
    const popup = page.locator(".cm-tooltip-autocomplete.completion-popup");
    await expect(popup).toBeVisible();
    const options = popup.getByRole("option");
    await expect(options.first()).toHaveAttribute("aria-selected", "true");
    await expect(options.nth(0)).toHaveText("const");
    await expect(options.nth(1)).toHaveText(/^console\s*var console: Console$/);
    // Only the items `cons` matches, CodeMirror's ranking: its letters in the typed case first,
    // then in another case, then apart; equal ones in the server's order.
    await expect(options).toHaveText([
      "const",
      /^console/,
      /^consoleLog/,
      /^Console\s*interface Console$/,
      /^ConstantSourceNode\s*interface ConstantSourceNode$/,
      /^customElements/,
      /^CountQueuingStrategy/,
    ]);
    // The typed characters bold, the detail after the label, dimmer, on one line.
    const bold = options.nth(1).locator(".cm-completionMatchedText");
    await expect(bold).toHaveText("cons");
    expect(await bold.evaluate((el) => getComputedStyle(el).fontWeight)).toBe("700");
    const detail = options.nth(1).locator(".cm-completionDetail");
    const colours = await options.nth(1).evaluate((li) => {
      const label = li.querySelector(".cm-completionLabel") as HTMLElement;
      const detail = li.querySelector(".cm-completionDetail") as HTMLElement;
      return [getComputedStyle(label).color, getComputedStyle(detail).color];
    });
    expect(colours[0]).not.toBe(colours[1]);
    expect(await detail.evaluate((el) => getComputedStyle(el).fontStyle)).toBe("normal");
    const rows = await options.evaluateAll((lis) =>
      lis.map((li) => li.getBoundingClientRect().height),
    );
    expect(new Set(rows).size).toBe(1);
    // The popup is the hover's box: the panel's colour, not the editor's.
    const panel = await page.evaluate(() =>
      getComputedStyle(document.documentElement).getPropertyValue("--panel").trim(),
    );
    const background = await popup.evaluate((el) => getComputedStyle(el).backgroundColor);
    const probe = await page.evaluate((colour) => {
      const el = document.createElement("div");
      el.style.color = colour;
      document.body.append(el);
      const rgb = getComputedStyle(el).color;
      el.remove();
      return rgb;
    }, panel);
    expect(background).toBe(probe);

    // The selected item's docs, below the list. CodeMirror takes no key in the popup's first
    // 75 ms (`interactionDelay`): an arrow then moves the cursor, which closes it.
    await page.waitForTimeout(100);
    await page.keyboard.press("ArrowDown");
    await expect(options.nth(1)).toHaveAttribute("aria-selected", "true");
    const docs = popup.locator(".cm-completionInfo .completion-doc");
    await expect(docs).toContainText("The console object gives access to the debugging console.");
    await expect(docs.locator("strong")).toHaveText("console");
    const [list, info] = await Promise.all([
      popup.locator("ul").boundingBox(),
      popup.locator(".cm-completionInfo").boundingBox(),
    ]);
    expect(info && list && info.y >= list.y + list.height - 1).toBe(true);
    await expectNoAxeViolations(page, [".cm-tooltip-autocomplete"]);
    await page.screenshot({ path: `target/e2e/completion-${theme}.png` });

    // Enter takes it in place of the word.
    await page.keyboard.press("Enter");
    await expect(popup).toHaveCount(0);
    await expect(view.locator(".cm-line").first()).toHaveText("console");
    // Esc closes it, the text as typed.
    await page.keyboard.type(".lo");
    await expect(popup).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(popup).toHaveCount(0);
    await expect(view.locator(".cm-line").first()).toHaveText("console.lo");
  });
}

test("Ctrl+Space asks where nothing is typed; a dozen rows show, the rest scroll (31.5)", async ({
  page,
}) => {
  const view = await openServer(page);
  await view.locator(".code-status").getByRole("button", { name: "Allow" }).click();
  await expect(view.locator(".code-status")).toHaveAttribute("data-state", "ready");
  await newLine(page, view, "end");
  await page.keyboard.type("x = ");
  await page.waitForTimeout(300);
  const popup = page.locator(".cm-tooltip-autocomplete.completion-popup");
  await expect(popup).toHaveCount(0);
  await page.keyboard.press("Control+Space");
  await expect(popup).toBeVisible();
  const list = popup.locator("ul");
  const [height, row, scroll] = await list.evaluate((ul) => [
    ul.clientHeight,
    (ul.querySelector("li") as HTMLElement).getBoundingClientRect().height,
    ul.scrollHeight,
  ]);
  expect(Math.round(height / row)).toBe(12);
  expect(scroll).toBeGreaterThan(height);
  // An item with an import: accepting it adds the import at the file's start.
  await page.keyboard.type("formatP");
  await expect(popup.getByRole("option")).toHaveText([/^formatPrice/]);
  await expect(popup.locator(".completion-doc")).toContainText("Formats a price in cents.");
  // At the file's end the list is above the cursor, and its docs above the list.
  const [above, list2] = await Promise.all([
    popup.locator(".cm-completionInfo").boundingBox(),
    list.boundingBox(),
  ]);
  expect(above && list2 && above.y + above.height <= list2.y + 1).toBe(true);
  await page.keyboard.press("Tab");
  await expect(popup).toHaveCount(0);
  await expect(view.locator(".cm-line").last()).toHaveText("x = formatPrice");
  // The file's start, out of view until the editor goes there.
  await page.keyboard.press(process.platform === "darwin" ? "Meta+ArrowUp" : "Control+Home");
  await expect(view.locator(".cm-line").first()).toHaveText(
    'import { formatPrice } from "./price";',
  );
});

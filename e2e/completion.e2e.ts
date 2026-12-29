import { expect, type Page, test } from "@playwright/test";
import { expectNoAxeViolations } from "./axe";
import { pickTheme } from "./theme";

// Completion while typing (31.5) on the fake service: the TypeScript server's items as a word is
// typed (the human's screenshot of Zed: `cons` puts `const` first, then `console` with its
// detail), the typed characters bold, the selected item's docs beside the list; Ctrl+Space,
// Enter, Esc. The popup's layout (32.11): its docs never over the typed line. 32.18: as wide as
// its labels, each detail clipped (as Zed); no docs box that only repeats the label; the list, its
// docs and the hovers within the editor's own box.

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
  test(`typing opens the server's items, its docs beside them; accept and Esc, in ${theme} (31.5)`, async ({
    page,
  }) => {
    const view = await openServer(page);
    await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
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

    // The selected item's docs, beside the list (32.11). CodeMirror takes no key in the
    // popup's first 75 ms (`interactionDelay`): an arrow then moves the cursor, which closes it.
    await page.waitForTimeout(100);
    await page.keyboard.press("ArrowDown");
    await expect(options.nth(1)).toHaveAttribute("aria-selected", "true");
    const docs = popup.locator(".cm-completionInfo .completion-doc");
    await expect(docs).toContainText("The console object gives access to the debugging console.");
    await expect(docs.locator("strong")).toHaveText("console");
    // The list as wide as its labels leaves room in the editor on its right: the docs there.
    await expect(popup.locator(".cm-completionInfo")).toHaveClass(/(^| )right( |$)/);
    const [list, info] = await Promise.all([
      popup.locator("ul").boundingBox(),
      popup.locator(".cm-completionInfo").boundingBox(),
    ]);
    expect(info && list && info.x >= list.x + list.width).toBe(true);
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
  await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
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
  // At the file's end the list is above the cursor, and its docs beside it, their bottoms even.
  await expect(popup).toHaveClass(/(^| )cm-tooltip-above( |$)/);
  await expect(popup.locator(".cm-completionInfo")).toHaveClass(/(^| )right( |$)/);
  const [beside, list2] = await Promise.all([
    popup.locator(".cm-completionInfo").boundingBox(),
    popup.boundingBox(),
  ]);
  expect(beside && list2 && beside.x >= list2.x + list2.width).toBe(true);
  expect(
    beside && list2 && Math.abs(beside.y + beside.height - (list2.y + list2.height)),
  ).toBeLessThan(1);
  await page.keyboard.press("Tab");
  await expect(popup).toHaveCount(0);
  await expect(view.locator(".cm-line").last()).toHaveText("x = formatPrice");
  // The file's start, out of view until the editor goes there.
  await page.keyboard.press(process.platform === "darwin" ? "Meta+ArrowUp" : "Control+Home");
  await expect(view.locator(".cm-line").first()).toHaveText(
    'import { formatPrice } from "./price";',
  );
});

/**
 * Where the popup, its docs, the typed text and the editor are in the window; how wide its rows'
 * labels make them (the label, the row's padding and the detail's margin when it has one), and
 * which labels and details are clipped.
 */
async function layout(page: Page) {
  return page.evaluate(() => {
    const box = (r: DOMRect) => ({
      top: r.top,
      bottom: r.bottom,
      left: r.left,
      right: r.right,
      width: r.width,
    });
    const contents = (el: Element) => {
      const range = document.createRange();
      range.selectNodeContents(el);
      return range.getBoundingClientRect();
    };
    const popup = document.querySelector(".completion-popup") as HTMLElement;
    const info = popup.querySelector(".cm-completionInfo") as HTMLElement | null;
    const rows = [...popup.querySelectorAll("li")];
    const widest = Math.max(
      ...rows.map((li) => {
        const style = getComputedStyle(li);
        const sides = Number.parseFloat(style.paddingLeft) + Number.parseFloat(style.paddingRight);
        const label = li.querySelector(".cm-completionLabel") as HTMLElement;
        const detail = li.querySelector(".cm-completionDetail");
        const margin = detail ? Number.parseFloat(getComputedStyle(detail).marginLeft) : 0;
        return contents(label).width + sides + margin;
      }),
    );
    const clippedOf = (selector: string) =>
      [...popup.querySelectorAll<HTMLElement>(selector)]
        .filter((el) => el.scrollWidth > el.clientWidth)
        .map((el) => [el.textContent, getComputedStyle(el).textOverflow]);
    const probe = document.createElement("div");
    probe.style.color = getComputedStyle(document.documentElement).getPropertyValue("--bg");
    document.body.append(probe);
    const bg = getComputedStyle(probe).color;
    probe.remove();
    return {
      above: popup.classList.contains("cm-tooltip-above"),
      list: box(popup.getBoundingClientRect()),
      listInside: (popup.querySelector("ul") as HTMLElement).clientWidth,
      docs: info && box(info.getBoundingClientRect()),
      line: box(contents(document.querySelector(".cm-activeLine") as Element)),
      editor: box((popup.closest(".cm-editor") as HTMLElement).getBoundingClientRect()),
      widest,
      labels: clippedOf(".cm-completionLabel"),
      details: clippedOf(".cm-completionDetail"),
      frame: info && getComputedStyle(info.querySelector("pre") as HTMLElement).borderTopWidth,
      copy: info && getComputedStyle(info.querySelector(".md-code-copy") as HTMLElement).display,
      docsBackground: info && getComputedStyle(info).backgroundColor,
      bg,
    };
  });
}

// The popup's layout (32.11, the human's screenshot: the list above the line and its docs below
// it, over the line being typed; a list 560 px wide for short labels; a box in a box). A short
// label's list leaves room in the editor for its docs on its right; a long label's, the list at
// its widest, leaves none (the panel past the editor would hide them, 23.11): its docs go on the
// list's far edge, away from the line.
for (const side of ["below", "above"] as const) {
  for (const label of ["short", "long"] as const) {
    test(`the list ${side} the line, a ${label} label: its docs beside it, never over the line (32.11)`, async ({
      page,
    }) => {
      const view = await openServer(page);
      await view
        .locator(".code-status")
        .getByRole("button", { name: "Allow", exact: true })
        .click();
      await expect(view.locator(".code-status")).toHaveAttribute("data-state", "ready");
      // The file's start puts the list below the line; its end, the last line in view, above.
      await newLine(page, view, side === "below" ? "start" : "end");
      await page.keyboard.type(label === "short" ? "quickS" : "drawEvery");
      const popup = page.locator(".cm-tooltip-autocomplete.completion-popup");
      // Two rows: too tall for the room below the file's last line.
      await expect(popup.getByRole("option")).toHaveText(
        label === "short"
          ? [/^quickSort/, "quickSelect"]
          : [/^drawEveryPendingFrameOfTheWholeWindow/, "drawEveryFrame"],
      );
      const docs = popup.locator(".cm-completionInfo");
      const place = label === "short" ? "right" : side;
      await expect(docs).toHaveClass(new RegExp(`(^| )${place}( |$)`));
      const at = await layout(page);
      await page.screenshot({ path: `target/e2e/completion-layout-${side}-${label}.png` });
      if (!at.docs) throw new Error("no docs box");

      // The list on the expected side of the line, its docs on that side too.
      expect(at.above).toBe(side === "above");
      if (side === "above") expect(at.docs.bottom).toBeLessThanOrEqual(at.line.top + 0.5);
      else expect(at.docs.top).toBeGreaterThanOrEqual(at.line.bottom - 0.5);
      if (place === "right") {
        // On the list's right, their edges on the line's side even.
        expect(at.docs.left).toBeGreaterThanOrEqual(at.list.right);
        const edge = side === "above" ? at.docs.bottom - at.list.bottom : at.docs.top - at.list.top;
        expect(Math.abs(edge)).toBeLessThan(1);
      } else {
        // On the list's far edge, from its left.
        if (side === "above") expect(at.docs.bottom).toBeLessThanOrEqual(at.list.top);
        else expect(at.docs.top).toBeGreaterThanOrEqual(at.list.bottom);
        expect(Math.abs(at.docs.left - at.list.left)).toBeLessThan(1);
      }

      if (label === "short") {
        // The list as wide as its labels (at least 240 px): no label clipped, `quickSort`'s
        // long detail clipped by an ellipsis rather than widening it (32.18).
        expect(at.labels).toEqual([]);
        expect(at.details).toEqual([["function quickSort(xs: number[]): number[]", "ellipsis"]]);
        expect(Math.abs(at.listInside - Math.max(240, at.widest))).toBeLessThanOrEqual(1.5);
        expect(at.list.width).toBeLessThan(560);
        // Docs that are one code block: the code in the box itself, no frame of its own.
        await expect(docs.locator("code")).toHaveText("function quickSort(xs: number[]): number[]");
        expect(at.frame).toBe("0px");
        expect(at.docsBackground).toBe(at.bg);
        expect(at.copy).toBe("none");
        await expectNoAxeViolations(page, [".cm-tooltip-autocomplete"]);
      } else {
        // At its widest (560 px inside its border), the long label clipped by an ellipsis.
        expect(at.widest).toBeGreaterThan(560);
        expect(at.labels).toEqual([[expect.stringMatching(/^drawEveryPending/), "ellipsis"]]);
        expect(Math.round(at.list.width)).toBe(562);
        // A code block among other docs keeps its frame and its copy button.
        expect(at.frame).not.toBe("0px");
        expect(at.copy).not.toBe("none");
      }
    });
  }
}

// The screenshot's own case (32.11): `cons` typed on the last line in view, the list above it,
// `const` selected. Its docs only repeat its label as a code block: no box at all (32.18), while
// `console`'s, which say more, show on the list's right. The list as wide as its labels, not
// 560 px for `CountQueuingStrategy`'s long detail further down, in both themes.
for (const theme of ["one-dark", "one-light"]) {
  test(`the screenshot's case: no box for \`const\`'s label-only docs, a narrow list, in ${theme} (32.18)`, async ({
    page,
  }) => {
    const view = await openServer(page);
    await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
    await expect(view.locator(".code-status")).toHaveAttribute("data-state", "ready");
    await pickTheme(page, theme);
    await newLine(page, view, "end");
    await page.keyboard.type("cons");
    const popup = page.locator(".cm-tooltip-autocomplete.completion-popup");
    const options = popup.getByRole("option");
    await expect(options.first()).toHaveText("const");
    await expect(options.first()).toHaveAttribute("aria-selected", "true");
    const docs = popup.locator(".cm-completionInfo");
    // `console`'s docs come, then `const` again: its docs, answered, show no box.
    await page.waitForTimeout(100);
    await page.keyboard.press("ArrowDown");
    await expect(docs).toContainText("The console object gives access to the debugging console.");
    await expect(docs).toHaveClass(/(^| )right( |$)/);
    await page.keyboard.press("ArrowUp");
    await expect(options.first()).toHaveAttribute("aria-selected", "true");
    await expect(docs).toHaveCount(0);
    const at = await layout(page);
    await page.screenshot({ path: `target/e2e/completion-screenshot-case-${theme}.png` });
    expect(at.above).toBe(true);
    expect(at.docs).toBeNull();
    expect(at.labels).toEqual([]);
    expect(at.details).toContainEqual([
      expect.stringMatching(/^var CountQueuingStrategy/),
      "ellipsis",
    ]);
    expect(Math.abs(at.listInside - Math.max(240, at.widest))).toBeLessThanOrEqual(1.5);
    expect(at.list.width).toBeLessThan(400);
    await expectNoAxeViolations(page, [".cm-tooltip-autocomplete"]);
  });
}

// Near the editor's right edge (32.18): the list, its docs and a hover move left to stay inside
// the editor's own box (CodeMirror's `tooltipSpace`), never under the panel beside it.
for (const theme of ["one-dark", "one-light"]) {
  test(`near the editor's right edge the list, its docs and a hover stay in the editor, in ${theme} (32.18)`, async ({
    page,
  }) => {
    const view = await openServer(page);
    await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
    await expect(view.locator(".code-status")).toHaveAttribute("data-state", "ready");
    await pickTheme(page, theme);
    await newLine(page, view, "start");
    // Spaces up to a dozen characters short of the editor's right edge, which a panel follows.
    const room = await view.evaluate((el) => {
      const editor = (el.querySelector(".cm-editor") as HTMLElement).getBoundingClientRect();
      const content = (el.querySelector(".cm-content") as HTMLElement).getBoundingClientRect();
      // A line with text (the new one is empty): its width a character.
      const lines = [...el.querySelectorAll<HTMLElement>(".cm-line")];
      const probe = lines.find((l) => (l.textContent ?? "").length > 0) as HTMLElement;
      const range = document.createRange();
      range.selectNodeContents(probe);
      const width = range.getBoundingClientRect().width / (probe.textContent ?? "").length;
      return {
        spaces: Math.floor((editor.right - content.left) / width) - 12,
        right: editor.right,
        window: window.innerWidth,
      };
    });
    expect(room.right).toBeLessThan(room.window - 100);
    await page.keyboard.insertText(" ".repeat(room.spaces));
    await page.keyboard.type("quickS");
    const popup = page.locator(".cm-tooltip-autocomplete.completion-popup");
    await expect(popup.getByRole("option")).toHaveCount(2);
    const docs = popup.locator(".cm-completionInfo");
    await expect(docs.locator("code")).toHaveText("function quickSort(xs: number[]): number[]");
    // Once CodeMirror has placed them (a measure after the docs came): each within the editor.
    const outside = async () => {
      const at = await layout(page);
      return [at.list, at.docs].filter(
        (shown) =>
          !shown || shown.left < at.editor.left - 0.5 || shown.right > at.editor.right + 0.5,
      ).length;
    };
    await expect.poll(outside).toBe(0);
    await page.screenshot({ path: `target/e2e/completion-right-edge-${theme}.png` });
    await expectNoAxeViolations(page, [".cm-tooltip-autocomplete"]);
    await page.keyboard.press("Escape");
    await expect(popup).toHaveCount(0);

    // A hover over the word typed there.
    const word = await view.locator(".cm-activeLine").evaluate((line) => {
      const range = document.createRange();
      range.selectNodeContents(line);
      const r = range.getBoundingClientRect();
      return { x: r.right - 10, y: r.top + r.height / 2 };
    });
    await page.mouse.move(word.x, word.y);
    const hover = page.locator(".cm-tooltip-hover");
    await expect(hover.locator(".hover-info")).toBeVisible();
    // CodeMirror adds a tooltip at left 0 and top -10000px (shown to Playwright, off the
    // screen), then places it in its next measure: within the editor once placed.
    const misplaced = async () => {
      const [shown, editor] = await Promise.all([
        hover.boundingBox(),
        view.locator(".cm-editor").boundingBox(),
      ]);
      if (!shown || !editor) return "no hover";
      if (shown.x < editor.x - 0.5) return `left ${shown.x} < ${editor.x}`;
      if (shown.x + shown.width > editor.x + editor.width + 0.5) {
        return `right ${shown.x + shown.width} > ${editor.x + editor.width}`;
      }
      return null;
    };
    await expect.poll(misplaced).toBeNull();
    await expectNoAxeViolations(page, [".cm-tooltip-hover"]);
  });
}

// A short window (32.11): below the list there is less than one line of code for the docs. A
// short label's go on its right, where the editor still has room; a long label's have no place
// and show nowhere, never as an empty frame.
for (const label of ["short", "long"] as const) {
  test(`a short window, a ${label} label: the docs ${label === "short" ? "on the right" : "hidden"} (32.11)`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 250 });
    const view = await openServer(page);
    await view.locator(".code-status").getByRole("button", { name: "Allow", exact: true }).click();
    await expect(view.locator(".code-status")).toHaveAttribute("data-state", "ready");
    await newLine(page, view, "start");
    await page.keyboard.type(label === "short" ? "quickS" : "drawEvery");
    const popup = page.locator(".cm-tooltip-autocomplete.completion-popup");
    await expect(popup.getByRole("option")).toHaveCount(2);
    await expect(popup).toHaveClass(/(^| )cm-tooltip-below( |$)/);
    const docs = popup.locator(".cm-completionInfo");
    await expect(docs).toHaveClass(
      new RegExp(`(^| )${label === "short" ? "right" : "hidden"}( |$)`),
    );
    await page.screenshot({ path: `target/e2e/completion-short-window-${label}.png` });
    const box = await docs.boundingBox();
    const list = await popup.boundingBox();
    if (label === "short") expect(box && list && box.x >= list.x + list.width).toBe(true);
    else expect(box && box.y + box.height < 0).toBe(true);
  });
}

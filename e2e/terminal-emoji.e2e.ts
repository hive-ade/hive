import { expect, type Page, test } from "@playwright/test";
import { fontsIn } from "./ready";
import { pickTheme } from "./theme";

// 36.8: an emoji in a terminal or the editor is Twemoji's, flat and in colour, and everything
// that is not one keeps the glyph it had (docs/review/design/terminal-emoji.md).

/** A terminal opened in fix-login, without its cursor. */
async function openTerminal(page: Page) {
  await page.goto("/");
  await fontsIn(page);
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  await page.getByTitle("New terminal or file").click();
  await page.getByRole("menuitem", { name: "Terminal" }).click();
  await expect(page.locator(".terminal-pane:visible canvas").first()).toBeAttached();
}

for (const theme of ["one-dark", "one-light"]) {
  test(`emoji in a terminal (${theme})`, async ({ page }) => {
    await openTerminal(page);
    await pickTheme(page, theme);
    await page.evaluate(async () => {
      const url = "/src/terminals.ts";
      const { terminal } = await import(/* @vite-ignore */ url);
      // The faces, so that no glyph is drawn before them; then the atlas is filled anew.
      for (const face of ['13px "Hive Mono"', 'bold 13px "Hive Mono"', '13px "Twemoji"'])
        await document.fonts.load(face, "a🦀");
      const term = terminal(1);
      term.clearTextureAtlas();
      const lines = [
        "🦀 cargo  🥟 bun  🚀 deploy  🎉 done",
        "✅ pass   ❌ fail  🟢 up  🔴 down",
        "\x1b[1m✅ bold   ❌ bold\x1b[0m  👍 👎  🔥 ⭐",
        "0123456789 #* => != ===",
      ];
      await new Promise<void>((done) =>
        term.write(`\x1b[2J\x1b[H\x1b[?25l${lines.join("\r\n")}`, done),
      );
      await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
    });
    const screen = await page.locator(".terminal-pane:visible .xterm-screen").boundingBox();
    if (!screen) throw new Error("no terminal on screen");
    await expect(page).toHaveScreenshot(`terminal-emoji-${theme}.png`, {
      clip: { x: screen.x, y: screen.y, width: 320, height: 80 },
    });
  });
}

test("Twemoji takes the emoji from the system's font, and nothing else", async ({
  page,
  browserName,
}) => {
  await openTerminal(page);
  // Each character drawn with the terminal's family (then the editor's) and with the one before
  // Twemoji: the ones whose pixels differ are Twemoji's.
  const changed = await page.evaluate(async () => {
    const url = "/src/terminals.ts";
    const { terminal } = await import(/* @vite-ignore */ url);
    const code = getComputedStyle(document.documentElement).getPropertyValue("--font-code");
    const context = Object.assign(document.createElement("canvas"), {
      width: 60,
      height: 40,
    }).getContext("2d", { willReadFrequently: true });
    if (!context) throw new Error("no 2d context");
    const pixels = (family: string, text: string) => {
      context.clearRect(0, 0, 60, 40);
      context.font = `24px ${family}`;
      context.fillText(text, 4, 28);
      return context.getImageData(0, 0, 60, 40).data.join();
    };
    const texts = [
      ..."🦀🥟✅❌🟢🔴🚀⭐🖥",
      ..."09#*a✓✔✗⚠❯❤★●▶ℹ─█⚡\ue7a8\uf09b🇧",
      ...["⚠️", "❤️", "=>"],
    ];
    const found: string[] = [];
    for (const family of [terminal(1).options.fontFamily as string, code]) {
      const before = family.replace(/"Twemoji[^"]*",\s*/, "");
      if (before === family) throw new Error(`no Twemoji in ${family}`);
      for (const face of ["Hive Mono", "Symbols Nerd Font", "Twemoji", "Twemoji Text"])
        await document.fonts.load(`24px "${face}"`, "a🦀");
      found.push(texts.filter((text) => pixels(family, text) !== pixels(before, text)).join(""));
    }
    return found;
  });
  // ⚠️ and ❤️ (a sign and U+FE0F) keep the system's picture, but on WebKit's Linux port: it looks
  // for the font of such a pair with a 🐈 in the sign's place, so it finds Twemoji whatever the
  // range says (WebKit's `fontForCombiningCharacterSequence`; its ENABLE_EMOJI_POLICY_FONT_MATCHING
  // is off on Apple's platforms, WKWebView's included). A sign alone stays as it was there too.
  const pairs = browserName === "webkit" && process.platform === "linux" ? "⚠️❤️" : "";
  expect(changed).toEqual([`🦀🥟✅❌🟢🔴🚀⭐🖥${pairs}`, `🦀🥟✅❌🟢🔴🚀⭐🖥${pairs}`]);
});

test("in the editor a sequence of emoji is one picture, as with the system's font", async ({
  page,
  browserName,
}) => {
  await page.goto("/");
  await fontsIn(page);
  await page
    .getByRole("navigation", { name: "Projects" })
    .getByRole("button", { name: "fix-login" })
    .click();
  const files = page.getByRole("region", { name: "Files" });
  for (const name of ["src", "auth"]) {
    await files
      .getByRole("treeitem")
      .filter({ has: page.getByText(name, { exact: true }) })
      .click();
  }
  await files.getByRole("treeitem", { name: /session\.ts/ }).click();
  const content = page
    .getByRole("region", { name: "src/auth/session.ts" })
    .locator(".cm-content[contenteditable=true]");
  await expect(content).toContainText("REMEMBER_ME_TTL");
  // Sequences Twemoji joins, ones it does not have (🤷‍♀ without U+FE0F, 🏃‍➡️), a tone, and a
  // picture followed by U+FE0F, which the font as released leaves a blank after on WebKit.
  const sequences = ["🤷‍♀️", "🤦‍♂️", "👩‍⚕️", "👨‍✈️", "❤️‍🔥", "👩‍💻", "🤷‍♀", "🏃‍➡️", "👍🏽", "🛠️", "⭐️"];
  await content.click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.insertText(["🦀", ...sequences].join("\n"));
  await expect(content.locator(".cm-line")).toHaveCount(sequences.length + 1);

  /** Each line's width, with the editor's family or the one before Twemoji. */
  const widths = (twemoji: boolean) =>
    content.evaluate(async (content, twemoji) => {
      const root = document.documentElement;
      root.style.removeProperty("--font-code");
      const family = getComputedStyle(root).getPropertyValue("--font-code");
      const before = family.replace(/"Twemoji Text",\s*/, "");
      if (before === family) throw new Error(`no Twemoji Text in ${family}`);
      if (!twemoji) root.style.setProperty("--font-code", before);
      await document.fonts.load('12px "Twemoji Text"', "🦀");
      await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
      return [...content.querySelectorAll(".cm-line")].map((line) => {
        const range = document.createRange();
        range.selectNodeContents(line);
        return range.getBoundingClientRect().width;
      });
    }, twemoji);
  const before = await widths(false);
  const now = await widths(true);
  // One pixel for a font's own width; a second picture, or a blank, takes a whole emoji's.
  const wider = sequences.filter((_, i) => (now[i + 1] ?? 99) > (before[i + 1] ?? 0) + 1);
  // ❤️‍🔥 begins outside the range, so it is the system's, but on WebKit's Linux port: the 🐈 rule above
  // gives it Twemoji, and that port hands HarfBuzz ❤ for the pair ❤ U+FE0F (`SkiaHarfBuzzFont::glyph`),
  // while Twemoji's sequence is spelled with U+FE0F, so ❤ and 🔥 stay two pictures. Neither is
  // WKWebView's code.
  const split = browserName === "webkit" && process.platform === "linux" ? ["❤️‍🔥"] : [];
  expect(wider).toEqual(split);
  expect(now[0]).toBeGreaterThan(0);
});

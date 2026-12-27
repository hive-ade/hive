import { expect, type Page, test } from "@playwright/test";
import { pickTheme } from "./theme";

// 36.8: an emoji in a terminal or the editor is Twemoji's, flat and in colour, and everything
// that is not one keeps the glyph it had (docs/review/design/terminal-emoji.md).

/** A terminal opened in fix-login, without its cursor. */
async function openTerminal(page: Page) {
  await page.goto("/");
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

test("Twemoji takes the emoji from the system's font, and nothing else", async ({ page }) => {
  await openTerminal(page);
  // Each character drawn with the theme's family and with the one before Twemoji: the ones whose
  // pixels differ are Twemoji's.
  const changed = await page.evaluate(async () => {
    const family = getComputedStyle(document.documentElement).getPropertyValue("--font-code");
    const before = family.replace(/"Twemoji",\s*/, "");
    if (before === family) throw new Error(`no Twemoji in ${family}`);
    for (const face of ["Hive Mono", "Symbols Nerd Font", "Twemoji"])
      await document.fonts.load(`24px "${face}"`, "a🦀");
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
    return texts.filter((text) => pixels(family, text) !== pixels(before, text)).join("");
  });
  expect(changed).toBe("🦀🥟✅❌🟢🔴🚀⭐🖥");
});

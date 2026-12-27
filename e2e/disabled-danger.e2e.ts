import { expect, test } from "@playwright/test";
import { pickTheme, THEMES } from "./theme";

// WCAG contrast ratio of two `rgb(r, g, b)` colours.
const contrast = (a: string, b: string) => {
  const luminance = (rgb: string) => {
    const [r, g, bl] = (rgb.match(/\d+/g) ?? []).slice(0, 3).map((v) => {
      const c = Number(v) / 255;
      return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  };
  const [lo, hi] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (hi + 0.05) / (lo + 0.05);
};

/** `text` with its opacity, over an opaque `under`: the colour that is seen. */
const over = (text: string, under: string) => {
  const [r = 0, g = 0, b = 0, a = 1] = (text.match(/[\d.]+/g) ?? []).map(Number);
  // `color(srgb 0.6 0.6 0.6 / 0.75)`, as a mixed colour is given, or `rgb(…)`.
  const unit = text.startsWith("color(") ? 255 : 1;
  const base = (under.match(/[\d.]+/g) ?? []).map(Number);
  return `rgb(${[r, g, b].map((v, i) => Math.round(v * unit * a + (base[i] ?? 0) * (1 - a))).join(", ")})`;
};

// A dialog's action in every built-in theme (16.1; its form is 36.1's). Off, it is an outline on
// the dialog's foot, its words a quarter fainter than `--text-3`. One that deletes is drawn as
// any other, never red: its words and the focus on Cancel say what it does.
for (const theme of ["one-dark", "one-light", "hive-dark", "hive-light"]) {
  test(`a dialog's action that cannot run is readable, and does not light up, in ${theme}`, async ({
    page,
  }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    const tree = page.getByRole("navigation", { name: "Projects" });
    // api has no merged worktree, so there is nothing to remove.
    await tree.getByRole("button", { name: "api", exact: true }).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Remove merged worktrees…" }).click();
    const dialog = page.getByRole("dialog", { name: "Remove merged worktrees" });
    const remove = dialog.getByRole("button", { name: "Remove (0)" });
    await expect(remove).toBeDisabled();

    const colours = () =>
      remove.evaluate((el) => {
        const s = getComputedStyle(el);
        return { background: s.backgroundColor, color: s.color };
      });

    const still = await colours();
    // No fill of its own: what is seen is on the foot.
    expect(still.background).toBe("rgba(0, 0, 0, 0)");
    const foot = await dialog
      .locator("footer")
      .evaluate((el) => getComputedStyle(el).backgroundColor);
    expect(foot).toMatch(/^rgb\(/);
    // The built-in's own colour (the service's, `mockThemes.json`), not the page's.
    const faint = await page.evaluate((hex) => {
      const probe = document.createElement("span");
      probe.style.color = `color-mix(in srgb, ${hex} 75%, transparent)`;
      document.body.append(probe);
      const { color } = getComputedStyle(probe);
      probe.remove();
      return color;
    }, THEMES[theme]?.vars["--text-3"] ?? "");
    expect(still.color).toBe(faint);
    expect(contrast(foot, over(still.color, foot))).toBeGreaterThan(2.5);

    // Hovering changes nothing.
    await remove.hover();
    expect(await colours()).toEqual(still);
  });

  test(`an action that deletes is the dialog's own button, readable, in ${theme}`, async ({
    page,
  }) => {
    await page.goto("/");
    await pickTheme(page, theme);
    const tree = page.getByRole("navigation", { name: "Projects" });
    const look = (name: string, button: RegExp) =>
      page
        .getByRole("dialog", { name })
        .getByRole("button", { name: button })
        .evaluate((el) => {
          const { backgroundColor, color, borderColor } = getComputedStyle(el);
          return { backgroundColor, color, borderColor };
        });
    const foot = () =>
      page
        .getByRole("dialog")
        .locator("footer")
        .evaluate((el) => getComputedStyle(el).backgroundColor);
    await tree.getByRole("button", { name: "fix-login", exact: true }).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Delete…" }).click();
    await page.mouse.move(0, 0);
    const deleting = await look("Delete worktree", /^Delete/);
    // Its fill, over the foot it is on.
    const under = over(deleting.backgroundColor, await foot());
    expect(contrast(under, deleting.color)).toBeGreaterThanOrEqual(4.5);
    await page.keyboard.press("Escape");
    await tree.getByRole("button", { name: "fix-login", exact: true }).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Rename…" }).click();
    const dialog = page.getByRole("dialog", { name: "Rename worktree" });
    await dialog.getByRole("textbox").fill("fix-login-2");
    await expect(dialog.getByRole("button", { name: /^Rename/ })).toBeEnabled();
    expect(await look("Rename worktree", /^Rename/)).toEqual(deleting);
  });
}

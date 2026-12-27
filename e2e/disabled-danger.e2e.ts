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

// 16.1: a disabled `primary danger` button looks like a disabled `.primary`, in every built-in
// theme. Since 36.1 it is an outline on the dialog's foot, its words a quarter fainter than
// `--text-3`, never red.
for (const theme of ["one-dark", "one-light", "hive-dark", "hive-light"]) {
  test(`a disabled danger button is readable in ${theme} (16.1)`, async ({ page }) => {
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
}

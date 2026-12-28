import { spawnSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { test as base, expect, type Locator, type Page } from "@playwright/test";
import fixture from "../../src/transport/mockThemes.json" with { type: "json" };
import { pickTheme } from "../theme";

// The design inventory (33.1): each state of the app reached on the mock transport and kept as a
// picture in both themes, under `docs/review/design/inventory/<area>/<state>-<dark|light>.webp`:
// lossless WebP, a quarter of the browser's PNG with the same pixels (the repository keeps them),
// written by the host's `cwebp` (libwebp; `brew install webp`).

/**
 * The two themes every state is kept in, and the suffix of its pictures: One Dark and One Light,
 * or Hive Dark and Hive Light with `INVENTORY_THEMES=hive` (the identity's pair, 33.20).
 */
const PAIRS = {
  one: [
    { id: "one-dark", suffix: "dark" },
    { id: "one-light", suffix: "light" },
  ],
  hive: [
    { id: "hive-dark", suffix: "dark" },
    { id: "hive-light", suffix: "light" },
  ],
} as const;
export const THEMES = PAIRS[process.env.INVENTORY_THEMES === "hive" ? "hive" : "one"];
type Theme = (typeof THEMES)[number];

const OUT = resolve(process.env.INVENTORY_OUT ?? "docs/review/design/inventory");

/** What a picture shows: the whole window, or one element with `pad` pixels around it. */
type Target = Locator | null;
/** Keeps the picture `<area>/<name>-<theme>.webp` of `target` (the whole window when left out). */
export type Shot = (name: string, target?: Target, pad?: number) => Promise<void>;

/** The pair's light theme as the last run's look, for a page whose service never sends a theme. */
const LIGHT_LOOK = JSON.stringify({ appearance: "light", vars: fixture.light[THEMES[1].id].vars });

/**
 * Opens `url` in `theme`: once the service's projects are in, as the Theme select picks it; a
 * page with no service (`connected` false: `?mock=disconnected`, `mismatch`, `choose`) starts
 * in the look the last run kept instead.
 */
export async function open(page: Page, url: string, theme: Theme, connected = true) {
  if (theme.suffix === "light")
    await page.addInitScript((look) => localStorage.setItem("hive.theme.vars", look), LIGHT_LOOK);
  await page.goto(url);
  if (!connected) return;
  await expect(page.locator(".statusbar")).toContainText("connected");
  await pickTheme(page, theme.id);
}

async function clip(page: Page, target: Locator, pad: number) {
  const box = await target.boundingBox();
  if (!box) throw new Error("the picture's element is not shown");
  const view = page.viewportSize() ?? { width: 1440, height: 900 };
  const x = Math.max(0, Math.floor(box.x - pad));
  const y = Math.max(0, Math.floor(box.y - pad));
  return {
    x,
    y,
    width: Math.min(view.width, Math.ceil(box.x + box.width + pad)) - x,
    height: Math.min(view.height, Math.ceil(box.y + box.height + pad)) - y,
  };
}

/**
 * Writes `png` to `path` as lossless WebP: the same pixels give the same bytes, so a picture
 * taken again after a change is compared with the one kept byte for byte.
 */
function keep(png: Buffer, path: string) {
  mkdirSync(dirname(path), { recursive: true });
  const run = spawnSync("cwebp", ["-quiet", "-lossless", "-z", "6", "-o", path, "--", "-"], {
    input: png,
    // It has hung reading its input (35.1, 36.1). The call blocks the worker, so no test timeout
    // would fire: without this limit the run never ends.
    timeout: 30_000,
    killSignal: "SIGKILL",
  });
  if (run.error || run.status !== 0) {
    throw new Error(`cwebp could not write ${path}: ${run.error ?? run.stderr.toString()}`);
  }
}

/**
 * A state of `area`, once per theme: `reach` gets the page at `url` in that theme and `shot`,
 * which keeps a picture (several along one path are fine). The pointer is parked first, so no
 * hover shows that the state does not mean.
 */
export function state(
  area: string,
  title: string,
  url: string,
  reach: (page: Page, shot: Shot, theme: Theme) => Promise<void>,
  options: { connected?: boolean } = {},
) {
  for (const theme of THEMES) {
    base(`${area}: ${title} (${theme.id})`, async ({ page }) => {
      await open(page, url, theme, options.connected ?? true);
      const shot: Shot = async (name, target = null, pad = 8) => {
        // Fonts in, the file trees' icons too (they load in a chunk of their own, a blank keeping
        // each one's place), and the frame after the last change painted.
        await page.evaluate(() => document.fonts.ready);
        await expect(page.locator(".tree-icon-space")).toHaveCount(0);
        await page.waitForTimeout(150);
        const png = await page.screenshot({
          clip: target ? await clip(page, target, pad) : undefined,
          animations: "disabled",
        });
        keep(png, `${OUT}/${area}/${name}-${theme.suffix}.webp`);
      };
      await reach(page, shot, theme);
    });
  }
}

export type { Locator, Page };
export { base as test, expect };

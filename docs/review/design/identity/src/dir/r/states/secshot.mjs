// node secshot.mjs <page.html> <selector> <out prefix> [dark|light] [switch to light figures: 1]
import { createRequire } from "node:module";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const [, , src, sel, prefix, mode = "dark", light = ""] = process.argv;
const browser = await chromium.launch({ headless: true });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 1500 }, deviceScaleFactor: 1 });
const page = await ctx.newPage();
const bad = [];
page.on("console", (m) => { if (m.type() === "error") bad.push("console: " + m.text()); });
page.on("requestfailed", (r) => bad.push("failed: " + r.url().split("/identity/")[1]));
await page.goto("file://" + src);
await page.evaluate((mode) => { document.documentElement.dataset.page = mode; document.querySelectorAll("img[loading]").forEach((i) => i.removeAttribute("loading")); }, mode);
if (light) await page.locator(`${sel} .seg button[data-value="light"]`).first().click();
await page.evaluate(() => Promise.all([...document.images].map((i) => i.complete ? 0 : new Promise((r) => { i.onload = i.onerror = r; }))));
await page.waitForTimeout(300);
const box = await page.locator(sel).first().boundingBox();
const y0 = box.y + await page.evaluate(() => scrollY);
let n = 0;
for (let y = 0; y < box.height; y += 1450) {
  await page.evaluate((y) => scrollTo(0, y), y0 + y - 20);
  await page.waitForTimeout(120);
  await page.screenshot({ path: `${prefix}-${n++}.png` });
}
console.log("height", Math.round(box.height), "slices", n, [...new Set(bad)].join(" | "));
await browser.close();

// Review pictures of one section of the page, as viewport-high slices:
//   node slices.mjs <section id> <out prefix> [first slice] [how many] [dark|light page]
// Prints the section's height and any console error, failed request or broken image.
import { createRequire } from "node:module";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const [, , id, prefix, first = "0", count = "4", pageMode = "light"] = process.argv;
const W = 1440, H = 1500;
const browser = await chromium.launch({ headless: true });
const ctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 1, reducedMotion: "no-preference" });
const page = await ctx.newPage();
const errs = [];
page.on("console", (m) => { if (m.type() === "error") errs.push("console: " + m.text()); });
page.on("pageerror", (e) => errs.push("pageerror: " + e.message));
page.on("requestfailed", (r) => errs.push("failed: " + r.url()));
page.on("request", (r) => { if (/^https?:/.test(r.url())) errs.push("EXTERNAL REQUEST: " + r.url()); });
await page.goto("file://@ROOT@/identity/index.html");
await page.evaluate(() => document.fonts.ready);
if (pageMode === "dark") await page.evaluate(() => { document.documentElement.dataset.page = "dark"; });
// lazy pictures load as the page scrolls
const box = await page.evaluate(async (id) => {
  for (const img of document.querySelectorAll("img[loading=lazy]")) img.loading = "eager";
  await Promise.all([...document.images].map((i) => i.complete ? 0 : new Promise((r) => { i.onload = i.onerror = r; })));
  const r = document.getElementById(id).getBoundingClientRect();
  return { top: r.top + scrollY, height: r.height, broken: [...document.images].filter((i) => !i.naturalWidth && !i.dataset.refSrc).map((i) => i.getAttribute("src")) };
}, id);
console.log(`#${id}: ${Math.round(box.height)} px high, ${Math.ceil(box.height / H)} slices; broken images: ${box.broken.length ? box.broken.join(", ") : "none"}`);
for (let i = +first; i < +first + +count && i * H < box.height; i++) {
  await page.evaluate((y) => scrollTo(0, y), box.top + i * H);
  await page.waitForTimeout(350);
  await page.screenshot({ path: `${prefix}-${String(i).padStart(2, "0")}.png` });
}
for (const e of [...new Set(errs)].slice(0, 12)) console.log(e);
await browser.close();

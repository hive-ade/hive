// Headless pictures of parts of the built page, after every picture has loaded:
// node shot2.mjs <outdir> <scale> <dark|light page> <selector>...   (run from the worktree)
import { createRequire } from "node:module";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const [, , outdir, scale, scheme, ...sels] = process.argv;
const browser = await chromium.launch({ headless: true });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: +scale, colorScheme: scheme });
const page = await ctx.newPage();
page.on("pageerror", (e) => console.error("pageerror:", e.message));
page.on("requestfailed", (r) => console.error("failed:", r.url()));
await page.goto("file://@ROOT@/identity/index.html");
await page.evaluate(async () => {
  document.querySelectorAll("#b img").forEach((i) => { i.loading = "eager"; });
  document.querySelectorAll("img:not(#b img)").forEach((i) => { i.removeAttribute("src"); i.style.display = "none"; });
  document.querySelectorAll("#b details").forEach((d) => { d.open = false; });
  await Promise.all([...document.querySelectorAll("#b img")].map((i) => i.complete ? 0 : new Promise((r) => { i.onload = i.onerror = r; })));
  await document.fonts.ready;
});
if (process.env.MODE === "light") { for (const b of await page.locator('#b .seg button[data-value="light"]').all()) await b.click(); }
await page.waitForTimeout(300);
for (const sel of sels) {
  const name = sel.replace(/[^a-z0-9]+/gi, "_").replace(/^_|_$/g, "");
  await page.locator(sel).first().screenshot({ path: `${outdir}/_p_${name}.png` });
  console.log("wrote", name);
}
await browser.close();

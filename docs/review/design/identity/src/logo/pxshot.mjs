// A pixel-honest picture, enlarged: node pxshot.mjs <html file> <selector> <out.png> [k=4] [scale=1] [w=1600]
// renders the element at device scale <scale>, then enlarges that bitmap k times with no smoothing.
import { createRequire } from "node:module";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const [, , src, sel, out, k = "4", scale = "1", w = "1600"] = process.argv;
const browser = await chromium.launch({ headless: true });
const ctx = await browser.newContext({ viewport: { width: +w, height: 1200 }, deviceScaleFactor: +scale });
const page = await ctx.newPage();
await page.goto("file://" + src);
await page.evaluate(() => document.fonts.ready);
const buf = await page.locator(sel).first().screenshot();
const box = await page.locator(sel).first().boundingBox();
const W = Math.round(box.width * +scale), H = Math.round(box.height * +scale);
const ctx2 = await browser.newContext({ viewport: { width: W * +k, height: H * +k }, deviceScaleFactor: 1 });
const p2 = await ctx2.newPage();
await p2.setContent(`<body style="margin:0"><img src="data:image/png;base64,${buf.toString("base64")}" style="display:block;width:${W * +k}px;height:${H * +k}px;image-rendering:pixelated">`);
await p2.screenshot({ path: out });
await browser.close();
console.log("wrote", out, W * +k, H * +k);

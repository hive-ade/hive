import { createRequire } from "node:module";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const [, , file, y, h, out, mode = "light"] = process.argv;
const b = await chromium.launch({ headless: true });
const p = await (await b.newContext({ viewport: { width: 1440, height: +h }, deviceScaleFactor: 1 })).newPage();
await p.goto("file://" + file); if (mode === "dark") await p.evaluate(() => { document.documentElement.dataset.page = "dark"; });
await p.evaluate(() => document.fonts.ready); await p.evaluate((y) => window.scrollTo(0, y), +y); await p.waitForTimeout(500);
await p.screenshot({ path: out }); await b.close(); console.log("wrote", out);

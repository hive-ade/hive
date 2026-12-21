// Heights of each part of a direction's section: node heights.mjs <prefix a|b|d>
import { createRequire } from "node:module";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const browser = await chromium.launch({ headless: true });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 1500 } })).newPage();
await page.goto("file://@ROOT@/identity/index.html");
const out = await page.evaluate(async () => {
  for (const img of document.querySelectorAll("img[loading=lazy]")) img.loading = "eager";
  await Promise.all([...document.images].map((i) => i.complete ? 0 : new Promise((r) => { i.onload = i.onerror = r; })));
  const res = {};
  for (const k of ["a", "b", "d"]) {
    const s = document.getElementById(k); if (!s) continue;
    res[k] = { total: Math.round(s.getBoundingClientRect().height), parts: [...s.querySelectorAll(`[id^="${k}-s"]`)].map((e) => e.id + ":" + Math.round(e.getBoundingClientRect().height)) };
  }
  return res;
});
console.log(JSON.stringify(out));
await browser.close();

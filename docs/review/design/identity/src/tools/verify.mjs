// Loads a page headless, forces every picture to load in both themes, and lists what failed.
import { createRequire } from "node:module";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const url = "file://" + process.argv[2];
const browser = await chromium.launch({ headless: true });
const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
const errs = [];
page.on("console", (m) => { if (m.type() === "error") errs.push("console: " + m.text()); });
page.on("pageerror", (e) => errs.push("pageerror: " + e.message));
page.on("requestfailed", (r) => errs.push("failed: " + r.url()));
page.on("request", (r) => { if (/^https?:/.test(r.url())) errs.push("EXTERNAL: " + r.url()); });
await page.goto(url);
const out = await page.evaluate(async () => {
  const urls = new Set();
  for (const i of document.images) for (const a of ["src", "data-src-dark", "data-src-light"]) { const v = i.getAttribute(a); if (v && !i.dataset.refSrc) urls.add(v); }
  for (const a of document.querySelectorAll("a[href]")) { const v = a.getAttribute("href"); if (v && !/^(#|https?:|mailto:)/.test(v)) urls.add(v); }
  const bad = [];
  await Promise.all([...urls].filter((u) => /\.(webp|png|svg|jpg)$/.test(u)).map((u) => new Promise((done) => { const i = new Image(); i.onload = done; i.onerror = () => { bad.push(u); done(); }; i.src = u; })));
  for (const d of document.querySelectorAll("details")) d.open = true;
  await document.fonts.ready;
  const fonts = [...document.fonts].filter((f) => f.status === "error").map((f) => f.family);
  const anchors = [...document.querySelectorAll('a[href^="#"]')].map((a) => a.getAttribute("href").slice(1)).filter((id) => id && !document.getElementById(id));
  return { files: urls.size, bad, fonts, anchors: [...new Set(anchors)], sections: [...document.querySelectorAll("section.block")].map((s) => s.id + ":" + Math.round(s.getBoundingClientRect().height)), wip: [...document.querySelectorAll(".chip.wip, .pending")].map((e) => e.closest("section")?.id + ":" + e.textContent.trim().slice(0, 40)) };
});
console.log(JSON.stringify(out)); for (const e of [...new Set(errs)].slice(0, 20)) console.log(e);
await browser.close();

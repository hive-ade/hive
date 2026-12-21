import { createRequire } from "node:module";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const b = await chromium.launch({ headless: true }); const p = await b.newPage(); const errs = [];
p.on("pageerror", (e) => errs.push(e.message)); p.on("request", (r) => { if (/^https?:/.test(r.url())) errs.push("EXTERNAL " + r.url()); });
await p.goto("file://" + process.argv[2]);
const out = {};
for (const id of ["rt-spec", "rt-faces", "rt-status", "rt-monos"]) {
  await p.locator(`.seg[data-target="#${id}"] button[data-value="light"]`).click();
  out[id] = await p.evaluate((id) => { const t = document.getElementById(id); return [t.dataset.mode, [...t.querySelectorAll("img")].every((i) => i.getAttribute("src").includes("-light.")), t.querySelectorAll("img").length]; }, id);
}
await p.locator("#rt-faces figure.shot img").first().click(); await p.waitForTimeout(200);
out.zoom = await p.evaluate(() => { const l = document.querySelector(".lightbox"); return [getComputedStyle(l).display !== "none", l.querySelector("img").getAttribute("src")]; });
console.log(JSON.stringify(out), errs); await b.close();

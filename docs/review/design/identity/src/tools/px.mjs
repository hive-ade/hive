// Pixel colours of a picture: node px.mjs <image> x,y [x,y ...]  -> one "#rrggbb" per point (headless Chromium canvas)
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const [, , file, ...pts] = process.argv;
const mime = file.endsWith(".png") ? "image/png" : "image/webp";
const url = `data:${mime};base64,` + readFileSync(file).toString("base64");
const browser = await chromium.launch({ headless: true });
const page = await browser.newPage();
const out = await page.evaluate(async ([url, pts]) => {
  const img = new Image(); img.src = url; await img.decode();
  const c = document.createElement("canvas"); c.width = img.naturalWidth; c.height = img.naturalHeight;
  const g = c.getContext("2d"); g.drawImage(img, 0, 0);
  return [img.naturalWidth + "x" + img.naturalHeight, ...pts.map((p) => { const [x, y] = p.split(",").map(Number); const d = g.getImageData(x, y, 1, 1).data; return p + " #" + [d[0], d[1], d[2]].map((v) => v.toString(16).padStart(2, "0")).join(""); })];
}, [url, pts]);
await browser.close();
console.log(out.join("  "));

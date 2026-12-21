// Where do the two sets of pictures differ? node diff.mjs <folder a> <folder b>
// Prints, per picture, the boxes of differing pixels: under the comparison's rule they must all be state cells.
import { createRequire } from "node:module";
import { readFileSync, readdirSync } from "node:fs";
const require = createRequire("@WT@/package.json");
const { chromium } = require("@playwright/test");
const [, , A, B] = process.argv;
const browser = await chromium.launch({ headless: true });
const page = await browser.newPage();
for (const name of readdirSync(A).filter((f) => f.endsWith(".webp")).sort()) {
  const url = (d) => "data:image/webp;base64," + readFileSync(`${d}/${name}`).toString("base64");
  const r = await page.evaluate(async ([a, b]) => {
    const load = async (u) => { const i = new Image(); i.src = u; await i.decode(); const c = document.createElement("canvas"); c.width = i.naturalWidth; c.height = i.naturalHeight; const x = c.getContext("2d"); x.drawImage(i, 0, 0); return x.getImageData(0, 0, c.width, c.height); };
    const [p, q] = [await load(a), await load(b)];
    if (p.width !== q.width || p.height !== q.height) return { size: [p.width, p.height, q.width, q.height] };
    const boxes = [];
    for (let y = 0; y < p.height; y++) for (let x = 0; x < p.width; x++) {
      const i = (y * p.width + x) * 4;
      if (Math.abs(p.data[i] - q.data[i]) + Math.abs(p.data[i + 1] - q.data[i + 1]) + Math.abs(p.data[i + 2] - q.data[i + 2]) < 6) continue;
      const hit = boxes.find((k) => x >= k[0] - 6 && x <= k[2] + 6 && y >= k[1] - 6 && y <= k[3] + 6);
      if (hit) { hit[0] = Math.min(hit[0], x); hit[2] = Math.max(hit[2], x); hit[3] = Math.max(hit[3], y); } else boxes.push([x, y, x, y]);
    }
    return { w: p.width, h: p.height, boxes };
  }, [url(A), url(B)]);
  if (r.size) { console.log(name, "SIZES DIFFER", r.size.join(" ")); continue; }
  const big = r.boxes.filter((k) => k[2] - k[0] > 18 * (r.w > 2000 ? 2 : 1) || k[3] - k[1] > 18 * (r.w > 2000 ? 2 : 1));
  console.log(name, `${r.w}x${r.h}`, r.boxes.length, "differing boxes; larger than a cell:", big.length, JSON.stringify(big.slice(0, 6)), "all:", JSON.stringify(r.boxes.map((k) => [k[0], k[1], k[2] - k[0] + 1, k[3] - k[1] + 1])).slice(0, 400));
}
await browser.close();

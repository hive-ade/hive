import { createRequire } from "node:module"; import { readFileSync } from "node:fs";
const require = createRequire("@WT@/package.json");
const { webkit } = require("@playwright/test"); const here = new URL(".", import.meta.url).pathname;
const faces = JSON.parse(readFileSync(here + "faces.json", "utf8")), css = readFileSync(here + "faces.css", "utf8");
const b = await webkit.launch({ headless: true }); const p = await b.newPage(); await p.setContent(`<style>${css}</style><body></body>`);
const r = await p.evaluate(async (faces) => { const o = {}; for (const [id, f] of Object.entries(faces)) { await document.fonts.load(`400 120px "${f.family}"`, "0O");
  const ink = (ch, tab) => { const c = document.createElement("canvas"); c.width = 200; c.height = 200; c.style.fontVariantNumeric = tab ? "tabular-nums" : "normal"; document.body.append(c); const g = c.getContext("2d"); g.font = `400 120px "${f.family}"`; g.textAlign = "center"; g.fillText(ch, 100, 145); const d = g.getImageData(0, 0, 200, 200).data;
    let x0 = 200, x1 = 0, y0 = 200, y1 = 0; for (let y = 0; y < 200; y++) for (let x = 0; x < 200; x++) if (d[(y * 200 + x) * 4 + 3] > 127) { x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
    const cx = Math.round((x0 + x1) / 2), cy = Math.round((y0 + y1) / 2); c.remove(); return d[(cy * 200 + cx) * 4 + 3] > 127; };
  o[id] = { zeroMarked: ink("0"), oMarked: ink("O") }; } return o; }, faces);
for (const [k, v] of Object.entries(r)) console.log(k.padEnd(14), "0 has ink in its centre:", v.zeroMarked, "| O:", v.oMarked);
await b.close();

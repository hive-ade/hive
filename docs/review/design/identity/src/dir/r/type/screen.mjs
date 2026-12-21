// Screening of the candidate faces in headless WebKit (the app's engine): widths, tabular figures, how far
// apart the look-alike characters are, and how much ink a full stop keeps at 1x.  node screen.mjs -> screen.json
import { createRequire } from "node:module";
import { readFileSync, writeFileSync } from "node:fs";
const require = createRequire("@WT@/package.json");
const { webkit } = require("@playwright/test");
const here = new URL(".", import.meta.url).pathname;
const faces = JSON.parse(readFileSync(here + "faces.json", "utf8"));
const css = readFileSync(here + "faces.css", "utf8");
const browser = await webkit.launch({ headless: true });
const page = await (await browser.newContext({ viewport: { width: 900, height: 600 }, deviceScaleFactor: 1 })).newPage();
await page.setContent(`<!doctype html><meta charset="utf-8"><style>${css}</style><body></body>`);
const out = await page.evaluate(async (faces) => {
  const UI = ["Rate-limit the login endpoint", "Fix the login redirect on Safari", "waiting for permission 3m", "running subagents 1m", "feat/checkout-coupon-codes", "refactor-auth-token-lifetime", "src/auth/session.test.ts", "a1b2c3d fix: drop SameSite=Strict", "Open a terminal in the new worktree", "v0.37.1 WSL: Ubuntu connected", "ctx 46% 12.4k tokens 42s", "Illinois l1I0O 1lI| 0O8B rn m"];
  const res = {};
  for (const [id, f] of Object.entries(faces)) {
    const el = document.createElement("div"); el.style.cssText = `position:absolute;left:0;top:0;font:400 13px "${f.family}";white-space:pre;${f.css}`; document.body.append(el);
    for (const w of [400, 500, 600]) await document.fonts.load(`${w} 13px "${f.family}"`, "aI1l0");
    const width = (text, size = 13, weight = 400, extra = "") => { el.style.cssText = `position:absolute;left:0;top:0;font:${weight} ${size}px "${f.family}";white-space:pre;${f.css};${extra}`; el.textContent = text; return el.getBoundingClientRect().width; };
    const total = UI.reduce((s, t) => s + width(t), 0), chars = UI.reduce((s, t) => s + t.length, 0);
    // tabular figures: are 1 and 0 the same width by default, and with the feature asked for
    const tn = (extra) => Math.abs(width("1111111111", 13, 400, extra) - width("0000000000", 13, 400, extra)) < 0.05;
    // look-alike pairs: each glyph drawn at 120 px on the same baseline and left edge; share of ink the two do not have in common
    const glyph = (ch) => {
      const c = document.createElement("canvas"); c.width = 260; c.height = 200; const g = c.getContext("2d");
      g.font = `400 120px "${f.family}"`; if (f.css.includes("variation")) c.style.cssText = f.css; g.textBaseline = "alphabetic"; g.fillText(ch, 40, 150);
      const d = g.getImageData(0, 0, 260, 200).data; let minx = 260; const on = new Uint8Array(260 * 200);
      for (let y = 0; y < 200; y++) for (let x = 0; x < 260; x++) if (d[(y * 260 + x) * 4 + 3] > 127) { on[y * 260 + x] = 1; if (x < minx) minx = x; }
      return { on, minx };
    };
    const apart = (a, b) => { const A = glyph(a), B = glyph(b); let xor = 0, uni = 0; const dx = B.minx - A.minx;
      for (let y = 0; y < 200; y++) for (let x = 0; x < 260; x++) { const p = A.on[y * 260 + x], q = (x + dx >= 0 && x + dx < 260) ? B.on[y * 260 + x + dx] : 0; if (p || q) uni++; if (p !== q) xor++; }
      return uni ? +(xor / uni).toFixed(3) : 0; };
    const pairs = f.css.includes("variation") ? null : { Il: apart("I", "l"), l1: apart("l", "1"), I1: apart("I", "1"), "l|": apart("l", "|"), O0: apart("O", "0"), rnm: apart("rn", "m") };
    // a full stop at 11 px, 1x: the darkest pixel it leaves (0-255) and its inked area in pixels
    const dot = (() => { const c = document.createElement("canvas"); c.width = 24; c.height = 24; const g = c.getContext("2d"); g.font = `400 11px "${f.family}"`; g.fillText(".", 8, 16);
      const d = g.getImageData(0, 0, 24, 24).data; let max = 0, sum = 0; for (let i = 3; i < d.length; i += 4) { if (d[i] > max) max = d[i]; sum += d[i]; } return { max, area: +(sum / 255).toFixed(2) }; })();
    res[id] = { name: f.name, kind: f.kind, pxPerChar: +(total / chars).toFixed(3), per100: +(100 * chars / total).toFixed(1), tnumDefault: tn(""), tnumAsked: tn("font-variant-numeric:tabular-nums"),
      zeroSlashOrDot: null, pairs, dot, v: +width("v0.37.1", 11).toFixed(2), w600: +(width("Create worktree", 13, 600) / width("Create worktree", 13, 400)).toFixed(3) };
    el.remove();
  }
  return res;
}, faces);
writeFileSync(here + "screen.json", JSON.stringify(out, null, 1));
for (const [id, r] of Object.entries(out)) console.log(id.padEnd(13), String(r.pxPerChar).padEnd(6), String(r.per100).padEnd(5), r.tnumDefault ? "tab" : (r.tnumAsked ? "tnum" : "prop"), JSON.stringify(r.pairs), JSON.stringify(r.dot), r.v, r.w600);
await browser.close();

// The look-alike characters in each face as headless WebKit draws them: node specimen.mjs -> identity/img/r/t-specimen-{sans,mono}-{dark,light}.png
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
const require = createRequire("@WT@/package.json");
const { webkit } = require("@playwright/test");
const here = new URL(".", import.meta.url).pathname;
const faces = JSON.parse(readFileSync(here + "faces.json", "utf8")), css = readFileSync(here + "faces.css", "utf8");
const OUT = "@ROOT@/identity/img/r";
const sets = { sans: ["plex", "inter", "atkinson", "instrument", "instrument90", "hubot", "schibsted"], mono: ["plexmono", "hivemono", "geistmono", "atkinsonmono"] };
const browser = await webkit.launch({ headless: true });
for (const [kind, ids] of Object.entries(sets)) for (const mode of ["dark", "light"]) {
  const page = await (await browser.newContext({ viewport: { width: 980, height: 200 }, deviceScaleFactor: 2 })).newPage();
  const [bg, ink, dim, line] = mode === "dark" ? ["#282829", "#eff0f1", "#a7a8aa", "#ffffff21"] : ["#ffffff", "#1b1c1c", "#5c5d60", "#00000021"];
  const rows = ids.map((id) => { const f = faces[id]; const fam = `font-family:'${f.family}';${f.css}`;
    return `<tr><th>${f.name}</th><td style="${fam};font-size:26px">Il1| 0O rn m</td><td style="${fam};font-size:13px">fix/ILLEGAL-l1I-0O-ids &nbsp; a1b2c3d &nbsp; 10:01 &nbsp; v0.37.1 &nbsp; modern burn</td></tr>`; }).join("");
  await page.setContent(`<!doctype html><meta charset="utf-8"><style>${css}
    body{margin:0;background:${bg};color:${ink};font:12px system-ui;-webkit-font-smoothing:antialiased;font-variant-numeric:tabular-nums}
    table{border-collapse:collapse;width:100%} th{font:500 11px system-ui;color:${dim};text-align:left;padding:9px 14px;white-space:nowrap;width:1%}
    td{padding:9px 14px;white-space:nowrap} tr+tr{border-top:1px solid ${line}}</style><table id="t">${rows}</table>`);
  await page.evaluate(async () => { await Promise.all([...document.fonts].map((f) => f.load().catch(() => 0))); await document.fonts.ready; });
  await page.waitForTimeout(200);
  await page.locator("#t").screenshot({ path: `${OUT}/t-specimen-${kind}-${mode}.png` });
  await page.close();
}
await browser.close(); console.log("ok");

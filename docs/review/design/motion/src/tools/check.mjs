// Checks the built page headless (never a window on screen): every local file it names loads, no
// script error, and each live specimen does what the page says, in WebKit and Chromium; writes a
// picture of each moment (light and dark) to <out>. Run from the repository's root (for Playwright):
//   bun docs/review/design/motion/src/tools/check.mjs docs/review/design/motion/index.html <out>
import { existsSync, mkdirSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { chromium, webkit } from "@playwright/test";

const [, , page_ = "docs/review/design/motion/index.html", out = "target/motion-check"] = process.argv;
const file = resolve(page_);
mkdirSync(out, { recursive: true });
const problems = [];
const ok = (cond, what) => {
  if (!cond) problems.push(what);
};

for (const [name, engine] of [["webkit", webkit], ["chromium", chromium]]) {
  const browser = await engine.launch({ headless: true });
  for (const scheme of ["light", "dark"]) {
    const ctx = await browser.newContext({ viewport: { width: 1360, height: 900 }, colorScheme: scheme, reducedMotion: "no-preference" });
    const page = await ctx.newPage();
    page.on("pageerror", (e) => problems.push(`${name}: pageerror ${e.message}`));
    page.on("console", (m) => m.type() === "error" && problems.push(`${name}: console ${m.text()}`));
    page.on("requestfailed", (r) => problems.push(`${name}: failed ${r.url()}`));
    await page.goto(`file://${file}`);
    await page.evaluate(() => document.fonts.ready);
    // Every local src/href exists.
    const refs = await page.evaluate(() =>
      [...document.querySelectorAll("[src],[href]")]
        .map((e) => e.getAttribute("src") ?? e.getAttribute("href"))
        .filter((u) => u && !u.startsWith("#") && !/^[a-z]+:/.test(u)),
    );
    for (const r of refs) ok(existsSync(resolve(dirname(file), r)), `missing ${r}`);
    await page.evaluate((s) => (document.documentElement.dataset.page = s), scheme);

    // A. states: working breathes (proposed) / spins (today); a call arrives once; the bell counts.
    const states = page.locator(".spec-states");
    await states.scrollIntoViewIfNeeded();
    const anims = () =>
      page.evaluate(() =>
        document
          .getAnimations()
          .filter((a) => a.effect?.target?.closest?.(".spec-states"))
          .map((a) => `${a.effect.target.closest(".win").dataset.look}:${a.animationName ?? "waapi"}:${a.playState}`),
      );
    let a = await anims();
    ok(a.some((x) => x.startsWith("today:t-spin:running")), `${name}: today spins`);
    ok(a.some((x) => x.startsWith("r:r-breathe:running")), `${name}: proposed breathes`);
    // Slowed down (×5: 700 ms), so a loaded machine still reads the arrival while it runs.
    await page.locator("#sw-slow").check();
    await states.getByRole("button", { name: "fix-login pede permissão" }).click();
    a = await anims();
    await page.locator("#sw-slow").uncheck();
    ok(a.some((x) => x.startsWith("r:waapi")), `${name}: the call arrives (proposed)`);
    ok(!a.some((x) => x.startsWith("today:waapi")), `${name}: no arrival today`);
    ok((await states.locator('.win[data-look="r"] .bell .count').textContent()) === "1", `${name}: bell counts 1`);
    // The slowed arrival (700 ms) ends before the next step.
    await page.waitForFunction(() =>
      document.getAnimations().every((x) => x.constructor !== Animation || x.playState !== "running"),
    );
    await states.screenshot({ path: `${out}/states-${name}-${scheme}.png` });
    // One pending state to another (permission → plan) is a new alert: the cell arrives again.
    await page.locator("#sw-slow").check();
    await states.getByRole("button", { name: "fix-login pede o plano" }).click();
    a = await anims();
    await page.locator("#sw-slow").uncheck();
    ok(a.some((x) => x.startsWith("r:waapi")), `${name}: permission → plan arrives again`);
    await page.waitForFunction(() =>
      document.getAnimations().every((x) => x.constructor !== Animation || x.playState !== "running"),
    );
    await states.getByRole("button", { name: "Você responde fix-login" }).click();
    a = await anims();
    ok(!a.some((x) => x.startsWith("r:waapi")), `${name}: a calm change does not animate`);
    // Out of focus: endless motion pauses.
    await page.locator("#sw-blur").check();
    a = await anims();
    ok(a.filter((x) => /t-spin|r-breathe/.test(x)).every((x) => x.endsWith("paused")), `${name}: paused out of focus`);
    await page.locator("#sw-blur").uncheck();
    // Reduced: nothing endless runs; the call is opacity only.
    await page.locator("#sw-rm").check();
    await page.locator("#sw-slow").check();
    a = await anims();
    ok(!a.some((x) => /t-spin|r-breathe/.test(x)), `${name}: reduced stops the loops`);
    await states.getByRole("button", { name: "api falha" }).click();
    const props = await page.evaluate(() =>
      document
        .getAnimations()
        .filter((x) => x.effect?.target?.closest?.('.spec-states .win[data-look="r"]') && !x.animationName)
        .flatMap((x) => x.effect.getKeyframes().flatMap((k) => Object.keys(k))),
    );
    ok(props.includes("opacity") && !props.includes("transform"), `${name}: reduced call is opacity only`);
    await page.locator("#sw-rm").uncheck();
    await page.locator("#sw-slow").uncheck();
    await states.getByRole("button", { name: "Recomeçar" }).click();

    // B. toasts: three, close the bottom one; proposed leaves a ghost and moves the rest.
    const toasts = page.locator(".spec-toasts");
    await toasts.scrollIntoViewIfNeeded();
    await toasts.getByRole("button", { name: "Erro", exact: true }).click();
    await page.waitForTimeout(300);
    // A toast arriving moves the older one up (proposed only), slowed so a loaded machine reads it.
    await page.locator("#sw-slow").check();
    await toasts.getByRole("button", { name: "Confirmação (vive 4 s)", exact: true }).click();
    const moved = await page.evaluate(() =>
      document.getAnimations().filter((x) => x.effect?.target?.matches?.(".spec-toasts .toast:first-child")).map(
        (x) => `${x.effect.target.closest(".win").dataset.look}:${x.effect.getKeyframes().flatMap((k) => Object.keys(k)).includes("transform")}`,
      ),
    );
    await page.locator("#sw-slow").uncheck();
    ok(moved.includes("r:true") && !moved.some((x) => x.startsWith("today:")), `${name}: an arrival moves the older toast up (proposed only)`);
    await toasts.getByRole("button", { name: "Outro erro", exact: true }).click();
    await page.waitForTimeout(800);
    await toasts.screenshot({ path: `${out}/toasts-${name}-${scheme}.png` });
    ok((await toasts.locator('.win[data-look="r"] .tstack .toast').count()) === 3, `${name}: three toasts`);
    await toasts.getByRole("button", { name: "Fechar o de baixo (×)" }).click();
    ok((await toasts.locator('.win[data-look="r"] .ghost').count()) === 1, `${name}: a ghost leaves`);
    ok((await toasts.locator('.win[data-look="today"] .ghost').count()) === 0, `${name}: today has no ghost`);
    await page.waitForTimeout(4300);
    ok((await toasts.locator(".tstack .toast").count()) === 2, `${name}: the confirmation's life ends (2 left of 2×2)`);

    // C, D, F, G: pictures, and the parts move as the page says.
    const prog = page.locator(".spec-progress");
    await prog.scrollIntoViewIfNeeded();
    await prog.getByRole("button", { name: "+17%" }).click();
    await page.waitForTimeout(200);
    await prog.screenshot({ path: `${out}/progress-${name}-${scheme}.png` });
    const dlg = page.locator(".spec-dialog");
    await dlg.scrollIntoViewIfNeeded();
    await dlg.getByRole("button", { name: "Abrir" }).click();
    await dlg.getByRole("button", { name: "Mais uma linha" }).click();
    await page.waitForTimeout(300);
    await dlg.screenshot({ path: `${out}/dialog-${name}-${scheme}.png` });
    const open = page.locator(".spec-open");
    await open.scrollIntoViewIfNeeded();
    await open.getByRole("button", { name: "Menu ▾" }).first().click();
    await open.getByRole("button", { name: "Panel" }).first().click();
    ok((await page.evaluate(() => document.getAnimations().filter((x) => x.effect?.target?.closest?.(".spec-open .win:not(.alt)")).length)) === 0, `${name}: opening starts no animation`);
    await page.waitForTimeout(200);
    await open.screenshot({ path: `${out}/open-${name}-${scheme}.png` });
    const tip = page.locator(".spec-tip");
    await tip.scrollIntoViewIfNeeded();
    await tip.locator("[data-tip]").first().hover();
    await page.waitForTimeout(250);
    ok(await tip.locator(".tip").isHidden(), `${name}: no tooltip before 500 ms`);
    await page.waitForTimeout(400);
    ok(await tip.locator(".tip").isVisible(), `${name}: tooltip after 500 ms`);
    await tip.locator("[data-tip]").nth(1).hover();
    ok(await tip.locator(".tip").isVisible(), `${name}: the next tooltip at once`);
    await tip.screenshot({ path: `${out}/tip-${name}-${scheme}.png` });
    await page.screenshot({ path: `${out}/top-${name}-${scheme}.png` });
    await ctx.close();
  }
  await browser.close();
}
console.log(problems.length ? `PROBLEMS:\n${problems.join("\n")}` : "all checks passed");
process.exitCode = problems.length ? 1 : 0;

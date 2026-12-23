import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { type Browser, expect, type Page, test } from "@playwright/test";

// SCRATCH SPEC OF 33.23 (never committed under e2e/): what the endless "working" motion costs a
// frame, in Chromium's trace (MOTION_BROWSER=chromium; WKWebView is not traceable headless, so this
// is a first look, not the verdict). The states mock (three agents working) for 3 s each way:
//   today        the Phosphor icon spinning (`transform` on the <svg>, 3 s a turn)
//   breath-inner the approved cell with its core breathing on the <path> inside the <svg>, as the
//                33.2 sheet wrote it (transform + opacity on an SVG child)
//   breath-layer the same core drawn in an <svg> of its own over the cell, so the breath animates
//                an HTML box (what this page proposes)
//   still        the approved cells, nothing moving (reduced motion)
// Counts the renderer's frames (a rAF loop), Paint, Layout and style-recalculation events, and
// their time on the main thread. Writes MOTION_OUT/perf.json.
const OUT = resolve(process.env.MOTION_OUT ?? "target/motion");
const CELLS = JSON.parse(readFileSync(resolve(process.env.MOTION_SRC ?? ".", "cells.json"), "utf8"));
const SECONDS = 3;

const BREATH = `
.state-icon[data-state]{animation:none}
.r-core{transform-box:fill-box;transform-origin:center;animation:r-breathe 2.8s ease-in-out infinite}
.r-wrap{position:relative;display:inline-flex;flex:none}
.r-wrap>.r-layer{position:absolute;inset:0;display:flex;animation:r-breathe 2.8s ease-in-out infinite;transform-origin:50% 50%}
@keyframes r-breathe{0%,100%{opacity:1;transform:scale(1)}50%{opacity:.5;transform:scale(.8)}}
.still .r-core,.still .r-layer{animation:none}`;

async function cells(page: Page, how: "inner" | "layer" | "still") {
  await page.addStyleTag({ content: BREATH });
  await page.evaluate(
    ([G, how]) => {
      const cells = G as Record<string, string>;
      if (how === "still") document.documentElement.classList.add("still");
      for (const svg of document.querySelectorAll<SVGSVGElement>("svg.state-icon[data-state]")) {
        const st = svg.dataset.state ?? "";
        if (!cells[st]) continue;
        svg.setAttribute("viewBox", "0 0 16 16");
        svg.setAttribute("fill", "none");
        svg.innerHTML = cells[st];
        if (how !== "layer" || !svg.querySelector(".r-core")) continue;
        // The core leaves the cell for an <svg> of its own, stacked over it.
        const wrap = document.createElement("span");
        wrap.className = "r-wrap";
        svg.replaceWith(wrap);
        // The breath animates the HTML box around that <svg>: Chromium never composites an
        // animation whose target is an SVG element.
        const layer = document.createElement("span");
        layer.className = "r-layer";
        const core = svg.cloneNode(false) as SVGSVGElement;
        core.removeAttribute("aria-label");
        core.setAttribute("aria-hidden", "true");
        for (const path of svg.querySelectorAll(".r-core")) {
          path.classList.remove("r-core");
          core.appendChild(path);
        }
        layer.appendChild(core);
        wrap.append(svg, layer);
      }
    },
    [CELLS, how] as const,
  );
}

async function trace(browser: Browser, page: Page, start: () => Promise<void>) {
  await page.waitForTimeout(500);
  await browser.startTracing(page, { categories: ["devtools.timeline", "disabled-by-default-devtools.timeline"] });
  await start();
  const rafs = await page.evaluate(
    (ms) =>
      new Promise<number>((done) => {
        let n = 0;
        const end = performance.now() + ms;
        const tick = () => (performance.now() < end ? (n++, requestAnimationFrame(tick)) : done(n));
        requestAnimationFrame(tick);
      }),
    SECONDS * 1000,
  );
  const buffer = await browser.stopTracing();
  const events = JSON.parse(buffer.toString()).traceEvents as { name: string; ph: string; dur?: number }[];
  const count = (name: string) => events.filter((e) => e.name === name && e.ph === "X").length;
  const time = (name: string) =>
    Math.round(events.filter((e) => e.name === name && e.ph === "X").reduce((s, e) => s + (e.dur ?? 0), 0) / 1000);
  return {
    framesPerSecond: Math.round(rafs / SECONDS),
    paintsPerSecond: Math.round(count("Paint") / SECONDS),
    paintMs: time("Paint"),
    layoutsPerSecond: Math.round(count("Layout") / SECONDS),
    styleRecalcsPerSecond: Math.round(count("UpdateLayoutTree") / SECONDS),
    layoutMs: time("Layout"),
    styleRecalcMs: time("UpdateLayoutTree"),
  };
}

test("motion: the cost of the working motion", async ({ page, browser, browserName }) => {
  test.skip(browserName !== "chromium", "Chromium's trace only");
  test.setTimeout(120_000);
  const result: Record<string, unknown> = { seconds: SECONDS, browser: browserName };
  for (const how of ["today", "breath-inner", "breath-layer", "still"] as const) {
    await page.goto("/?mock=states");
    await expect(page.locator(".statusbar")).toContainText("connected");
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await page.mouse.move(700, 880);
    // Today's spin restarts inside the trace, so Chromium reports where it runs.
    if (how === "today") await page.addStyleTag({ content: ".state-icon{animation-name:none!important}" });
    result[how] = await trace(browser, page, async () => {
      if (how === "today") await page.evaluate(() => document.querySelector("style:last-of-type")?.remove());
      if (how === "breath-inner") await cells(page, "inner");
      if (how === "breath-layer") await cells(page, "layer");
      if (how === "still") await cells(page, "still");
    });
  }
  mkdirSync(OUT, { recursive: true });
  writeFileSync(`${OUT}/perf.json`, `${JSON.stringify(result, null, 1)}\n`);
});

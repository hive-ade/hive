#!/usr/bin/env bash
# Makes src-tauri/dmg/background.tiff, the .dmg window's background, from background.svg beside it
# (TODO 39.3): run it on a Mac after changing the SVG, and commit both. Playwright's headless
# Chromium draws it at 1x and 2x with the UI's font, and the system's `tiffutil` joins the two in one
# TIFF, which is how Finder shows a folder's background sharp on a Retina screen (of two PNGs it
# reads only one).
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

WORK=$work bun -e '
  import { chromium } from "@playwright/test";
  const svg = await Bun.file("src-tauri/dmg/background.svg").text();
  const font = await Bun.file("src/assets/fonts/AtkinsonHyperlegibleNext-Medium.woff2").bytes();
  const html = `<style>
    @font-face { font-family: "Atkinson Hyperlegible Next"; font-weight: 500;
      src: url(data:font/woff2;base64,${font.toBase64()}) format("woff2"); }
    body { margin: 0 } svg { display: block }</style>${svg}`;
  const browser = await chromium.launch();
  for (const [scale, name] of [[1, "background.png"], [2, "background@2x.png"]]) {
    const page = await browser.newPage({ deviceScaleFactor: scale });
    await page.setContent(html);
    const drawn = await page.evaluate(async () =>
      (await document.fonts.load("500 15px \"Atkinson Hyperlegible Next\"")).length);
    if (drawn !== 1) throw new Error("the font did not load");
    await page.locator("svg").screenshot({ path: `${process.env.WORK}/${name}` });
  }
  await browser.close();
'
# The 2x drawing is the same size in points: tiffutil checks it.
sips -s dpiWidth 144 -s dpiHeight 144 "$work/background@2x.png" >/dev/null
tiffutil -cathidpicheck "$work/background.png" "$work/background@2x.png" -out "$work/background.tiff"
# Lossless, a fraction of the size.
tiffutil -lzw "$work/background.tiff" -out src-tauri/dmg/background.tiff

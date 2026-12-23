# Sources of the motion proposal (task 33.23)

The page in the parent folder (`../index.html`, Portuguese, as 33.2's) and its record (`../../motion.md`)
were made with the files here. Nothing here is product code, and nothing here is read by the build, the lint,
the typecheck or the tests (`biome.json` and `tsconfig.json` do not cover `docs/`). The capture and
measurement specs run only when copied into `e2e/`, and are never committed there.

## What is here

| Path | What it is |
|---|---|
| `page/index.src.html` | The page's text and markup, with placeholders `build.py` fills |
| `page/specimen.css`, `page/specimen.js` | The live specimens: small pieces of Hive in HTML, today's look beside the proposed one, with the reduced-motion, slow-motion (×5) and out-of-focus switches |
| `build.py` | Writes `../index.html`: inlines 33.2's page style (`../../identity/src/base.css`, `base.js`), the specimens, both looks' colours and the icons |
| `r-look.json` | The colours of 33.2's R pair (Hive Dark / Hive Light) the specimens use, copied from the `theme.json` that `identity/src/dir/r/make.py r` writes |
| `cells.json` | The approved state cells (33.2 §5.1, frozen), copied from `identity/src/dir/r/10-states.js` |
| `today-icons.json` | Today's state icons and the bell, as the app draws them; written by `e2e/motion-icons.inv.ts` |
| `proto/motion.css`, `proto/motion.js` | The motion language as a prototype sheet over the app on the mock transport (with the R sheet under it), for the recordings |
| `e2e/motion.config.ts` | The Playwright config the specs run with (headless; WebKit, or `MOTION_BROWSER=chromium`) |
| `e2e/motion-measure.inv.ts` | Today's motion, measured: every running animation and transition at a few moments (a terminal scrolled among them), focused, out of focus, under reduced motion, and every rule of every loaded style sheet that declares a transition or an animation (section 1) |
| `e2e/motion-perf.inv.ts` | What the endless "working" motion costs a frame, in Chromium's trace (section 1) |
| `e2e/motion-icons.inv.ts` | Today's icons for the page |
| `e2e/motion-record.inv.ts` | The recordings in `../media/`: the app today and with the R sheet and `proto/`, real time and 5× slower (a shorter excerpt, as the page's slow-motion switch), stepped a frame at a time; Playwright's own ffmpeg joins the frames into VP9 WebM |
| `data/measure-webkit.json`, `data/perf.json` | The measurements section 1 of the page and of `motion.md` states (outputs of `motion-measure` and `motion-perf`) |
| `tools/check.mjs` | Checks the built page headless in WebKit and Chromium: every local file loads, no script error, and each specimen does what the page says |

The fonts come from `../../identity/fonts/` (Atkinson Hyperlegible Next, Hive Mono; licences there).

## Run it again

From the repository's root, after `bun install --frozen-lockfile`, with a free port and a dev server on it
(`bun run dev --port <port>`). The R look comes from 33.2's sources made a working tree again (see
`../../identity/src/README.md`, "Make it a working tree again") and `python3 <root>/identity-src/dir/r/make.py r`;
`R_DIR` names that folder. Never the real app and never the real `claude`: everything is headless on the mock.

```
cp docs/review/design/motion/src/e2e/motion.config.ts e2e/
cp docs/review/design/motion/src/e2e/motion-*.inv.ts e2e/inventory/
export E2E_PORT=<port> MOTION_SRC=docs/review/design/motion/src MOTION_OUT=<scratch folder>
bunx playwright test -c e2e/motion.config.ts motion-measure            # <out>/measure-webkit.json
MOTION_BROWSER=chromium bunx playwright test -c e2e/motion.config.ts motion-perf   # <out>/perf.json
bunx playwright test -c e2e/motion.config.ts motion-icons              # today-icons.json
R_DIR=<root>/identity-src/dir/r MOTION_BROWSER=chromium bunx playwright test -c e2e/motion.config.ts motion-record   # <out>/*.webm
cp <out>/*.webm docs/review/design/motion/media/
python3 docs/review/design/motion/src/build.py
bun docs/review/design/motion/src/tools/check.mjs docs/review/design/motion/index.html <scratch folder>
rm e2e/motion.config.ts e2e/inventory/motion-*.inv.ts                   # never commit them there
```

`MOTION_SCENE=states|toasts` records one scene only. The recordings are stepped, not filmed: the page's
clock (`page.clock`) and every running animation (paused and seeked with the Web Animations API) advance
40 ms a frame (8 ms in the slow take) and each frame is a cropped screenshot, joined at 25 frames a second.
A loaded machine therefore cannot drop or stretch a frame. Pictures are Chromium's; the motion is the same
CSS and WAAPI in WebKit, where the measurements are taken.

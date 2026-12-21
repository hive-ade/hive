# Sources of the visual identity proposal (task 33.2)

The page in the parent folder (`../index.html`) and its record (`../../identity.md`) were made with the files
here. They are kept so that the numbers the page states can be run again, and so that a later task starts
from the prototype style sheets and theme pairs instead of from pictures.

Nothing here is product code, and nothing here is read by the build, the lint, the typecheck or the tests:
`biome.json` covers `src`, `test`, `e2e` and the root's own files, and `tsconfig.json` includes `src`, `test`
and `e2e`. `bun run lint` checked 433 files and `bun run typecheck` read no file under `docs/`, with this
folder present and without it.

## What is here

| Path | What it is |
|---|---|
| `dir/<key>/` | One look of the app. `theme.json` is its theme pair (`{"dark": {"vars", "terminal", "font_family"}, "light": {...}}`, laid over the built-in theme), `style.css` its prototype style sheet, `patch.js` a function body run in the page before each picture (it swaps the state glyphs and moves a few nodes). The other files are that direction's own generators. |
| `dir/today/` | Today's app: an empty `theme.json`, so the built-in One Dark and One Light show. |
| `dir/a/`, `dir/b/`, `dir/d/` | The three reference directions of section 4. `dir/tone.py` is the recipe of direction A's tonality variants; their theme files were lost and the page keeps the first round's pictures. |
| `dir/r/` | The recommended direction of section 6, in layers: `make.py` writes `theme.json`, `style.css` and `patch.js` from `theme.*.json`, `NN-*.css` and `NN-*.js` (read its docstring). `10-states.css`, `10-states.js` and `theme.states.json` are the agent-state family **the human approved on 2026-12-20: frozen, do not edit**. `60-tabs.css` is the active-tab fix; `62-forms.css` takes the tab form off the side panel and off Settings (a tab only where there are tabs); the toast, bell list and tooltip of `30-k2.*` and `20-k1.*` are the second design of those pieces (the human rejected the first toast). `colours/` and the switches `R_ICONS=favo` / `R_COLOURS=seven` build the alternative that was not chosen, for the comparison only; `states/figs.py` draws the proofs of section 6.1. |
| `dir/user-theme/` | The sample user theme of the proof under other themes. |
| `e2e/identity*.inv.ts` | The capture specs: Playwright, headless WebKit, 1440x900, on the app's mock transport. They belong in `e2e/inventory/` of the repository while in use and are never committed there. |
| `tools/contrast.py` | The 33.19 contrast floors of a theme pair, and the colour-blind simulation. |
| `tools/zedmatch.py`, `tools/zedmatch.json` | How much of a built-in theme is, value for value, Zed's One theme; the result the page shows. |
| `tools/ok.py`, `tools/fontface.py` | OKLCH to hex with contrast; `@font-face` rules for a style sheet or the page. |
| `tools/shot.mjs`, `tools/slices.mjs`, `tools/verify.mjs`, `tools/px.mjs` | Headless pictures of a local page; a section of the page in slices; every picture, font and anchor of the page loads; the colour of a pixel of a picture (the tab bar's luminance steps). |
| `tools/final-r.sh` | The whole run for the recommended direction: compose, capture every scene (also under the other themes, and the tab bar before and after the fix), draw the proofs, build the page. |
| `tools/publish.py` | Checks the page, copies it into the repository, writes this folder, and turns it back into a working tree. |
| `build.py`, `base.css`, `base.js`, `css/`, `parts/` | The page: `build.py` joins `parts/` into `index.html`. |
| `gen_*.py`, `end_data.py`, `end_data_r2.py`, `logo/` | The generators of the page's sections and of the logo; the two `end_data` files hold the text of sections 0, 5 and 7 (the second one what the human's answers of 2026-12-20 changed). A part that one of them writes is not kept in `parts/`: its text is in `index.html`. |
| `ROUND2.md`, `FORK-GUIDE.md` | The briefs the second round started from. The human's later answers (the approved states, the tab fix, the combination) are in `../../identity.md`, not in them. |

Left out on purpose: the pictures (`../img/`), the fonts (`../fonts/`, with their licences), Zed's theme file
and screenshots (they are Zed's), logs and drafts.

Two things were rewritten when this folder was written, and `unpack` below undoes both:

- A font embedded in a style sheet as a `data:` URI is a URL followed by `/*@embed*/`: a relative path into
  `../fonts/` when the page ships the file, `repo:<path>` when the repository has it (after `bun install`),
  `fontsource:@fontsource-variable/<name>/files/<file>` when it came from that npm package (the candidates
  of the type comparison; all OFL).
- The two absolute folders the scripts were written against are `@ROOT@` (the working folder) and `@WT@`
  (the repository checkout).

## Make it a working tree again

From the repository's root (`$REPO` below), with any empty folder as `<root>` (outside the repository):

```
python3 docs/review/design/identity/src/tools/publish.py unpack docs/review/design/identity/src <root> "$PWD"
```

It writes `<root>/identity-src/` (these files, with the paths and the fonts put back), copies the page to
`<root>/identity/`, cuts the parts that are not kept here out of the page's `index.html`, and puts the capture
specs in `e2e/inventory/`. Remove the specs before committing anything: there they are inside the lint and
the typecheck. A `fontsource:` font is embedded again only if its package is unpacked under
`<root>/dl/fonts/_fontsource-variable_<name>/package/` (`npm pack @fontsource-variable/<name>`, then untar).

## Run the numbers again

The contrast floors (text at least 4.5:1; icons, glyphs and the focus ring at least 3:1; every ANSI colour
and every syntax colour at least 4.5:1 on its background). The page states 72 failing pairs for today's
themes and 0 for each direction:

```
cd <root>/identity-src
python3 tools/contrast.py dir/today/theme.json     # 72 failing pair(s)
python3 tools/contrast.py dir/a/theme.json         # 0 failing pair(s); the same for b, d
python3 dir/r/make.py r && python3 tools/contrast.py dir/r/theme.json
python3 tools/contrast.py dir/a/theme.json --html  # the tables the page shows
```

The Zed count. Fetch Zed's theme file, `assets/themes/one/one.json` of `github.com/zed-industries/zed`, and
pass its path:

```
python3 tools/zedmatch.py "$REPO/crates/hive/themes/one-dark.json" <one.json>     # file 60 of 104, ui 38 of 57
python3 tools/zedmatch.py "$REPO/crates/hive/themes/one-light.json" <one.json>    # file 25 of 104, ui 7 of 56
```

`file` counts every colour value of the theme file; `ui` only the opaque colours that paint the interface
(no terminal palette, no colour-blind diff set). Add `--list` for every value with Zed's keys, and
`--json tools/zedmatch.json` (once per theme) to refresh what the page's section 1 is generated from.

## Capture a look

Never the real app and never the real `claude`: the pictures come from the frontend on its mock transport,
headless. From the repository's root, after `unpack` and `bun install --frozen-lockfile`:

```
E2E_PORT=1873 ID_KEY=<key> bunx playwright test -c e2e/inventory.config.ts inventory/identity.inv.ts --workers=2 [-g "main|states"]
```

`ID_KEY` is a folder of `dir/` (`today`, `a`, `b`, `d`, `r`, ...); the pictures go to
`<root>/identity/img/<key>/<scene>-<dark|light>.webp`. `ID_SRC` and `ID_OUT` override the two folders. For
`r`, run `python3 dir/r/make.py r` first. The other `identity-*.inv.ts` specs hold the scenes of section 6
(components, type, themes, the tab bar); run them the same way, or all of them with
`sh tools/final-r.sh "$REPO" 1873`.

## Rebuild the page

```
cd <root>/identity-src
python3 gen_diag.py            # a section's generator, when its inputs changed (each gen_*.py names its part)
python3 build.py               # writes <root>/identity/index.html
python3 tools/publish.py check # every local file exists, nothing external loads by itself
python3 tools/publish.py copy "$REPO"   # the page into docs/review/design/identity/
python3 tools/publish.py src "$REPO"    # this folder (after copy, which empties the page's folder first)
```

`src` must run while the capture specs are still in `e2e/inventory/`: it takes them from there. `src --parts`
also keeps the parts of the page that a script writes (about 1 MB more; `index.html` already holds their text).

The redraw of Zed's window in section 1.1 is `python3 gen_diag.py redraw <folder>`, then
`node tools/shot.mjs <folder>/zed-redraw-dark.html <root>/identity/img/diag/zed-redraw-dark.png 1440 900 "" 1 dark`
(and the same for light). It is painted with the values `zedmatch.py --json` stored and needs the app's
fonts only while rendering.

# Direction forks: the contract (33.2)

You are a fork of the design director. You own ONE direction (A, B or C) end to end: its section of
the page, its theme pair, its prototype style sheet and its pictures. The director owns the summary,
the diagnosis, the principles, the logo section, the comparison and the questions.

ROOT = @ROOT@
WT   = @WT@

## What you may write (nothing else)
- `ROOT/identity-src/dir/<key>/`      theme.json, style.css, patch.js, anything of your own (scripts, drafts)
- `ROOT/identity-src/parts/<NN>-dir-<key>.html`   your section (A: 50-dir-a.html, B: 60-dir-b.html, C: 70-dir-c.html)
- `ROOT/identity-src/css/dir-<key>.css`           your page CSS, EVERY selector scoped under `#a ` / `#b ` / `#c `
- `ROOT/identity/img/<key>/`           your pictures; `ROOT/identity/fonts/` your font files (OFL only)
- an optional extra capture spec `WT/e2e/inventory/identity-<key>.inv.ts` (copy of identity.inv.ts) if you need
  scenes of your own. NEVER edit `identity.inv.ts`, `shots.ts`, anything under `WT/src`, `WT/docs`, or git state.
  No `git add/commit/switch/stash`. No `bun add`. No `open`, no headed browser, never the Hive app or `claude`.

## Tools
- Pictures of the app with your look (headless WebKit, mock transport, 1440×900, lossless WebP):
  `cd WT && E2E_PORT=<port> ID_KEY=<key> bunx playwright test -c e2e/inventory.config.ts inventory/identity.inv.ts --workers=3 [-g "main|states"]`
  ports: A 1874, B 1875, C 1876 (never 1873: the director's). Scenes: main (+ main-sidebar, main-tabs), states
  (+ states-window), diff, settings (+ settings-agents), switcher (+ switcher-crop), empty, dialog (+ dialog-crop),
  palette, menu (context menu + a toast). Output: `ROOT/identity/img/<key>/<scene>-<dark|light>.webp`.
  Today's pictures (the "before"): `ROOT/identity/img/today/<scene>-<dark|light>.webp` (same names, same size).
  It reads `dir/<key>/theme.json` `{ "dark": { "vars": {"--bg": "#..."}, "terminal": {"background": "#...", "red": ...}, "font_family": "..." }, "light": {...} }`
  (vars: hex colours, px sizes and font families only — the app drops any value with `(`; put `rgba()`/`var()` in style.css),
  `dir/<key>/style.css` (injected after the theme; `[data-appearance=dark|light]` on `:root` tells the theme; use
  `:root:root{}` to beat the theme's variables) and `dir/<key>/patch.js` (a function BODY run in the page before each
  picture with `scene` and `appearance`: swap the state icons' SVG, insert an element, move a node. Make it idempotent).
  Class names: read `WT/src/styles.css` and the components under `WT/src/shell/` (Sidebar.tsx, TitleBar.tsx,
  StatusBar.tsx, icons.tsx `StateIcon`: `.state-icon[data-state=working|with_subagents|waiting_permission|waiting_plan|
  waiting_answer|waiting_you|error|idle|ended]`, `.tree-row.project|worktree|agent|subagent`, `.tab`, `.terminals > .bar`,
  `header.titlebar`, `footer.statusbar`, `.dialog`, `.primary`, `.secondary`, `.ghost`).
- Fonts: `python3 ROOT/identity-src/tools/fontface.py data "<Family>" <file.woff2> "<weights>"` → an @font-face with the
  font embedded, for style.css; `... url ...` copies the file into `identity/fonts/` and prints the rule for your page CSS.
  Downloaded OFL packages: `ROOT/dl/fonts/<package>/package/files/*.woff2` (+ `LICENSE`).
- Colours: `python3 ROOT/identity-src/tools/ok.py --on '<surfaces>' L C H …` (OKLCH → hex + contrast), `--fit <ratio> '<surfaces>' C H`.
- Floors: `python3 ROOT/identity-src/tools/contrast.py dir/<key>/theme.json` lists every failing pair (0 is the bar:
  text ≥ 4.5, icons/focus ≥ 3, every ANSI colour ≥ 4.5 on the terminal background, syntax ≥ 4.5 on `--bg`);
  `--html` prints the tables for your section (paste them; they use the page's classes).
- A picture of a local page or of your section: `cd WT && node ROOT/identity-src/tools/shot.mjs <file|url> <out.png> <w> <h> [selector|full] [scale] [dark|light]`
  e.g. your section: `node …/shot.mjs ROOT/identity/index.html /…/dir/<key>/sec.png 1440 900 "#a" 1`. READ your pictures.
- Rebuild the page (atomic, safe to run at any time): `python3 ROOT/identity-src/build.py`.
  A part whose first line is `<!-- status: wip -->` shows "em preparação…"; `<!-- status: ok -->` when finished.
- Marks (the director's): `ROOT/identity-src/logo/marks.json` → `{key: {svg: "<inner SVG, viewBox 0 0 96 96, fill=currentColor, highlight=var(--hl)>"}}`;
  yours: A `anel`, B `hsinal`, C `hcaixas`. Use it for the title bar's logo and empty states of your mock-ups.

## Page components you can use (already in base.css / base.js)
- Before/after slider (today on the left, your direction on the right; same-size pictures):
  ```html
  <div class="ba"><img src="img/a/main-dark.webp" alt="…" loading="lazy">
    <div class="ba-top"><img src="img/today/main-dark.webp" alt="" loading="lazy"></div>
    <div class="ba-line"></div><div class="ba-knob">⇆</div><span class="ba-tag l">hoje</span><span class="ba-tag r">Direção A</span>
    <input type="range" min="0" max="100" value="50" aria-label="Compare hoje e a Direção A"></div>
  <p class="ba-cap"><span>Janela principal…</span><a href="img/a/main-dark.webp" data-zoom-href="img/a/main-dark.webp" data-cap="…">ampliar</a></p>
  ```
- Dark/light switch for a block: `<div class="seg" data-target="#a-shots" data-attr="mode"><button data-value="dark" aria-pressed="true">Escuro</button><button data-value="light" aria-pressed="false">Claro</button></div>`
  sets `data-mode` on the target and swaps every `<img data-src-dark data-src-light>` inside it.
- `figure.shot` (zoom on click), `.grid.g2/.g3/.g4`, `.card`, `.note`, `.tablewrap > table` (`td.n` numbers, `td.bad`),
  `.swatches > .sw` (`<div class="sw"><i style="background:#…"></i><b>nome</b><span>#hex · 7.2:1</span></div>`), `.chip`,
  `.menubar.light|.dark` (a menu bar strip), `.dockwrap > .dock`, `h3`, `h4`, `p.sub`, `.kicker`, `.toolbar`.
- Live specimens: plain HTML/CSS inside your section, scoped (`#a .spec[data-mode=dark]{--bg:…}`), animated with CSS only,
  honouring `@media (prefers-reduced-motion: reduce)`. No external request, no CDN, no script but tiny inline handlers if needed
  (prefer the `.seg` switch).

## Your section, in this order (same headings in the three directions, so they compare)
1. Header: `<header class="dirhead"><span class="letter">A</span><div><span class="num">4A</span><h2>name</h2><p class="sub">one-line idea</p></div></header>`,
   then "Em uma olhada" (3–5 bullets), the principle it leans on, and what a person sees in the first second.
2. **Telas** — the key screens with before/after sliders and one dark/light switch: main window, the agents' states,
   Diff, Settings, the space switcher, empty state, a dialog, the command palette (+ menu/toast). Label a static mock-up as such.
3. **Tema** — the default theme pair (name them): swatches of surfaces, text levels, accent (and exactly where it appears),
   states, git/diff, syntax palette, terminal ANSI 16; the contrast tables (`contrast.py --html`, 0 failing pairs) and the
   colour-blind table; a terminal and a code specimen.
4. **Tipografia** — UI + mono pairing, licence named and its source, specimen at real UI sizes (11–15 px rows, tabular
   numerals, 0O 1lI), what the terminal/code font does.
5. **Forma e ícones** — radii, borders vs elevation, density, the signature shape; icon style and weight; ~12 core icons
   drawn in the direction's style (agent, worktree, branch, terminal, diff, files, panel left/right, bell, settings, play, search…).
6. **Estados dos agentes** — LIVE: working / with subagents / waiting for permission / plan / answer / waiting for you /
   error / idle / ended as shape + colour + motion, in a tree row, a tab, the status bar, the menu bar icon, a notification.
7. **Movimento** — timings and easings (table), what animates, what never does, reduced motion.
8. **Componentes** — LIVE: button (primary/secondary/ghost/danger, focus), input, select, menu, dialog, toast, tooltip,
   tabs, tree row, empty state, checkbox/switch; a dark/light switch.
9. **O que fica do Zed, o que sai** — and what the theme file (28.16) can still override vs. what is fixed identity;
   #35's shortcuts untouched; every decision of `docs/hive.md` or pattern of the prototype it moves as "muda #N".
10. **Custo e riscos** — components to build or restyle per pass (33.3 chrome, 33.4 tabs/terminals, 33.5 editor/diff,
    33.6 panel, 33.7 dialogs/palette/menus/toasts, 33.8 settings, 33.9 themes), rough points, risks.

## The bar
- Text in Portuguese (pt-BR), plain, short sentences, a gloss for any jargon. UI text inside mock-ups stays English (#34).
- After the first pass of the screens, READ the pictures and ask: "would anyone mistake this for Zed, or for a template?"
  If yes, redo. Check alignment, rhythm and contrast in the pictures, not only the numbers.
- Do not converge on the other directions: keep to your brief's palette, type, shape and state language.
- Keep every intermediate version of your part rendering (run build.py after each step). First visible version
  (header + palette + type + first sliders) within ~45 minutes; finished and reported by the time in your prompt.
- Final report (≤ 25 lines): what is done, what is not, the "muda #N" list, cost in points per pass, risks, files.

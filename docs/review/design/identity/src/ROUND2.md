# 33.2, round 2 (after the independent review) — the director's brief

Deadline: **22:15 (-03) hard stop** for every fork: by then your part renders, your pictures exist, you report
(<= 20 lines: what you decided and why, what you captured, what you could not do, which `docs/hive.md` decision or
prototype pattern each piece moves, your cost estimate in points per pass 33.3-33.9). The director integrates after.
Check the clock with `date +%H:%M` often. Shallow is the failure; unfinished-but-true is acceptable: say what is not done.

The review is `@ROOT@/review-33.2.md` (I1-I9). The director verified it by eye:
it is right. The recommended mix was **assembled, not designed**: D's sheet with A's glyphs pasted in. It reads as the
stock template (neutral graphite, hairlines, 6-10 px radii, Inter + Geist Mono, inverted white primary button, centred
card dialog, icon + title + text + button empty state). The human threw C out for looking "100% feito por IA"; the
template look is the other form of the same failure. "Moderno" must not mean "template".

## The recommended direction is now a designed thing: "R" (page name: "A recomendada", key `r`)

Kept from D: the inset pane on a frame, graphite at today's lightness (`--bar` #1b1c1c frame, `--bg` #282829 pane),
no accent hue, amber only when an agent needs you, red only for an agent's error.
Kept from the human's feedback: A was liked; the Anel is the provisional logo; restraint after C.

### Three details that recur, each with a job (nothing else recurs)

1. **The plain line** (`.r-fact`, "a linha de fato"). One mono line that states the fact in the service's own terms:
   path, branch, config key, command, time. Foot of a dialog (what will exist on disk), under a Settings row's label
   (its real config key), in a toast (what happened, where), in a state's tooltip (since when, waiting for what), at the
   top of a context menu (what you clicked), on the disconnected screen (socket, since when). Why it is Hive's: Hive
   observes and reports; its user is a developer who will grep the line. A template explains in grey helper prose.
   **Only real facts**: read the app (`src/`, `crates/hive`) and use real keys, paths and words; if a fact does not
   exist, the line is absent. Never invent a config key.
2. **Frame and pane.** The frame (`--bar`) is where Hive speaks; the pane (`--bg`) is where the work is. A floating
   thing is a **small pane**: pane surface, pane radius logic, no heavy border. The scrim is the **frame's colour**
   (so with a dialog open the window goes to the frame's tone and the dialog is the only lit pane), never black.
   Inside a floating pane, the strip where Hive states a fact or offers the actions is frame-coloured (`.r-strip`).
3. **The state cell leads.** Anything about an agent starts with that agent's state cell in the same slot: tree row,
   tab, toast, inbox line, palette and switcher result, context-menu header. Nothing else gets a leading icon there:
   no decorative pictogram on menu items, toasts, dialog titles or empty screens.

### Rules that follow
- **Forms are key-value rows** (name left, value right, a hairline between rows), in dialogs and in Settings alike:
  not labels stacked over full-width boxes.
- **Every action shows its key** (`.r-key`), from `docs/hive.md` #35 only (shortcuts are untouched; do not invent keys;
  Enter and Esc in dialogs are fine).
- **The primary action** is not inverted white, not amber, not an accent hue. Hierarchy by weight, outline and the key
  cap. It must still be obviously the default (text >= 4.5:1, boundary >= 3:1).
- Radii: controls 3-4 px, floating panes 6 px, the pane 10 px (already in `theme.tokens.json`). Hairlines only inside
  lists and tables; big divisions are surface steps (frame, pane, raised).
- Amber and red never appear on Hive's own chrome. A destructive action is ink plus a confirm, not red.
- Motion (P6): only what changed state or what the person triggered; 140 ms; nothing spins for decoration; everything
  stops under reduced motion.
- 33.19 floors on every surface, dark and light: text >= 4.5:1, icons, glyphs and focus ring >= 3:1. Run
  `python3 tools/contrast.py` on what you add (read its header for the usage).

### The test every piece must pass (the page's "feito por IA" test, now with both halves)
Over-design tells: a concept on every element, a pictogram for everything, glow, gradient, decorative motion,
metaphor in the words. Template tells: neutral graphite plus hairlines as the whole idea, Inter/Geist by default,
inverted white primary, pill tabs, the centred card with stacked labels, the icon-title-text-button empty state, the
corner card toast with an icon and an X, an icon on every menu row, uppercase letter-spaced micro labels, badge pills.
For **each** component you design, your part says in one or two plain sentences: **what is specifically Hive's** (the
decision about structure or hierarchy, tied to what Hive is) and **why it is not a template default**. If you cannot
say it, the piece is not designed yet. Also say what you left stock on purpose and why.

## Mechanics (same as round 1, see `FORK-GUIDE.md` and a finished part such as `parts/75-dir-d.html`)

- Sources: `@ROOT@/identity-src` (below: `SRC`). Page: `identity/index.html`,
  built by `python3 SRC/build.py` (atomic; run it whenever your part changes).
- R's sheet is layered: `SRC/dir/r/make.py` (read its docstring). **You own only your layer files** (`NN-<you>.css`,
  `NN-<you>.js`, `theme.<you>.json`). Work in your own key: `python3 make.py r-<you> 05-tokens <your layer>` writes
  `dir/r-<you>/`; capture with `ID_KEY=r-<you>` into `identity/img/r-<you>/` and look at your pictures yourself
  (Read the .webp). The director composes the final `r` from every layer and captures it at the end, so scope your
  selectors and do not depend on another layer. `05-tokens.css` (`.r-fact`, `.r-key`, `.r-strip`) is shared: use, don't edit.
- Capture: `cd <worktree> && E2E_PORT=<your port> ID_KEY=<key> bunx playwright test -c e2e/inventory.config.ts inventory/<spec> --workers=2 [-g "<scene>"]`
  (worktree: `@WT@`). New scenes go in
  **your own spec file** `e2e/inventory/identity-<you>.inv.ts` (copy `identity.inv.ts`, keep its helpers unchanged,
  delete its scenes, add yours; your scenes must work with any `ID_KEY`). Only fork S edits `identity.inv.ts` itself.
  These spec files are scratch: never `git add` anything. If CSS and the DOM patch cannot show an idea, you may patch
  the app's source **in the worktree, uncommitted, and revert it before you report** (`git status --short` must show
  only untracked `e2e/inventory/identity*.inv.ts`), or draw the piece as a static HTML figure and **label it "desenho,
  não captura"**.
- Your page part: `SRC/parts/r/NN-<you>.html` (first line `<!-- status: wip -->`, then `ok`), your styles in
  `SRC/css/r-<you>.css` with every class prefixed `r<you>-`. pt-BR, plain short sentences, no jargon, no metaphors;
  UI text inside pictures stays English. Reference final pictures as `img/r/<scene>-<dark|light>.webp` (they will
  exist after the director's final capture; until then your part may show broken images for those) and your own static
  drawings as `img/r/<you>-<name>.(svg|png|webp)` written straight into `identity/img/r/`. Dark and light of everything,
  with today's beside it where a "before" exists (`img/today/...`). Captions say exactly what is in the picture: count.
- Each part ends with: "O que muda" (each `docs/hive.md` decision or prototype pattern it moves, as `muda #N` with the
  line you read, or "nenhuma"), "Custo" (points per pass 33.3-33.9, derived: list the pieces), "Não verificado".
- Never: open anything on the human's screen (headless only, no `open`, no headed browser), launch the Hive app or
  the real `claude`, add a dependency, commit, push, touch `docs/hive.md`, `docs/prototype/`, the main checkout or
  another fork's files, put the human's name or project details in a web request, spawn sub-agents. Stop only
  processes you started, by pid; leave no dev server running when you report.
- Ports: S 1873, K1 1874, K2 1875, T 1876, AB 1877, DD 1878 (the director: 1879). L and Z need no dev server.

## Order between forks
- S makes the `states` scene of `e2e/inventory/identity.inv.ts` show **all nine states** first, then writes the empty
  file `SRC/SPEC-READY`. AB, DD and T wait for that file before they capture any `states` picture (do other work first).
- AB fixes the swapped columns of `tools/contrast.py --html` first, then writes `SRC/CONTRAST-FIXED`. DD waits for it
  before pasting tables again.
- In the final sheet the states layer (`10-states.js`) runs first and again last: a layer that needs a state cell
  inserts `<svg class="state-icon" data-state="<state>" width="14" height="14"></svg>` and S's layer draws it.

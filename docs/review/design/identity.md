# 33.2 — Hive's visual identity (proposal)

The human's review page is `docs/review/design/identity/index.html` (Portuguese, self-contained: open the
file in a browser). This file is the complete English record of what the page says and of what is left to
do. Nothing here is applied to the product: 33.2 wrote no product code. The human picks; passes 33.3–33.9
implement the pick. The sources that made the page are in `identity/src/` (see its `README.md`).

**Status (2026-12-20, end of the second round).** These files are **not committed**: the human asked that
nothing more be committed for now and decides at the checkpoint what enters the repository. The first
version is commit `37a330cd`. `TODO.md` is not ticked.

What the human has said so far, in order (all on 2026-12-20):

- The logo: **option A of the logo sheet** (called "the Anel" on the page) is the provisional pick.
- Direction A ("Favo") was liked; its green tonality was not (it is neutral now).
- **Direction C was discarded for good** ("a originalidade se sobressaiu e ficou horrível, e ficou com um
  design 100% feito por IA").
- Direction D: **"Moderna, mas genérica"** — the right path, but dialogs, menus, Settings and empty
  screens need a design that is Hive's, not only new colours.
- "Gostei dos ícones de estado do agente do Favo; gostei do design do Moderno, mas para as abas de agentes
  abertos gosto mais do estilo do Favo."
- **"Estado da árvore recomendado aprovado já"** (21:34), confirmed with a screenshot of the tree:
  "esse foi aprovado, foi o que você me recomendou". **The state family of the recommended tree is
  approved** (section 5.1).
- The recommended tabs: "a tab aberta e o fundo (atrás da tab) são da mesma cor, não tem destaque; isso é
  algo que já foi resolvido no Hive atual." Fixed (section 5.2).
- The recommended side panel, which had a "Files ×" tab standing on it: "Isso para mim não faz sentido, a tab para
  a sidebar." Fixed, and then: **"aprovo a nova versão"**. **The side panel's new header is approved**
  (section 5.2).
- The recommended toast: "quero que o toast seja melhorado também, sem cara de IA, ficou ruim da forma atual."
  Redesigned (section 5.3).
- "Não commite o arquivo por enquanto."

Still the human's to decide: section 7.

## 1. Diagnosis

- **Today Hive is Zed with other content.** 60 of the 104 colour values in Hive's One Dark theme file are
  exactly a value of Zed's One Dark (`assets/themes/one/one.json`); 25 of 104 in One Light. Counting only
  the opaque colours that paint the interface: 38 of 57 (7 of 56 in One Light). `src/tools/zedmatch.py`
  prints both counts and the lists. The UI font is IBM Plex Sans (Zed's UI font); Hive Mono is IBM Plex
  Mono with ligatures, the same recipe as Zed's buffer font. The title bar, the flat rectangular tabs split
  by 1 px rules, menus, the picker, hover and selection fills, the status bar and the density are the same
  construction. The page shows this side by side with a **redraw** of Zed's window made from Zed's public
  theme values (not a capture; Zed's own screenshots are linked, not copied).
- **The rest is stock.** 33.1 listed 91 items that look like a stock component, in fifteen kinds. None was
  designed from what Hive is.
- **Open territory** (thirteen tools studied): colour reserved for agent state on a neutral chrome; states
  told apart by shape as well as colour; "who needs me now" as the main view. Taken: near-black + indigo +
  Inter (Linear), warm neutrals + orange or clay (Claude, Cursor, Conductor), mono headings with square
  corners (Warp), and hexagon logos and honeycomb patterns.
- **The logo today** (seven cells, one lit) carries the right idea but is one more honeycomb and turns to
  mush at 16 px. The menu bar icon is a different drawing (a hexagon outline) whose state shows by colour
  alone (18.5).
- Today's built-in themes fail 72 pairs of the 33.19 contrast floors.

## 2. Principles

Personality: attentive, calm, precise, discreet — "it watches, it does not pilot".

1. **Attention is the product.** "Who needs me now?" is answered in under a second on any screen.
2. **The states are the signature.** Each agent state has its own shape, the same everywhere. Never by
   colour alone and never by a small inner mark alone: the silhouette changes. At 11 px the group reads
   (working, idle, needs you, error, ended). No state can be taken for the logo.
3. **Amber is you.** One colour family is reserved for "your turn". Nothing else is amber: no button (an
   amber button reads as a warning), no decoration.
4. **Observe, don't command.** The terminal and the code are the agents' work; no decoration there.
5. **Many at once, at a glance.** Density stays; numbers align; long names survive; the time is never cut.
6. **Motion only with meaning.** Only what changed state, or what you triggered, moves.

**The test "does it look made by AI?"** came from the human's review and has two halves. *Over-design*
(direction C's failure): a concept on every element, a pictogram for everything, glow, gradient,
decorative motion, metaphor in the words. *The stock template* (found by the independent review in D and
in the first recommendation, and confirmed by the human's "moderna, mas genérica"): neutral graphite plus
hairlines as the whole idea, Inter or Geist by default, an inverted white primary button, pill tabs,
6–10 px radii on everything, the centred card dialog with stacked labels, the icon-title-text-button empty
state, the corner card toast, an icon on every menu row. Passing means being able to say, for each piece,
what is specifically Hive's and why it is not the template's default. Each direction carries its table of
this test.

**Two rules added by the human's corrections of the recommended direction:**

- Before changing anything today's Hive already solves, check how today's app solves it and do not regress
  it (from the tab correction). The recommended direction carries a table of this check (section 5.7).
- A visual form means the same thing everywhere in the app: a tab only where there are tabs (from the side
  panel correction). Section 5.2 has the table of forms and their one meaning.

## 3. Logo

Sixteen mark concepts were drawn (the sheet is on the page). **Option A of that sheet ("the Anel")** is
the human's provisional pick; the page always names it "Opção A (o Anel)" and shows it beside its name in
the questions. The review found that, as drawn (six equal detached dashes on a ring, one brighter), it was
one frame of a loading spinner, and that the page broke its own rule ("always with the lit wall"). It was
fixed, not dropped:

- **The drawing.** Five walls joined into one angular piece with hexagon corners; the sixth detached at the
  upper right, flush. One drawing from 24 px up, an optical cut for 20 px and below. Tried and dropped,
  each shown: ajar (under 1 px at 16 px), round joins, radial slits. Beside three spinner shapes at 16 and
  18 px it no longer reads as one. Stated limit: at 12–14 px in one colour it is a hexagon with a notch,
  so the mark is not used below 16 px.
- **The rule, one sentence:** the mark is always the whole cell, five walls joined and the sixth apart,
  and the sixth wall never disappears nor is dimmer than the rest: amber where the mark has colour (app
  icon, About), the same colour as the rest where the mark is one colour (menu bar).
- **Inside the window the mark does not appear**: it leaves the title bar and the empty screen. The
  pictures of A, B, D and the recommended direction were captured again without it.
- **Menu bar.** The whole mark takes the state's colour, which is today's rule: **18.5 is not moved**;
  only the drawing changes (30.11). Lighting only the sixth wall was tested and fails at 1x (about 5×2
  px). The state reads by colour alone there, as today. "Service not running" is the whole mark dimmed.
  The alternative that changes shape (the state cells in the menu bar) is drawn and not recommended.
- **Dock at true scale** (the shape inset at 824/1024) at 64, 32 and 16 px among neutral stand-ins (other
  apps' artwork cannot go in the repository); 32 px and below use the small cut with the mark at 70%.
- **Motion.** The mark never spins. The only motion is the wall lighting once (140 ms).
- H-sinal stays as an alternative; "H de caixas", drawn for the discarded C, is only in the sheet.
- The look-alike table is a visual comparison, **not legal clearance**. Changing the logo follows 18.44's
  procedure. Cost: about 5 points (menu bar icon 2 and title bar/About 1, in 33.3; the app icon 2, as its
  own task).

The human has not answered yet whether the fixed drawing stays (question 4).

## 4. The reference directions (A, B, D)

They stay on the page as reference, each shortened to its head and screens with the rest behind a click.
All obey the principles, keep the #35 shortcuts and touch no behaviour. Each has its own default theme
pair ("Hive Dark" / "Hive Light") with 0 pairs below the 33.19 floors (`src/tools/contrast.py`), its type
(SIL OFL 1.1 fonts only), its agent-state family and screens in dark and light beside today's. Every
`states` picture shows **all nine states for real** (error and ended included), in the tree and in a
window.

| | A · Favo | B · Sinal | D · Moderna |
|---|---|---|---|
| Idea | Today's Hive with a colour, a type and states of its own | The interface has no colour; colour belongs to the agents | Restraint only: nothing calls attention except an agent that needs you |
| Construction | Today's | Today's, square corners, a row of states in the title bar | Work area as an inset pane |
| States | Cells with a pictogram inside, seven colours | Seven silhouettes, seven colours | Discs and rings, three colours |
| Components | A skin | A skin | A skin |
| UI type | Atkinson Hyperlegible Next | Instrument Sans (width 90) | Inter (+ Geist Mono, optional) |
| Cost | 18 points (12–20) | about 24 | 22 (16–24) |
| The AI test | One over-design tell left: pictograms in cells, a blob at 1x | The most exposed to the template half | Fails the template half: 8 of 11 tells |
| What the recommended direction takes | The tab style, and the type | Nothing (its row of states is the first piece to test later) | The base |

Fixes of this round in A, B and D:

- **A:** the primary button is neutral (the amber one read as a warning); the light scrim is a neutral
  grey; the state's name and the time are never cut (the activity gives way; at 264 px "ctx" drops from
  the two longest rows); its risks say plainly that pictograms in cells blob at 1x and that it is today's
  window, darker.
- **B:** the 2 px tab line appears only when that tab's agent calls you or failed (it read as "active
  tab"); "2 need you" left the title row (the bell keeps the count); the version is set in the mono face.
- **D:** its decision list is complete; the template risk is its first risk; the time is never cut; D's
  sheet no longer depends on variables only its own themes define.
- The contrast tables had two columns misplaced in the four "Diff (texto)" rows: fixed in
  `contrast.py --html` and pasted again. All 576 pairs were, and are, above their floors.
- A's tonality comparison keeps the first round's pictures; the five variants' theme files were lost in
  this round (overwritten by a rebuild on the already-neutral A, the director's mistake) and only the
  recipe (`src/dir/tone.py`) remains.
- **Direction C ("Apiário")** is one collapsed note and is not compared or recommended.

## 5. The recommended combination (R)

**Moderna (D) as the base, the state family the human approved, Favo's (A's) tab style, and components
with a structure of their own.** The first recommendation was D's style sheet with A's state drawings
pasted in; the review was right that it was assembled, not designed, read as the stock template, and that
in the tree "working", "with subagents" and "idle" were the same grey hexagon with a small inner mark.

Why it is one thing: one figure only (the six-sided cell is the agents' shape and the logo's); one colour
rule (the frame, buttons, menus and dialogs have no colour; amber means "an agent needs you", red "an
agent failed"; the other colours in the window are git's and the terminal's); frame and pane (the darker
frame is where Hive speaks, the pane is where the work is, and the active tab is the pane's ear); one UI
face.

### 5.1 The agent states — APPROVED BY THE HUMAN ON 2026-12-20

Picture: `identity/img/r/approved-states-dark.webp` (and `-light`): the tree with nine agents, one in each
state, and five subagent lines. **Frozen**: shapes, the three colours and sizes are those of that picture;
from here the family is only carried, unchanged, to the other places.

- **The family.** The cell with mass as the variable (the more ink, the more it is blocked on you):
  idle is a thin empty cell, dim; working a cell with a solid core (it breathes); with subagents the same
  cell with three small cores; waiting for you half a cell of amber; permission, plan and answer a solid
  amber cell with a bar, two lines or "?"; error a red cell broken in four by a cross; ended a grey dash.
- **Three colours** in the Hive themes: neutral (working, with subagents, idle, ended), amber (permission,
  plan, answer, waiting for you), red (error). Dark / light values: working and subagents `#dcdddf` /
  `#333436`; idle `#939496` / `#66676a`; ended `#939496` / `#6e6f72`; amber `#f9b434` / fill `#f5af20`
  with edge `#a36a00`; red `#f66c6d` / `#cc323e`.
- **The row.** The elapsed time sits at the right end of the state's line in one column and is never cut;
  "ctx" moves to the title's line.
- **Evidence** (on the page): sheets at 14 and 11 px, 1x and 2x, on five surfaces, dark and light, in one
  grey, under simulated deuteranopia and protanopia, and blurred; lowest glyph contrast 3.04:1; 0 failing
  pairs. Limits: at 11 px the three cut-outs separate only up close; working and with subagents differ
  little, on purpose.
- **Frozen files** (unchanged since 20:58:55 on 2026-12-20; sha256 prefixes): `src/dir/r/10-states.css`
  `cc90f1e0387c98d6`, `10-states.js` `6a879e52bbc2efdc`, `theme.states.json` `a8d6655fa57efa25`. The tree
  captured at 21:31 (the one on the page when the human approved) and the final capture (21:39) are
  identical pixel for pixel, dark and light (`src/dir/r/colours/diff.mjs`: 0 differing boxes).
- **What the approval moves in `docs/hive.md`** (the human updates that file): the state mapping's
  colours (working blue, with subagents purple and idle green become neutral in the Hive themes; "waiting
  for you" orange shares the requests' amber and differs by shape); #54 (the nine states are our own
  drawings); #52 in form only (the time's position). "The three yellows differ by icon" is kept.
- **Carried unchanged to:** the tabs, the bell list, the header strip of an agent
  tab's menu, the palette, the legend on the empty screen, and the menu bar icon (the whole mark in the
  most urgent state's colour, today's rule 18.5: neutral while agents only work, amber when one needs
  you, red on error — drawn, not captured). The title bar has only the bell's count (amber when an agent
  waits); the status bar shows no agent state today and none is added; macOS notifications were not
  designed. No toast is about an agent today; if one ever is, the cell leads it (drawn only).
- **One confirmation asked** (question 2): the approval was given on the tree; under it the menu bar icon
  is no longer blue while agents only work.
- **The alternative that was not chosen** is kept collapsed on the page: Favo's icons, and one colour per
  state, shown on the same base with the four combinations side by side (the human had asked to see the
  two colour rules before deciding).

### 5.2 Tabs: Favo's style, with the fix the human asked for

The active tab is a piece of the pane, on the pane's surface and joined to it; the strip, the inactive
tabs and the gaps between panes are on the frame's darker surface; inactive text is quieter; an agent's
state leads its tab. Tabs exist only in the work area (the open agents, terminals and files).

The human found that in the recommended window the open tab and the strip behind it were the same colour.
Today's Hive already solves this: its strip is one surface (`--panel`) and its active tab another (`--bg`,
the terminal's). Luminance contrast between strip and active tab, measured on the captures:

| | Today | Before the fix | After the fix |
|---|---|---|---|
| Dark | `#2f343e` → `#282c33`: 1.12:1 | `#282829` → `#282829`: 1.00:1 | `#1b1c1c` → `#282829`: 1.16:1 |
| Light | `#e6e6e3` → `#f0f0ee`: 1.10:1 | `#fdfdfe` → `#fdfdfe`: 1.00:1 | `#f0f0f1` → `#fdfdfe`: 1.12:1 |

The page shows today, before and after at 1:1, dark and light, for: two agent tabs; the active tab being
the agent that needs you; one tab only; seven tabs with long titles. The fix is the layer
`src/dir/r/60-tabs.css`. Not captured: pinned, preview, badge, dirty-file and progress tabs, and
drag; they must be checked one by one before 33.4 implements the tabs.

**A tab only where there are tabs — the side panel's header is APPROVED BY THE HUMAN ON 2026-12-20**
("aprovo a nova versão", on the page's today / rejected / new comparison). Picture:
`identity/img/r/approved-side-main-dark.webp` (and `-light`), the whole window as it was on the page when
the human approved. **Frozen**: the view's name as a title inside the panel's own surface, the × at the
right end, the worktree line below, no tab; `src/dir/r/62-forms.css`, sha256 prefix `9f1908ac84cb824c`.
Every picture of the recommended direction uses it. The Settings header in the same file follows the same
drawing and has not been seen by the human yet.

The first recommended version gave the side panel an ear ("Files ×")
and the Settings view another ("Settings"). The human rejected the first: the side panel is not a tabbed
area, it shows one view at a time, chosen on the rail (25.3), so a tab with a close × there says something
false. Both ears are gone (`src/dir/r/62-forms.css`). The side panel is one pane with a plain header, which
is today's logic: the view's name as a title at the left, on the panel's own surface; today's close control
at the right end; the worktree line below; the pane's top edge level with the tops of the tabs beside it.
Settings got the same header without a close control. A, B and D never had the ear (checked on their
captures). The page shows today, the rejected ear and the new header at 1:1, dark and light.

| Form | Its one meaning | Where it appears | Where it must not |
|---|---|---|---|
| Tab (the pane's ear) | One of several open things side by side; its × closes that one | Agents, terminals and files open in the work area | Side panel, Settings, dialogs |
| Six-sided cell | An agent's state | Tree, tabs, bell list, toasts about an agent, an agent tab's menu, the empty screen's legend | Buttons, bullets, decoration |
| Amber | An agent needs you | Cells, the bell's count, the outline of the split half that asks permission | Buttons, links, focus, notices not about an agent |
| Key cap | A real key (#35) | Beside the action it triggers | Labels, counters |
| Mono line | A literal fact: path, branch, config key, command | Dialog foot, Settings, an error's reason, the top of a menu | Interface sentences |
| Icon rail at the right | Which view the side panel shows | Only there | Anywhere else |

The tab row was checked by searching R's style sheets (two misuses, both removed); the other rows are the
rule from here on, and no other misuse was found in the captures of section 6.

### 5.3 Components: the answer to "genérica"

Three details recur, each with a job; nothing else recurs:

1. **The plain line.** One mono line that states the fact in the service's own terms (path, branch, config
   key, command, time): the foot of a dialog, under a Settings row's label, in a toast, in a state's
   tooltip, at the top of a context menu. Only real facts; absent when there is none.
2. **Frame and pane.** Anything floating is a small pane; the scrim is the frame's colour, so an open
   dialog is the only lit pane.
3. **The state leads.** Anything about an agent starts with its state cell in the same slot; nothing else
   gets a leading icon there.

Rules: forms are key-value rows; every action shows its key (#35, unchanged); the primary action is
neither inverted white nor amber (outline, weight, key cap); radii 3–4 / 6 / 10 px; no state colour on
Hive's own chrome (a destructive action is plain ink plus a confirmation that opens on Cancel).

Each piece is captured in the real app (mock transport, prototype sheet on top), dark and light, beside
today's:

- **Tab bar:** above; plus: only an agent's tab has something in front; under load the active tab keeps
  its name and the others shrink (today the strip scrolls); a split is one pane and one ear with two
  names.
- **Dialog:** a small pane with the project in the title and no X; key-value rows; a frame-coloured foot
  with the plain line (the folder and branch that will exist) at left and "Cancel esc" / "Create worktree
  ↩" at right. The palette opens at the same place and width.
- **Select:** up to four options are shown as segments; longer lists are a value with an up-down mark,
  and the open list is a small pane.
- **Settings:** a view of the window, not a card: sections on the frame, content in the pane under a plain
  title, the real config key under each name, the file path in the foot (moves #47's "dialog").
- **Tooltip** (a new component): the pane's surface, the menus' hairline and short shadow in both themes
  (it was frame-coloured with a shadow in light only: two rules for one piece), radius 4, no arrow, label
  plus key; on an agent's tab, its state and folder.
- **Context menu:** a strip names what was clicked (name and real path; an agent's tab gets its state
  first); rows are text only (reverses the human's own icon pass 7.7; the version with icons is captured
  beside it).
- **Bell list:** "N pending" and the key for "next pending"; pending rows follow the tree row's grammar.
  Checked against the same list of tells as the toast; nothing changed. Weak point: the history rows show
  the agent's current cell, not the one it had when it called.
- **One family:** menu, bell list, toast and tooltip share surface, hairline, radius (6; tooltip 4), shadow
  and 13 px type (tooltip 12).
- **Toast: redesigned after the human rejected the first version** (a block attached to the status bar,
  with a time stamp and a path cut from the left: "ficou ruim da forma atual"). What a toast does today
  (`src/shell/Toasts.tsx`, `store.ts`, `reduce.ts`, `UpdateSlot.tsx`): one string of kind error (stays
  until dismissed) or info (leaves after 4 s), plus the update countdown with "Not now"; at most three, the
  newest at the bottom; none is about an agent. The new one stays where 10.3 puts it (bottom-right, 12 px
  from the edge, 8 px above the status bar, 6 px between toasts) and is the same object as a menu, as
  10.3 already says: 360 px wide, the pane's surface, 1 px hairline, radius 6, the menu's shadow, 13/18
  text, left-aligned, selectable. An error is a title in weight 600 with the system's literal reason below
  in 12/17 mono (paths break after a slash); a confirmation is one paragraph in normal weight; the action
  is a small outlined button with no key cap ("Not now" has no key); the × is today's 22 px control. No
  stripe, icon, tint, time stamp or state colour. Motion: in 140 ms (opacity and a 4 px rise), out 120 ms
  (opacity), reduced motion opacity only. Stated weak point: alone and from afar an error does not shout;
  the smallest fix (the title in the theme's error colour) is offered as a non-default alternative because
  it breaks "red is only an agent's". If a toast is ever about an agent, the approved state cell leads it
  (a drawing, labelled: no such toast exists today). The page shows today, the rejected one and the new
  one side by side, dark and light, single, stacked and with 33.1's longest messages, and a live specimen.
  Needs `Notice` to carry the detail apart from the message (frontend only).
- **No project:** no mark; the action with its key and a legend of the nine states (changes prototype
  screen 1e).
- **Worktree with no terminal:** five facts from the store and "New terminal".
- **Disconnected:** what ended (terminals end with the local service, #18), what is kept (conversations,
  by Claude Code), and "Reconnect"; the remote-service variant (26.15) is described, not drawn.

### 5.4 Type

Measured in the real agent row (198 px, 13 px) on six faces. Atkinson Hyperlegible Next (A's face) is the
only one that tells `I` from `l` (0.87; Inter 0.08, Instrument Sans 0.09) with a slashed zero and that is
not another brand's face; twenty long names take 1.7% less width than in IBM Plex Sans and 8.7% less than
in Inter (31.4 characters survive before the cut; Plex 30.4, Inter 28.6). IBM Plex Sans ties it on
identifiers and leaves only because it is Zed's face. The mono stays as today: Geist Mono has the same
width as Hive Mono and separates `l` from `1` worse (0.42 vs 0.64). Inter and Geist Mono leave the
proposal. Moves the last sentence of #55 only.

### 5.5 Under other themes

R and D are captured under their own pair, One Dark, One Light and a sample user theme: the main window
and the tree with all nine states. The construction, the state shapes and the components' structure hold
under every theme. Colours do not: under One Dark the states take One Dark's seven colours, and yellow is
shared with git "modified" and warnings. So the three state colours and the frame without an accent are
properties of Hive Dark and Hive Light, not of the identity; and since a theme file can also set fonts,
radii and sizes (28.16), those are factory values, not fixed. Not captured under other themes: dialogs,
Settings, menus, toasts.

### 5.6 Cost, derived per pass (a point is about one small Stage 33 task)

| Pass | What enters | Points |
|---|---|---|
| 33.3 | Theme pair as theme files, default for new installs only (3); the type, embedded with its licence (1); the approved state component everywhere in this pass (3); inset pane, tree and surface steps, i.e. what is left of D's 8 (3); logo: menu bar icon (2), leaving the title bar and About (1); the status bar's disconnected state (1.5) | 14.5 |
| 33.4 | Favo-style tabs with the fix, the strip under load, split, split focus (D had 3) | 4 |
| 33.5 | Editor, diff, reviews: as D; not redesigned in this round | 3 |
| 33.6 | Right panel views: as D; not redesigned in this round | 3 |
| 33.7 | Dialog, buttons, select, Settings as a view, tooltip (8; 6 without the tooltip); menus, bell list, toasts (4, of which 1.5 were already in D's count; the redesigned toast is 1.5, the same as the rejected one); the theme list in Settings (0.5). D had 3 | 11 |
| 33.8 | The three screens with no content (D had 0) | 2 |
| 33.9 | D's 2 (contrast re-check, reduced motion, test reference images) plus states (1), type (1), theme key reference (1), the new components' words (0.5) | 5.5 |
| | **Sum** | **43 (36–46)** |

The app icon is outside, as in every direction (2 points, 18.44's procedure). Without the new components
(the same base, the approved states, the tabs, the type and the logo): about 31. D alone is 22.

### 5.7 Checked against today's Hive

| What today's Hive already does | In the recommended combination |
|---|---|
| The active tab stands out from the strip | Fixed (5.2); the step is equal to or larger than today's |
| The side panel's header: a title and a close control, the view chosen on the rail | Fixed (5.2): the ear is gone; the same misplaced ear left Settings |
| The selected row of the tree has its own surface | Kept; states are at least 3:1 on it |
| The active tab's close button shows | Kept |
| The agent's elapsed time | Better than today: never cut |
| Focus ring on every focused control | Kept, in ink, at least 3:1 on every surface |
| Text and icon contrast | Better than today: 0 pairs below the floor (today 72) |
| Many tabs: the strip scrolls | **Changed** (the active tab keeps its name, the others shrink): the human decides (question 9) |
| Icons in menus (7.7) | **Changed** (removed): the human decides; the version with icons is captured |
| Toast (10.3) | The first version (attached to the status bar) was rejected by the human. Redesigned: today's place, width, limit, lifetimes and ×; only the stripe leaves |
| Pinned, preview, badge, dirty and progress tabs | **Not checked**: not captured |

### 5.8 The AI test on R

No over-design tell (three recurring details, cells with no drawing inside, no icons in menus, toasts or
titles, motion only on the working cell and on what you trigger). Of the template tells: graphite stays on
purpose (today's lightness) but the large divisions are surface steps, not hairlines; no Inter or Geist;
no inverted white primary; no pill tabs; no centred card dialog with stacked labels; no icon-title-text-
button empty state; the toast is a small menu-like pane in 10.3's corner with no stripe, icon, heavy shadow
or state colour, and keeps its × (10.3); menus have no icon per row.

## 6. The decisions each direction moves (one list; nothing is changed, this is a proposal)

| Decision or pattern | Today | A | B | D | R |
|---|---|---|---|---|---|
| #23, #32 default theme and visual language | One Dark, Zed's language | moves: Hive Dark/Light become the default pair; One Dark/Light stay listed | moves | moves | moves |
| #32 window construction | flat panels, 1 px rules | – | moves: square corners, row of states in the title bar | moves: inset pane; some measures change 2 px | moves: D's |
| #32 tabs | 34 px rectangles with dividers | – | moves: a 2 px line when the tab's agent calls you or failed | moves: 28 px rounded, neutral fill | moves: Favo's style on the inset pane; only an agent's tab has a leading icon; under load the others shrink |
| 10.3 toast | corner card with a colour stripe | skin | skin | moves: no stripe | moves in appearance only: no stripe, an error has title and reason, the action is an outlined button; corner, gap, width, limit, lifetimes and × kept |
| 7.7 icons in context menus | an icon on every row (the human, 2026-09-25) | – | – | – | moves: removed; the strip names the target |
| #32 accent | blue primary, focus, links | moves: neutral; amber only for agents | moves: none | moves: neutral inverse | moves: none; outline, weight and key cap; focus in ink |
| #32 dialogs, menus, empty screens | stock structure | skin | skin | skin | moves: rows and foot with the plain line, no X; menu strip; empty screen with the legend (prototype 1e); field error in ink; tooltip is new |
| #47 Settings | a dialog | – | – | – | moves: a view of the window; file, keys, shortcut and live apply unchanged |
| State mapping: colour of each state (`docs/hive.md`, "Mapeamento de estados") | seven colours | – | – | moves: three | **moves, APPROVED 2026-12-20**: three colours in the Hive themes; "waiting for you" shares the amber and differs by shape; the menu bar icon stays neutral while agents only work |
| State mapping: "the three yellows differ by icon" | one icon each | – | – | moves: one disc; text only | –: one cut-out each (approved with the tree) |
| #52 agent row (form only) | "3m · Editing…", cut at 264 px | moves: name and time never cut | – | moves: as A | moves (approved with the tree): time right-aligned in a column, "ctx" on the title line |
| #54 Phosphor only | no hand-drawn SVG but the logo | moves: the nine states are our drawings | moves | moves | moves (follows from the approval); in tabs only an agent's tab has an icon |
| #55 fonts | IBM Plex Sans; Hive Mono | moves: UI in Atkinson | moves: UI in Instrument Sans | moves: Inter; Geist Mono optional | moves the last sentence only: UI in Atkinson; Hive Mono stays |
| 18.5 menu bar icon shows state | colour only | – | – | – | – |
| 30.11 menu bar icon drawing | a hexagon outline | moves: option A (the Anel) | moves | moves | moves |
| The logo inside the window | title bar and empty screen | moves: it leaves | moves | moves | moves |
| 18.44 logo | seven-cell honeycomb | moves: option A (the Anel), fixed | moves | moves | moves |
| 28.6 / 28.24 git "modified" (a theme value; the colour-blind palette is untouched) | yellow, the same as "waiting for permission" | moves: blue | moves: blue | moves: blue | moves: blue |
| 28.16 theme files | extend One Dark or One Light | – | – | moves: one new key | maybe one new key (the cut-out ink); format unchanged |
| #35 shortcuts | Cmd+Shift+letter | – | – | – | –: keys are shown beside actions; none changes |

## 7. Questions for the human

Each is on the page with the recommendation in full.

1. **Is the combination of section 5 what you want?** *Recommended: yes; it is what the human described.*
2. **Agent states: approved; one confirmation.** The approval was given on the tree; the same family was
   carried to tabs, bell list, menus and the menu bar, where the icon is no longer blue while
   agents only work. *Recommended: confirm for all those places. Under One Dark, One Light or a user
   theme the seven colours stay.*
3. **Tonality and lightness of the dark theme.** *Recommended: neutral, at today's lightness.*
4. **The logo: does option A (the Anel) stay, with the fixed drawing?** *Recommended: yes; a real
   trademark search before publicising.*
5. **The menu bar icon.** *Recommended: keep 18.5 (colour only), with option A in place of the hexagon.*
6. **Type: does IBM Plex leave the interface?** Moves the last sentence of #55. *Recommended: Atkinson
   Hyperlegible Next in the interface; Hive Mono stays. IBM Plex Sans is the only other face that passes
   the measurement.*
7. **Own drawings: only the states and the logo?** Moves #54. *Recommended: yes, and only those.*
8. **Does the new pair become the default, and what about an install on One Dark?** Moves #23 and #32.
   *Recommended: existing installs keep their theme and only new installs start on Hive Dark; One Dark
   and One Light stay the root of user themes; the new type, radii and heights apply to every built-in
   theme; under another theme the service gives a hint, never a refusal.*
9. **The new components: which enter?** Eleven independent pieces: (1) inset pane, (2) Favo-style tabs
   with the fix, (3) only an agent's tab has an icon, (4) under load the others shrink, (5) the dialog as
   rows and foot, (6) Settings as a view (#47), (7) menus without icons (7.7), (8) the redesigned toast
   (10.3, appearance only), (9) the empty screen with the legend, (10) the tooltip, (11) field error in ink.
   *Recommended: approve 1, 2, 5 and 9 now; see 3, 4, 6, 7, 8, 10 and 11 in the real app first, since
   they change a behaviour of today or a decision of the human's.*
10. **Order inside 33.3–33.9.** *Recommended: (1) theme pair and type, (2) the state component everywhere
    and the menu bar icon, then stop for the human to look at the real app before the rest.*

The orchestrator is asking the human one more: the review page is Portuguese and sits under `docs/`
(CLAUDE.md rule 2 says English). Until they answer, the page stays as it is and this file is the record.

## 8. What is left to do, and what was not verified

- The human's answers above. Then the orchestrator ticks 33.2 and the identity's work is written into
  33.3–33.9. The human updates `docs/hive.md` for what the approval moved.
- The human has not seen in the real app: the new components and the fixed logo. Pictures are the real
  app on the mock transport with a prototype sheet on top, in Playwright's WebKit at 1x, still.
- Not verified anywhere: motion and reduced motion (written in the sheets, not captured); the real Tauri
  WebKit window and a Retina capture; a reading test with people; tritanopia.
- Tabs: pinned, preview, badge, dirty and progress tabs and drag are not captured. The step between
  active tab and strip is not 3:1 (nor is today's): the surface, the title's ink and the X mark the tab.
- Dialogs: only "New worktree" and the delete confirmation (13 dialog files exist); the foot still
  repeats a refused name as if it were a fact. Settings: 3 of 13 sections. Menus: no submenu, no file
  menu, no bell list with mentions. The toast: motion in the real app, "Restarting…" without an action,
  other themes, and the message/detail split (the prototype cuts at the first ": ").
- Themes: only the main window and the states under other themes; the sample user theme was resolved by
  a script from the service's key table, not by the service.
- Editor, diff and right panel views (33.5, 33.6) take D's base and were not redesigned in this round.
- Logo: no trademark search and no new web search for look-alikes; whether the macOS 26 Dock uses the
  `.icns` at 16 px; menu bar metrics are from memory (the 18 pt icon is from `tray.rs`); no icon file of
  the app changed.
- The Settings pictures still show "One Dark" / "One Light" in the theme select (mock data).

## 9. The independent review of the first commit, point by point

- **I1 (decisions moved were not all marked).** Right. Every move is now in one list (section 6) and in
  each direction's "O que muda"; the state-colour question was asked on its own and has since been
  answered by the human's approval.
- **I2 (not all nine states captured; captions wrong).** Right. Every direction's `states` scene shows the
  nine for real, in the tree and in a window; captions count what is in the picture.
- **I3 (the mix's states did not read).** Right. The family was redrawn with mass and silhouette as the
  variables and tested without colour; the human approved it.
- **I4 (the Anel read as a spinner and broke its own rule).** Right. Fixed (section 3). One point of the
  first fix was withdrawn after testing: lighting only the sixth wall in the menu bar fails at 1x, so the
  whole mark takes the colour and 18.5 is not moved.
- **I5 (no proof under other themes).** Right. Section 5.5.
- **I6 (the sources were not in the branch).** Right. `identity/src/` (text only). `bun run lint` and
  `bun run typecheck` are not affected by files under `docs/`.
- **I7 (D and the mix are the stock template).** Right, and the human said the same. Section 5.3; the
  test gained its second half; A, B and D were run through it again.
- **I8 (contrast table columns swapped; other loose ends).** Right on the table: a bug in
  `contrast.py --html`, fixed. Two details of the review were off: `d/mono-geist-dark.webp` was the
  picture its caption promised; and the amber fill on light is a range (1.40–1.90:1), carried by its
  3.35:1 edge, not one figure.
- **I9 (the Zed comparison was not in the repository copy; the "60 of 104" wording).** Right. The page has
  a labelled redraw; both counts are stated.
- **The reviewer's "Atkinson is the widest face in a 264 px tree" is wrong:** measured in the real row,
  it is narrower than IBM Plex Sans (−1.7%) and Inter (−8.7%) (section 5.4).
- **The recommendation** was rebuilt, then overtaken by the human's own answers; its cost is derived per
  pass (section 5.6) instead of asserted "as D".

## How the page was made

- Screenshots: Playwright (WebKit, headless, 1440×900, 1x) against the mock transport, with a prototype
  style sheet, theme and DOM patch per direction injected at capture time; what is a drawing and not a
  capture is labelled on the page. The capture specs, the prototype sheets, the theme pairs, R's layers
  and the generators are in `identity/src/` (text only; `README.md` there says how to re-run them). The
  specs are scratch files: they are kept in `src/` and are not part of the app's `e2e/`.
- R is composed from layers (`src/dir/r/make.py`): D's base, tokens, the approved states, the components
  (two layers), type, theme fallback, mark, and the tab fix. `R_ICONS=favo` and `R_COLOURS=seven` build
  the alternative that was not chosen, for the comparison only.
- Contrast ratios (WCAG), the colour-blind simulation (Machado 2009), the type measurements and the
  palette match against Zed's theme file were computed by scripts, not estimated. Zed's theme file is
  not in the repository: `zedmatch.py` takes its path as an argument.
- Fonts bundled with the page (`identity/fonts/`) are SIL OFL 1.1, each with its licence file beside it;
  Hive Mono is the repository's own font.
- Host tools missing for this work: `rsvg-convert` / ImageMagick and a Python imaging library (SVG, pages
  and pixel checks were done with headless Chromium instead).

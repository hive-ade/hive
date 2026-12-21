# 33.23 — Hive's motion (proposal)

The human's review page is `docs/review/design/motion/index.html` (Portuguese, as 33.2's page, the human's
exception to rule 2; self-contained: open the file in a browser). Every moment there is **live**: today's
motion beside the proposed one, with a switch for reduced motion, one for slow motion (×5) and one that
takes Hive out of focus; and the app itself, on the mock transport with the 33.2 R sheet and this task's
prototype motion sheet, is recorded headless in short clips. This file is the complete English record.
Nothing here is applied to the product: 33.23 wrote no product code. The passes of Stages 34–37 apply what
the human approves; 37.1 checks reduced motion and jank. The sources (prototype sheet, capture and
measurement specs, the page's build) are in `motion/src/` (see its `README.md`).

**Status (2026-12-21).** Waiting at the ⏸ checkpoint: the human approves the language (section 2) and each
moment (section 3), or answers section 6. `TODO.md` is not ticked.

Inputs: `docs/review/design/identity.md` (principle 6, "only what changed state, or what you triggered,
moves"; the approved state family, §5.1; the toast, §5.3), its page's motion specimens (the working cell's
breath, the call of a cell that needs you, the mark's wall lighting once in 140 ms, the toast in 140 ms /
out 120 ms), `docs/review/design/design-system.md` (33.1's duration tokens), D19.8 (endless animations
rest while Hive is not focused), the repository's rule that keyboard shortcuts (#35) and the terminal never
animate, and the human's verdict on 33.2's direction C ("100% feito por IA") — restraint is the bar.

## 0. In one page

Today Hive barely moves: a spinning icon for "working", a sliding bar for a program's progress, a dialog
that glides when it grows, a confirmation toast that fades out, CodeMirror's blinking caret, and the
terminal's scrollbar, which xterm fades in and out around a scroll. Nothing else animates (measured: every
style sheet the app loads, read rule by rule, section 1). Three of the first five miss the bar: the spin is a decorative rotation that 33.2 removed, the glide animates `margin-top` (a
layout property), the toast fades with `ease-in`; and the moments that matter most have no motion at all
(an agent that starts needing you changes in place, a toast pops in).

The proposal is a language of three sentences, four durations and one curve:

1. **What the app brings to you arrives, once.** A state that asks for you (permission, plan, answer,
   waiting for you, error) and a toast arrive in 140 ms, then hold still. Nothing repeats, pulses or
   shakes.
2. **What you do happens at once.** Opening, closing, switching, expanding, hovering, pressing, focusing,
   scrolling, dragging, resizing: no animation stands between an action and its result.
3. **Only work moves without end.** The working cell's core breathes (2.8 s) and a program's busy bar
   sweeps (1.2 s); both rest out of focus and stop under reduced motion. One named exception: a text
   caret blinks where you type (question 9).

Leaving is shorter than arriving (120 ms) and never in the way; a change *away* from you (you answered, an
agent ended) is instant. Everything finite uses one curve, `cubic-bezier(.2, 0, 0, 1)`. Under reduced
motion an arrival becomes a fade of the same length and every movement and endless motion stops.

The concrete changes, by pass: the call's arrival in the tree, tabs and the bell's count, started by the
service's `alert` (34.1, 34.2); the breath in place of the spin, on an HTML box (34.1 with 33.20's state
cell; it changes `docs/hive.md`'s "ponto pulsando 2,4 s", question 3); the busy bar kept and the
determinate bar eased by a transform (34.2); toasts that arrive, leave and move up or down in their stack
(36.1); the dialog's glide moved from `margin-top` to a transform (36.1); the terminal's scrollbar made
instant (34.2, question 8); a delay rule for the new tooltip (36.1, if the human takes it in at 37.3).
Everything else stays as it is today, on purpose, with the reason in section 3.

## 1. Today's motion, measured

Measured in the running app (`?mock=states` and `/` on the mock transport, headless WebKit, the app's
engine), with `document.getAnimations()` at each moment, focused, out of focus and under
`prefers-reduced-motion`, and by reading every rule of every style sheet the page loads (its own,
xterm's, CodeMirror's injected ones) for a transition or an animation (spec:
`motion/src/e2e/motion-measure.inv.ts`, output `motion/src/data/measure-webkit.json`); and read in the code.

**How the scrollbar was missed first, and the re-measure.** The first measure looked for transitions on
every element *at rest*, and `getAnimations()` sees only what runs at that instant. xterm declares its
scrollbar's fade on classes a scroll adds (`.visible`, `.invisible.fade`, `xterm.css:243,252`), so nothing
carried it at rest and no scroll was made. The spec now reads every rule of every loaded style sheet and
scrolls a terminal. What the sheets declare is exactly the rows below: `hive-busy`, `hive-spin`, the
dialog's `margin-top`, `toast-fade`, CodeMirror's `cm-blink`, xterm's two scrollbar transitions. Nothing in
the code animates otherwise (no `element.animate`, no smooth scroll: xterm's `smoothScrollDuration` is 0),
and xterm's own cursor blink keyframes run only with `terminal.cursor_blink` on.

| What | Where | Property | Duration | Easing | Runs | Reduced motion | Out of focus |
|---|---|---|---|---|---|---|---|
| The working icon spins | `.state-icon[data-state=working]`, `src/styles.css` (`hive-spin`) | `transform: rotate` on the `<svg>` | 3 s (`--duration-spin`) | linear | endless; 3 running in `?mock=states` | none (measured: 0 animations) | paused (measured) |
| A program's busy bar on its tab (OSC 9;4) | `.tab-progress[data-state=indeterminate]::after` (`hive-busy`) | `transform: translateX` | 1.2 s (`--duration-busy`) | linear | endless while busy | none | paused |
| A program's progress, determinate | `.tab-progress`, `--progress` in a gradient | none: the fill jumps | — | — | — | — | — |
| A dialog grows while open and glides up | `.dialog[data-placed]` (`placeDialogs`, `src/ui/dialogs.ts`) | `margin-top` (layout) | 120 ms (`--duration-quick`) | `ease-out` | only when its height grows; opening and closing are instant | none | — |
| A confirmation toast fades at the end of its life | `.toast[data-kind=info]` (`toast-fade`) | `opacity` | 300 ms (`--duration-fade`) after 3.7 s | `ease-in` | once | runs (opacity only) | runs |
| A toast appears / an error toast / × | `.toast` | none: pops in, × removes it at once | — | — | — | — | — |
| The editor's caret blinks | CodeMirror's `drawSelection` (`cm-blink2`) | `opacity` | 1.2 s, `steps(1)` | — | endless while the editor has focus | runs | stops (the editor loses focus) |
| The terminal's cursor blinks | xterm, `terminal.cursor_blink` | — | — | — | only if the user turns it on (off by default) | — | — |
| The terminal's scrollbar fades | xterm's `.xterm-scrollable-element > .visible` / `.invisible.fade` (`xterm.css`, imported at `src/styles.css:8`) | `opacity` | in 100 ms; out 800 ms, 500 ms after the last scroll | linear | on every scroll of a terminal (measured: the 800 ms transition running) | **runs** (measured; nothing overrides it) | runs |
| The Dock icon bounces once | `bounceDock` (17.16, `notifications.bounce`) | the system's | the system's | — | once, when an agent asks for an action and Hive is not focused | the system's | — |
| Everything else | menus, popovers, the select, the palette, the bell list, side panel, view switch, tabs, tree, splits, drag and drop, hover, press, focus ring, scrolling (every `scrollIntoView` is instant), theme change, the menu bar icon (an image swap) | none (no rule of any loaded sheet declares motion for them) | — | — | — | — | — |
| Tooltips | native `title` attributes (183 in the components) | the system's delay and fade | — | — | — | — | — |

Against 33.1's duration tokens (`--duration-quick` 120 ms, `--duration-fade` 300 ms, `--duration-busy`
1.2 s, `--duration-spin` 3 s): every duration of Hive's own is a token (xterm's scrollbar is not), but three
of Hive's five motions miss the bar the
`animate` / `review-animations` skills hold: the spin is decoration on a state that is not changing (33.2
already took it out), the glide animates a layout property, the toast fades with `ease-in` (it starts slow,
at the moment it is being watched). The motion that would carry meaning is missing: a call changes in
place, a toast pops in, and nothing tells the eye what just arrived.

**What the endless motion costs** (spec `motion/src/e2e/motion-perf.inv.ts`; Chromium's trace, headless,
three agents working, 3 s each way; WKWebView cannot be traced headless, so this is a first look, and 37.1
records the real WebView in Safari's Web Inspector):

| Variant | Frames/s | Layouts/s | Style recalcs/s | Main thread per frame |
|---|---|---|---|---|
| Today: the icon spins (`transform` on the `<svg>`) | 60 | 1 | 61 | ≈0.16 ms |
| 33.2's breath as written: `transform` + `opacity` on the `<path>` inside the cell | 60 | **62** | 61 | ≈0.29 ms (a layout every frame) |
| Proposed: the core in an HTML box of its own, the breath on that box | 60 | 2 | 61 | ≈0.21 ms (no layout per frame) |
| Still (reduced motion, or out of focus) | 60 | 2 | 1 | ≈0.02 ms |

"Main thread per frame" is (layout + style + paint time) ÷ frames over the 3 s, from
`motion/src/data/perf.json`.

Animating an SVG child lays the SVG out again every frame; animating the box around it does not. In
WebKit an SVG child's transform also repaints the SVG, where an HTML box's `opacity`/`transform` can go to
the compositor. The cost grows with the number of working agents (not measured beyond three). Either way
it is small against a 120 Hz frame (8.3 ms), and it stops entirely out of focus (D19.8).

## 2. The language

### 2.1 Three rules

1. **What the app brings to you arrives, once.** Something the app puts in front of you without your
   asking — a state that now asks for you (permission, plan, answer, waiting for you, error), a toast, the
   bell's count going from none to some — arrives in `--duration-arrive` (140 ms) with `--ease-out`, then
   holds still. Purpose: state indication; the eye finds what changed. It never repeats, pulses, blinks,
   glows or shakes, and it never delays anything (it is a picture of a change that already happened).
2. **What you do happens at once.** Every result of your action is immediate: opening or closing a
   dialog, menu, popover, the select, the palette, the bell list or the side panel; switching a view or a
   tab; closing or opening a tab; expanding the tree; hover, press and the focus ring; scrolling to a
   line; resizing a split or a panel; dragging. The repository's rule already says a keyboard shortcut
   never animates (#35), and the things you open and switch most have keys, so the same action by pointer
   does not animate either:
   one behaviour, whatever started it. Purpose of the absence: speed, and nothing to wait for.
3. **Only work moves without end.** The working cell's core breathes and a program's busy bar sweeps.
   Each means "something is working right now", nothing else may move in a loop, and both rest when Hive
   is not focused (D19.8) and stop under reduced motion. The working cell breathes wherever it shows a
   working agent: the tree (and a collapsed node's summed cell), tabs, the palette's agent rows and the
   header of an agent tab's menu (33.2 §5.1 carries the cell there unchanged: one cell, one behaviour);
   the bell list holds only pending agents, so it has none; the empty screen's legend is not agents and
   stays still. **One named exception:** a text caret blinks where you type: CodeMirror's in the editor
   (1.2 s, while it has focus), and the terminal's only if you turn `terminal.cursor_blink` on. It is the
   text field's convention, not Hive's motion, and it keeps blinking under reduced motion, as the caret
   of the system's own text fields in Hive (the palette, dialogs) does (question 9).

Two corollaries: **leaving is quicker than arriving** (`--duration-quick`, 120 ms, opacity only, and the
leaving thing never takes clicks); **a change away from you is instant** (you answered and the agent is
working again, an agent ended, a toast's error was resolved): motion marks only what gets more urgent.
The toast stack is the one place where things move to a new place: when a toast arrives at the bottom
the older ones move up, and when one leaves the rest close its gap, each in 120 ms (spatial consistency:
the stack never jumps under the pointer; question 4). Nothing else in the app moves to a new place.

### 2.2 Tokens

Four durations and one curve. They replace 33.1's four; the passes write them in `src/styles.css`'s second
`:root` and `src/tokens.test.ts` keeps every duration on them.

| Token | Value | Use | Replaces |
|---|---|---|---|
| `--duration-arrive` | 140ms | Something arrives: the call, a toast, the bell's count, the mark's wall | new (33.2's specimens) |
| `--duration-quick` | 120ms | Something leaves; a short move (the toast stack moving up or down, the dialog's glide, a progress fill's step) | kept; `--duration-fade` (300 ms) folds into it |
| `--duration-breath` | 2.8s | The working core's breath, a whole cycle | `--duration-spin` (3 s) |
| `--duration-busy` | 1.2s | The busy bar's sweep, a tile per cycle | kept |
| `--ease-out` | `cubic-bezier(.2, 0, 0, 1)` | Every finite motion: in, out and moves | `ease-out`, `ease-in` |

The breath keeps `ease-in-out` (it is symmetric: in and out of a breath) and the sweep keeps `linear` (a
constant motion). There is no spring, no bounce and no stagger: a stagger would delay the second agent's
call behind the first's, and many calls at once are what Hive exists to show.

### 2.3 What never moves

- The terminal and its text; the editor's and the diff's text; a scroll (no smooth scroll: a jump lands on
  the line, which the active line then marks). The terminal's scrollbar shows at once on a scroll and
  hides at once 500 ms after it: xterm's own fade (100 ms in, 800 ms linear out, even under reduced
  motion) is overridden in `src/styles.css` (recommended, question 8), as Hive's other scrollbars
  (`::-webkit-scrollbar`) never fade.
- Anything opened or closed by you (rule 2), and the focus ring.
- Layout: panel widths, split sizes, tab widths, the tree's rows (opening the side panel is not animated:
  every frame would refit the terminals beside it, which is both a cost and a stretched picture).
- Numbers and words: no counting up, no typing effect, no text that slides.
- The theme: switching dark/light or a theme repaints at once (a cross-fade of every colour is a full-window
  repaint for nothing).
- The mark (never spins); the menu bar icon (an image the system draws; it swaps at once, colour only, as
  18.5 says); the state legend on the empty screen (its cells are not agents: none of them breathes).
- Anything while Hive is hidden; nothing endless while Hive is not focused.

### 2.4 Enter and exit

| | Enter | Exit |
|---|---|---|
| A call (cell) | 140 ms: `opacity` 0 → 1 and `scale` .6 → 1, from the cell's centre (33.2's specimen) | none: the next state replaces it at once |
| A toast | 140 ms: `opacity` 0 → 1 and a 4 px rise (33.2's specimen), from `@starting-style` by a transition; the older toasts move up to their place in 120 ms | 120 ms: `opacity` to 0 in place, no movement; the toasts it leaves move to their place in 120 ms |
| The bell's count | 140 ms like the call, only from none to some | at once (you read them) |
| Everything you open | at once | at once |

Checked against the `review-animations` bar: no `ease-in` anywhere (today's toast fade loses it), no
`scale(0)`, nothing on a keyboard action, nothing over 300 ms but the two loops, no layout property, every
movement with its reduced version. One deliberate step outside the skill's numbers: the call starts at
`scale(.6)`, not .9–.97. It is 33.2's specimen, and on a 14 px cell (8 px at the start) a .95 start moves
less than a pixel, which is no arrival at all. The confirmation's end-of-life fade stays a delayed keyframe
(it is timed, never triggered twice); everything a person can trigger twice is a transition.
`@starting-style` needs WebKit 17.5 (Safari 17.5); on a Mac whose WebKit is older (Hive runs from macOS
12) the toast simply appears at once, and its exit and the stack's moves (Web Animations) are unaffected.

### 2.5 Interruption

- A call is a one-shot animation of the new cell. If the state changes again mid-arrival, the new state
  replaces it at once (no alert) or starts its own arrival (a new alert): never a queue.

**What starts a call** (#37: the service decides, the app keeps no state table). A cell arrives when, and
only when, an `agent_state` message for that agent carries `alert` (`action`, `waiting` or `finished`;
`src/protocol.ts`, `AgentStatus`). The service sets `alert` only on the message whose state changed into
a pending one (`Alert::entering`, `crates/hive/src/states.rs`), never on an agent's first state or on the
snapshot after `welcome`, and not when the user interrupted the agent (`interrupted: true`) or while it is
still delegating. The frontend therefore tests that field, never a state name: no
`/^(waiting_|error)/` as in the prototype and this page's specimens, which have no service. Settled:

- **Never an arrival:** a first render, a component mounting, a reconnect's snapshot, expanding or
  collapsing a tree node, opening the bell list, the palette, a tab or a tab's menu (no message with an
  alert; the cell is drawn still).
- **Amber → error, permission → plan** (one pending state to another): the service sends a new alert
  (`action`), so the cell arrives again: it now asks for something else. (The prototype animates no call
  at all; 33.2's specimen showed calm → amber only.)
- **An interrupted `waiting_you`** (you pressed Esc): `interrupted: true`, no alert, so at once (rule 2: you
  caused it).
- **A collapsed node's summed cell** (`Rollup`, `src/shell/Sidebar.tsx`): it arrives when an alerted
  agent's state becomes the one it shows; if it already shows that state or a more urgent one, nothing
  moves.
- **The bell's count:** arrives when an alerted message takes it from none to some; any other change of
  the number (a snapshot, a second call, a call answered) changes it at once.
- **The bell list:** opening it is never an arrival; a row that comes while it is open comes with its
  alert, and its cell arrives like the tree's.
- A toast's arrival is a transition (it retargets: a toast closed while arriving leaves from where it is).
  Its exit never waits: the store removes the notice at once (the × works on the first click, focus moves
  at once), and only a picture of it, which takes no clicks, fades for 120 ms.
- A move (the stack's gap, the dialog's glide, a progress step) is a transition that retargets from where
  it is: a second toast closing mid-move, or a dialog growing twice, never snaps back.
- The breath and the sweep are endless keyframes; a state change ends them at once (the new cell replaces
  the old).

### 2.6 Reduced motion (`prefers-reduced-motion: reduce`)

| Motion | Reduced version |
|---|---|
| The call, the bell's count | `opacity` only, 140 ms (no scale) |
| A toast in | `opacity` only, 140 ms (no rise) |
| A toast out | unchanged: `opacity`, 120 ms |
| A gap closing, the dialog's glide, a progress step | none: at once |
| The breath | none: the core stays full (the cell still reads as working by its shape) |
| The busy bar | none: a static bar (as today) |
| The editor's caret | the named exception of rule 3: CodeMirror keeps blinking, as the system's text fields do (question 9) |
| The terminal's scrollbar | at once, as everywhere (question 8) |

Fewer and gentler, not nothing: an opacity change aids comprehension (what just arrived) without moving.

### 2.7 Out of focus, hidden

Endless motion pauses while Hive is not focused (D19.8, kept: today's `:root:not([data-focused])` rule
covers the breath and the sweep). **A one-shot arrival is not paused:** the window beside the editor is
exactly where a call must show, and a paused arrival would hold the cell at its first frame, invisible
(opacity 0). Implementation rule: the out-of-focus rule names the endless animations only. While Hive is
hidden (minimised, another Space), WebKit renders nothing and runs no animation; an arrival that happened
then has finished by the time the window shows (it is 140 ms), so the cell shows still.

### 2.8 Checked against "does it look made by AI?"

The common moves of a template, each left out on purpose: springs and bounce; panels sliding in; lists
entering with a stagger; a skeleton shimmer while loading; scale on press; hover fades on every row; a
pulsing badge; a glow; a shake on error; animated counters; gradient sweeps; page transitions. What is
Hive's here: the only loop is the agent's work, and the only arrival is the agent asking for you — the same
two meanings the state family carries.

## 3. Each moment of the app, designed

"Live" is the page's specimen of the moment (today, proposed, with reduced and slow motion); "clip" a
recording of the app on the mock transport.

| Moment | Today | Proposed | Reduced | Why | Pass | On the page |
|---|---|---|---|---|---|---|
| **An agent starts working** (tree, tab) | the icon spins, 3 s | the cell's core breathes, 2.8 s, `ease-in-out`, on an HTML box; rests out of focus | still, full core | the one loop: work in progress (33.2's specimen) | 34.1 (with 33.20's cell), 34.2 | live, clip |
| **With subagents** | spin (the purple icon) | the three cores breathe in sequence (offsets −0.93 s, −1.87 s) | still | the same, three | 34.1 | live |
| **Working → needs you** (permission, plan, answer, waiting for you) in the tree, tabs, bell list | the icon swaps in place | when the message carries `alert` (2.5): the amber cell arrives once: 140 ms, `opacity` and `scale` .6 → 1, then still; the row's words change at once | opacity, 140 ms | the call: the eye goes where it changed (33.2's specimen) | 34.1, 34.2 | live, clip |
| **→ error** | swaps in place | arrives as a call (it carries an alert); no shake, no red flash | opacity | the same meaning | 34.1, 34.2 | live, clip |
| **One pending state to another** (amber → error, permission → plan) | swaps | arrives again (a new alert) | opacity | it asks for something else | 34.1, 34.2 | live |
| **Interrupted** (you pressed Esc: `waiting_you`, `interrupted: true`) | swaps | at once (no alert) | at once | rule 2: you caused it | 34.1, 34.2 | — |
| **A collapsed node's summed cell** | swaps | arrives when an alerted agent's state becomes the one it shows; otherwise at once | opacity | the call, summed | 34.1 | — |
| **Needs you → working** (you answered), **→ idle**, **→ ended** | swaps | at once | at once | a change away from you does not ask for the eye | 34.1, 34.2 | live, clip |
| **A first render, a reconnect's snapshot, expanding the tree, opening the bell list, the palette or a tab** | drawn | drawn still: never an arrival (no alert) | — | nothing changed; you opened it | 34.1, 34.2, 36.1 | — |
| **The bell's count** in the title bar | appears in place | from none to some it arrives like the call; a number that changes just changes; cleared at once | opacity | it is the call, summed | 34.1 | live |
| **The status bar** | no agent state (and none is added, 33.2) | — | — | — | — | — |
| **The menu bar icon** | image swap, colour only (18.5) | unchanged: at once | — | the system draws it; animating it means a stream of images | 34.1 | — |
| **The Dock** | one bounce when an agent asks for an action and Hive is not focused (17.16) | unchanged | the system's | the system's, already once | — | — |
| **Tabs: opening, closing** | at once | at once; the neighbours take the space at once | — | rule 2 (⌘T, ⌘W are typed tens of times a day) | 34.2 | live |
| **Tabs: reordering** (drag) | the drop line shows at once; the tab lands at once | unchanged | — | the pointer is the motion | 34.2 | live |
| **Tabs: shrinking under load** (33.2 Q9 item 4, on probation) | the strip scrolls | widths change at once | — | layout never animates | 34.2 | — |
| **A program's progress on a tab** (OSC 9;4) | determinate: the fill jumps; indeterminate: the sweep | determinate: the fill moves to its value in 120 ms, by `transform: scaleX` on a fill element (not the gradient), retargeting; indeterminate: the sweep kept | determinate: at once; indeterminate: static | the fill's steps read as progress; the sweep already runs on the compositor | 34.2 | live |
| **The inset pane and splits: focus** | the focused pane's outline at once | at once | — | rule 2 | 34.2 | — |
| **Splits and panels: resize** | follows the pointer | unchanged: 1:1 with the pointer, no easing | — | the pointer is the motion | 34.2 | — |
| **Side panel: open, close, view switch** | at once | at once | — | rule 2; an animated width would refit the terminals every frame | 35.2 | live |
| **Tree: expand, collapse** | at once | at once | — | rule 2 (arrows, tens of times a day) | 34.1 | — |
| **Dialogs: open, close** | at once | at once | — | rule 2 (most are opened from a key) | 36.1 | live |
| **A dialog grows while open** (23.9) | glides up, `margin-top` 120 ms `ease-out` | the same glide by `translate`, 120 ms `--ease-out` (the rule in section 4) | none | keeps it from jumping, on the compositor | 36.1 | live |
| **Menus, popovers, the select, the bell list** | at once | at once | — | rule 2 | 36.1, 34.1 | live |
| **The palette** | at once | at once | — | rule 2 (opened from the keyboard, ⇧⌘P) | 36.1 | — |
| **The tooltip** (33.2's new component, on probation, Q9 item 10) | native `title`: the system's delay | shows after 500 ms of rest on a control, at once (no fade); once one has shown, the next shows at once while the pointer moves between controls (for 300 ms after one hides); hides at once | the same (no motion to reduce) | a delay, not an animation: it keeps tooltips out of the way of a moving pointer | 36.1 | live |
| **Toasts: arriving** | pops in; the older ones jump up | 140 ms, `opacity` and a 4 px rise, by a transition from `@starting-style`; the older ones move up in 120 ms (`transform`, retargeting) | opacity; the others at once | it arrives (33.2's specimen); the stack never jumps under the pointer (question 4) | 36.1 | live, clip |
| **Toasts: leaving** (×, or a confirmation's 4 s life) | ×: gone at once; confirmation: 300 ms `ease-in` fade at the end of its life | 120 ms opacity in place (a picture that takes no clicks; the notice is gone from the store at once); the confirmation's fade is its life's last 120 ms | unchanged (opacity) | leaving is quicker than arriving | 36.1 | live, clip |
| **Toasts: stacking** (at most three, newest at the bottom) | the others jump when one leaves | the others move down to their place in 120 ms (`transform`, retargeting) | at once | without it, the stack jumps under the pointer | 36.1 | live, clip |
| **Drag and drop** (tabs, agents, files onto a terminal or pane) | the drop target / line shows at once; the system's drag image | unchanged | — | the pointer is the motion | 34.2, 35.2 | — |
| **Hover** | at once | at once (rows, tabs, buttons) | — | dozens of times a minute; a fade trails the pointer; see question 5 | every pass | live |
| **Press** | the pressed colour at once | unchanged: no scale | — | a desktop app's control does not shrink | every pass | live |
| **The focus ring** | at once | at once | — | the keyboard's; never animated | every pass | — |
| **Loading** (a view, a file, a diff) | a line of text, at once | at once; no spinner, no shimmer | — | the busy bar and the breath are the only loops | 35.1, 35.2 | — |
| **The update slot** (33.17) | the button appears; the countdown's text changes | the slot appears at once; text changes at once | — | not about an agent; nothing urgent | 34.1 | — |
| **The diff and a file opening** | at once | at once; a jump to a line lands at once (the active line marks it) | — | rule 2; a smooth scroll delays reading | 35.1 | — |
| **The empty screen** | nothing moves | nothing moves; the legend's cells are still | — | there is nothing changing | 34.1 | — |
| **The editor's caret** | blinks (CodeMirror, 1.2 s) | unchanged: the named exception of rule 3 | keeps blinking | a text caret's convention (question 9) | 35.1 | — |
| **The terminal's cursor** | the user's `terminal.cursor_blink` (off by default) | unchanged | — | the terminal never animates on Hive's account | — | — |
| **The terminal's scrollbar** | xterm's fade: in 100 ms, out 800 ms linear, 500 ms after a scroll; also under reduced motion | shows at once on a scroll, hides at once 500 ms after (`transition: none` over `xterm.css`'s two rules) | at once | the terminal never animates on Hive's account; Hive's other scrollbars never fade (question 8) | 34.2 | — |
| **The mark** (logo) | does not appear in the window after 33.20 | its only motion stays 33.2's: the sixth wall lights once, 140 ms, wherever Hive draws the mark itself in a window (none today) | at once | — | — | — |

Moments with no live specimen on the page ("—"): they are unchanged and happen at once, today and
proposed, so there is nothing to compare: splits, the palette, the select, the bell list, the focus ring,
loading, the update slot, the diff and a file opening, the empty screen, the menu bar icon, and the
terminal's scrollbar (an override of xterm's fade, question 8).

Recorded clips (dark, the app on the mock transport, headless Chromium, stepped a frame at a time: the
page's clock and every animation advance 40 ms per frame, 8 ms in the slow take, so a loaded machine cannot
drop or stretch a frame; `today` is today's app, `proposed` the R look with the prototype motion sheet,
`proposed-slow` the same five times slower, as the page's slow-motion switch, a shorter excerpt): `motion/media/states-*.webm` (working
→ permission → error → answered → ended in the tree) and `motion/media/toasts-*.webm` (an error, a
confirmation, another error, the newest closed with ×, the confirmation's life ending).

## 4. Cost and safety

**Composite-only.** Every proposed motion animates `opacity` or `transform` only (the toast's rise as the
`translate` property, the progress fill as `transform: scaleX`). Two changes leave layout properties
behind: the dialog's glide (`margin-top` → `translate`) and the determinate progress (a gradient stop → a
fill element's `scaleX`).

**The dialog's glide, concretely** (`src/styles.css` `.dialog`, today
`margin: max(var(--space-8), min(var(--dialog-top), (100vh - var(--dialog-height, 0px)) / 2)) auto auto`):
`margin-top` becomes fixed at `var(--dialog-top)` and the same formula moves into
`translate: 0 calc(max(var(--space-8), min(var(--dialog-top), (100vh - var(--dialog-height, 0px)) / 2)) - var(--dialog-top))`,
with `transition: translate var(--duration-quick) var(--ease-out)` once `data-placed` is set
(`placeDialogs` is unchanged: it still writes `--dialog-height`). The visual place is identical; the
dialog's layout box no longer moves. Weighed against keeping it: the dialog sits in the top layer, so its
`margin-top` lays out only itself, a few frames, rarely; the gain is small and the rule above is its
whole cost. If 36.1 finds the translate form fights `max-height` or focus scrolling in the real WebView,
keeping `margin-top` (as today) is acceptable, and the pass says so.

**The frame budget.** On a 120 Hz display a frame is 8.3 ms. The finite motions are 120–140 ms one-shots
on a handful of small boxes; the endless ones are the breath (one small box per working agent, see the
measurement in section 1) and the busy bar (already a compositor sweep, D19.8). For the breath the pass
draws the core in an HTML element of its own stacked on the cell (an absolutely positioned `<span>` holding
an `<svg>` with only the core), so the animation's target is an HTML box: no per-frame layout (measured)
and a candidate for the compositor in WebKit. Never drive it with a CSS variable on a parent, never with
`setState`.

**No motion while Hive is hidden or not focused.** The endless rule of D19.8 is kept and extended to the
breath's new element; arrivals are not paused (2.7).

**Nothing delays an action.** No action waits for an animation: dialogs, menus and panels open and close at
once; focus moves at once; a toast's × removes the notice from the store at once and its fading picture
takes no clicks (`pointer-events: none`) and is out of the accessibility tree (`aria-hidden`); a call's
arrival does not delay the row's words, the bell's count, the Dock bounce or the notification.

**Interruptions are safe**: arrivals are one-shots on the new cell (a new state replaces them), moves are
transitions that retarget (2.5).

**Tests the passes add** (`e2e/animations.e2e.ts`, Chromium and WebKit, on the mock): the breath runs on
`opacity`/`transform` of an HTML element and pauses out of focus; a call's arrival runs once, only for a
message with `alert` (none after a reconnect's snapshot, none for an interrupted agent), and is not
paused out of focus; nothing endless runs under reduced motion except the editor's caret (rule 3's named
exception) and arrivals there animate `opacity` only; the terminal's scrollbar has no transition;
the toasts' arrival and exit and the stack's move animate `opacity`/`transform` only; opening a dialog, a
menu and the side panel starts no animation; the dialog's glide is a `translate` transition.
`src/tokens.test.ts` keeps every duration on the four tokens and the curve.

**What was not verified:** the real WKWebView (37.1 records it with Safari's Web Inspector on a 120 Hz
display, the jank check); the cost with many working agents; the tooltip's delay in use; how the call reads
in the tabs and the bell list in the real app (drawn on the page, not recorded); the Light theme in the clips
(the live specimens have both).

## 5. What it moves

- **33.1's tokens** (`docs/review/design/design-system.md`, `docs/ui-reference.md`): `--duration-spin` and
  `--duration-fade` leave; `--duration-arrive` and `--duration-breath` and `--ease-out` enter; the passes
  update `docs/ui-reference.md`'s row with the code.
- **33.2's specimens**, kept in look and timing; four changes: the toast's arrival becomes a transition
  from `@starting-style` instead of keyframes (it is interruptible), its exit curve `ease-in` becomes
  `--ease-out`, the breath moves from the `<path>` to an HTML box of its own, and the call's reduced
  version goes from none (`identity/src/css/r-s.css`, `rs-call` under reduced motion) to a 140 ms fade.
- **The 33.2 R sheet's transitions** (`identity/src/dir/r/00-base.css`), all dropped by the passes if the
  human keeps hover and what you open instant (questions 5 and 6): `background-color` and `color` in 120 ms
  on `.tree-row`, `.tab`, `.ghost`, `.primary`, `.secondary`, `.picker-row`, `.settings-section`,
  `.panel-rail [role=tab]`, `.context-menu [role=menuitem]` and `.segmented button` (`:144`), and the
  checkbox's `background-color` / `border-color` and its check's `opacity`, 120 ms (`:106–107`).
- **D19.8**: kept; written down that it covers endless motion only.
- **`docs/hive.md` — changes the prototype's fixed point (D33.4), question 3.** `docs/hive.md` (§ Protótipo,
  "O que o protótipo fixa", line 137) gives working as "`#74ADE8` ponto pulsando 2,4 s", and the prototype
  draws it (`docs/prototype/StateIcon.dc.html:12,19`: a ring scaling from the dot to 2.3× while it fades,
  `hivePulse 2.4s ease-out infinite`). Today's app spins a Phosphor icon in 3 s instead (since 7.6, not
  written in `docs/hive.md`); 33.2 approved the working cell "with a solid core (it breathes)"
  (`identity.md` §5.1) but its list of what the approval moves left this line out. The proposal moves it
  to "the core breathes, 2.8 s". The human updates `docs/hive.md` if approved.

## 6. Questions for the human

Each is on the page with the recommendation in full.

1. **The language: the three rules, the four durations and the curve (section 2)?** *Recommended: yes.*
2. **The moments that change (section 3):** the call's arrival in the tree, tabs and the bell's count,
   started by the service's `alert`; the breath in place of the spin; toasts that arrive, leave and move in
   their stack; the progress fill eased; the dialog's glide on a transform; the tooltip's delay.
   *Recommended: approve all; the tooltip's delay only if the tooltip itself enters at 37.3 (33.2 Q9 item 10).*
3. **Working: "a dot pulsing 2.4 s" becomes "the core breathes, 2.8 s"** (changes `docs/hive.md`, § Protótipo,
   line 137). *Recommended: yes. The prototype's ring grows to 2.3× the dot, out of a 14 px cell into the
   row, which reads as a call, the one thing that should draw the eye; the approved cell has no separate dot
   to ring; 2.8 s is the specimen you approved in 33.2 and calmer. If you prefer the prototype's tempo,
   2.4 s changes only `--duration-breath`.*
4. **The toast stack moves when one arrives too:** the older toasts move up in 120 ms instead of jumping.
   *Recommended: yes; the same 120 ms move as when one leaves, and the stack never jumps under the pointer
   (the recordings show it).*
5. **Hover stays instant.** The 33.2 R sheet carries 120 ms transitions on hover and press colours (the
   full list is in section 5) and on the checkbox; the captures were static, so they were never seen
   moving. *Recommended: instant, as today, and the passes drop them all (dozens of times a minute; a fade
   trails behind the pointer); the page shows both.*
6. **What you open stays instant: dialogs, menus, the palette, the bell list, the side panel, the tree.**
   A short fade (120–140 ms) is common in Mac apps. *Recommended: instant, as today; what you open most
   has a key, and a keyboard action never animates.*
7. **A change away from you is instant** (you answered: amber → working; an agent ended), with no
   cross-fade. *Recommended: yes; only what becomes more urgent moves.*
8. **The terminal's scrollbar: xterm's own fade (in 100 ms, out 800 ms linear, also under reduced motion)
   or at once?** *Recommended: at once (shows on a scroll, hides 500 ms after): the terminal never animates
   on Hive's account, and Hive's other scrollbars never fade.*
9. **The editor's caret under reduced motion: keep blinking (a named exception to rule 3) or steady
   (`cursorBlinkRate: 0`)?** *Recommended: keep blinking, as a named exception: it is the text field's
   convention, the caret of the system's own fields in Hive (the palette, dialogs) blinks either way, and a
   steady one in the editor alone would be a second behaviour.*

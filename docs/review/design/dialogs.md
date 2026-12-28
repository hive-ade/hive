# 36.1 — Pass: dialogs, Settings and the palette

The pass over everything that opens over the window (was 33.7): every dialog and confirmation, every
section of Settings, the command palette and its lists, the context menus, the toasts, and what
Stages 34–36 added there: the bell's grouped rows and "While you were away", Remind me later, Silence
a space, the agent switcher and the numbered places, the resume card with its note, Undo close, and
the new settings of 36.13 and 36.15. It applies the combination R of [identity.md](identity.md) §5.3
and the motion of [motion.md](motion.md), and fixes what the inventory
([inventory.md](inventory.md), dialogs and Settings, "Looks generic" and "Seen while capturing"), the
earlier passes' "left to 36.1" lists and this pass found. Code: `src/ui/` (`Dialog`, `Picker`,
`Segments`, `Select`, `NumberInput`), the dialogs, menus and pickers of `src/shell/`,
`src/shell/toastMotion.ts`, `src/styles.css`, and the themes' `colors.backdrop`.

Pictures: [dialogs/](dialogs/), WebP, captured by `e2e/inventory/{dialogs,settings,attention}.inv.ts`
on the mock transport (headless WebKit, 2x). `<state>-before-<theme>` is `main` before the pass in
Hive Dark / Hive Light, `<state>-after-<theme>` this branch, `-after-one-<theme>` One Dark / One Light.

**What was looked at.** The three specs capture about 410 states per theme. All were captured before
and after in Hive's pair and in One's at the normal size, and at 800 × 500 and 2560 × 1440 in Hive's.
After the changes, every dialog, menu, palette list, picker, Settings section and bell state was looked
at in Hive Dark, and every dialog, toast and Settings section in Hive Light. In One's pair and at the
two other sizes a choice of the states was looked at (one of each kind, and those with the most text), not
all. WCAG's checks run by themselves on every Settings section, the palette, a menu and a dialog in the
four themes (`e2e/surfaces.e2e.ts`).

## 1. What R asked, and what it is now

| R (§5.3) | Now | Pictures |
|---|---|---|
| A dialog: rows of label and field, a foot with what will happen and the keys | One shell, `src/ui/Dialog.tsx`: the title with its subject in mono, label and control on one row between hairlines, a foot on the frame's colour with the literal facts at the left (folder, branch) and the buttons at the right, each with the key it answers to (`esc`, `↵`). No ×: where closing is not the same as Cancel (the waiting update), the foot has a Close, and the dialog opens on it | [New worktree](dialogs/new-worktree-initial-before-dark.webp) → [after](dialogs/new-worktree-initial-after-dark.webp) · [Silence](dialogs/silence-before-light.webp) → [after](dialogs/silence-after-light.webp) |
| Buttons: order by weight, no filled white, no hue | The action is an outline in 600, Cancel is words; what deletes is plain ink in a dialog that opens on Cancel. The filled red and the inverted primary are gone, also from the right panel (Merge, Close) | [Delete dark](dialogs/delete-worktree-initial-before-dark.webp) → [after](dialogs/delete-worktree-initial-after-dark.webp) · [light](dialogs/delete-worktree-initial-before-light.webp) → [after](dialogs/delete-worktree-initial-after-light.webp) |
| The palette: a list with its keys, no icons on its headings | One list for the palette, the worktree and commit pickers, the outline and the agent switcher (`src/ui/Picker.tsx`): the same place, width, rows and foot | [dark](dialogs/palette-empty-before-dark.webp) → [after](dialogs/palette-empty-after-dark.webp) · [light](dialogs/palette-empty-before-light.webp) → [after](dialogs/palette-empty-after-light.webp) · [switcher](dialogs/switcher-after-dark.webp) |
| Settings is a view, not a card (Q9, 6; #47) | **Rejected by the human on 2026-12-27 and a dialog again (37.18, §10).** What stays of the pass: the sections with no icons, the file's path in the foot, and on each row its name, its key in `settings.json`, its help and its control | [dark](dialogs/dialog-window-before-dark.webp) → [36.1's view](dialogs/dialog-window-after-dark.webp) → [now](dialogs/settings-dialog-dark.webp) · [light](dialogs/dialog-window-before-light.webp) → [36.1's view](dialogs/dialog-window-after-light.webp) → [now](dialogs/settings-dialog-light.webp) · [Appearance](dialogs/appearance-before-light.webp) → [after](dialogs/appearance-after-light.webp) |
| Menus: the subject on top, no icons (Q9, 7; 7.7) | The clicked thing's name, and where it is: the path of a worktree or project, a file's folder, cut at its start; a drawn mark only where it is a fact (an agent's state, a file's kind in "Replace with"). Words in sentence case | [dark](dialogs/menu-worktree-linked-before-dark.webp) → [after](dialogs/menu-worktree-linked-after-dark.webp) · [light](dialogs/menu-worktree-linked-before-light.webp) → [after](dialogs/menu-worktree-linked-after-light.webp) |
| Toasts: what happened, then the system's words (Q9, 8) | No coloured edge. An error's sentence is bold with the reason in mono under it; a path is mono, and breaks at its slashes | [dark](dialogs/toast-stack-before-dark.webp) → [after](dialogs/toast-stack-after-dark.webp) · [light](dialogs/toast-stack-before-light.webp) → [after](dialogs/toast-stack-after-light.webp) |
| A field's error in ink (Q9, 11) | Bold `--text` under the field, no red: red is an agent in error | [Rename](dialogs/rename-worktree-invalid-before-dark.webp) → [after](dialogs/rename-worktree-invalid-after-dark.webp) · [plugin](dialogs/plugins-plugin-unusable-before-dark.webp) → [after](dialogs/plugins-plugin-unusable-after-dark.webp) |
| What is behind a dialog is dimmed, not blackened | The frame's own colour at 78 %, in every theme; at 45 % while a message waits beside the dialog, which a dialog's layer always covers; at 30 % behind Settings (37.18); not at all behind the themes' list, whose preview is the window (30.5) | above |

The connection block and the resume card take the same rows and foot
([block](dialogs/connection-disconnected-after-dark.webp), [card](dialogs/resume-card-open-after-dark.webp)).

## 2. Faults fixed

| Fault | Fix |
|---|---|
| After a dialog closed the focus was lost, or on the dialog under it | `Dialog` gives it back to what opened it, by Cancel, Esc or its submit (`e2e/surfaces.e2e.ts`, `e2e/silence.e2e.ts`) |
| Push, Run workflow and Bring changes back opened on the ×, their action being disabled while it loads; the space dialog named no focus | They open on Cancel and the focus goes to the action the first time it can run, if it has not been moved; the space dialog opens on its name. [Push](dialogs/push-ahead-before-dark.webp) → [after](dialogs/push-ahead-after-dark.webp) |
| A picker chose the row that appeared under a pointer at rest | A row is picked when the pointer moves, not when the list does |
| The palette's lists were not lists for a screen reader | `listbox` and `option`, with `aria-activedescendant` on the field |
| The inventory's flow "a new space with its own Claude account" failed | The app was right (34.1: an account that never logged in has its mark and no usage); the flow was wrong and is corrected |
| A menu at the window's edge touched it, and one that grew (its scripts arriving) ran past the window | 8 px clear of every edge, placed again whenever it changes, scrolling when the window is lower ([before](dialogs/menu-at-right-edge-before-dark.webp) → [after](dialogs/menu-at-right-edge-after-dark.webp)) |
| The volume slider showed no focus | A 2 px ring. The rule was there as a shadow, which WebKit does not draw around a slider ([before](dialogs/notifications-volume-focus-before-light.webp) → [after](dialogs/notifications-volume-focus-after-light.webp)) |
| Checkboxes: the system's blue in one dialog, an accent tint elsewhere, no focus ring in Settings | One drawn box, with a partial state and a ring ([before](dialogs/remove-merged-list-before-dark.webp) → [after](dialogs/remove-merged-list-after-dark.webp)) |
| A name the service refuses still made a folder and a branch in the plan | "—" until the name is good |
| "9/19/2026", by the machine's locale | The app's own date style ("Sep 19") |
| "in use by fish (1): close its terminals first" did not say what | "Cannot remove shop", and the reason under it |
| Run workflow said "No workflow…" under a read error | Only the error |
| Sharing kept its refusal after the group was picked | It goes with the first change ([before](dialogs/sharing-form-before-light.webp) → [after](dialogs/sharing-form-after-light.webp)) |
| At 640 × 500 the last sections of Settings were under the foot; the language servers' column was one word wide | The sections have the dialog's whole height, beside the title and the foot (37.18), and scroll in a lower window; the servers' facts go under their boxes |
| Ten hosts, a long state in a narrow column | The state takes the row's free width ([before](dialogs/hosts-ten-before-dark.webp) → [after](dialogs/hosts-ten-after-dark.webp)) |
| "Check…" and "Fetch…" had no button's look; "Open settings file" and "Reset all" were as wide as the section; "Take it" and "Keep both" touched | Each is a button of its own size; the two choices are apart |
| A disabled option looked like any other; a number past its bounds was not marked | Quiet text; `aria-invalid` and the field's mark |
| Uninstall's warning and red missed AA on One Light (left by 34.2) | Both are ink now; axe checks the dialogs in the four themes |
| The outline's kinds and hints were out of axe's check (left by 35.1) | `--text-2`, and `--text` on the selected row; the whole palette is checked |
| A message in Settings covered the foot's Close; one beside a dialog was hardly read | It sits above the foot; the dimming gives way to it (§1) |
| A session's title, an account or a script longer than its menu | One line, cut at its end, whole in its tooltip |
| The menu of the terminal on the right, and its submenu, went under the side panel (main's too) | It is drawn over the window, as a table's is |
| The bell's rows, in the same menu grammar | [before](dialogs/bell-away-open-before-dark.webp) → [after](dialogs/bell-away-open-after-dark.webp) |

## 3. Motion

Dialogs, Settings, menus, selects and the palette open and close at once, as [motion.md](motion.md)
says. Two things move. A dialog that grows glides to its new place (120 ms, on `margin-top`: motion.md
allows it, and on `translate` it would fight the browser's scroll to the focused field). A toast arrives in
140 ms; one that leaves fades in 120 ms while the others close the gap. Under reduced motion neither
moves (`e2e/toasts.e2e.ts`).

## 4. Under One's themes

The structure holds ([dialog](dialogs/delete-worktree-initial-after-one-dark.webp),
[palette](dialogs/palette-empty-after-one-light.webp),
[Settings](dialogs/dialog-window-after-one-dark.webp),
[menu](dialogs/menu-worktree-linked-after-one-light.webp)): the focus is their blue, the buttons keep
R's form. Their files no longer set `colors.backdrop`, so the dimming is the frame's.

## 5. Review of the touched code (D33.5)

- The palette, the two pickers and New worktree's branches had four copies of the same list and keys;
  they share `src/ui/Picker.tsx`. Settings' rows of two to four choices share `src/ui/Segments.tsx`; New
  worktree's and Add project's, which switch the form under them, were left as they were.
- `Question.safe` is gone: every question that set it was a confirmation, and all open on Cancel.
- The mock ends a closed tab's held terminal when its worktree or project goes, as the service does
  (36.20).
- Assertions moved to the new roles, words and colours (`option` for `button`, "Run dev" for "Run: dev", a
  menu's active item on `--selected`). 16.1's check of a disabled deleting button now reads an outline: its
  exact colour, no fill, and at least 2.5:1 as seen on the foot (2:1 before), in four themes, not two; a
  button that deletes is checked to be the dialog's own, at 4.5:1. No button has the `danger` class but a
  pull request's Close, the one the stylesheet still knows; the themes' `--danger-hover` stays, unused:
  a theme of a user's may set it.
- Computed styles were compared with main's, element by element, in the inventory's states in
  Hive Dark (346 of 351; the others do not load there): the
  shared shape of the menus had taken the bell's list its 400 px and its height, and the agents' menu its
  340 px, and the rows of the palette and of the branches had lost the pointer. All are back
  (`e2e/surfaces.e2e.ts`).
- Biome's `noDescendingSpecificity` **warnings on `src/styles.css` went from 63 to 89**. They are not
  errors and lint passes, but 35.2 had kept them level. The file's order would have to change to bring
  them down; that is not done here.

## 6. Shared primitives changed

`Dialog` (its header with a subject, `Fact`, `Submit`, `SUBMIT`, the key caps), `Picker`, `Segments`; `.primary` and `.secondary`
everywhere; `input[type="checkbox"]` everywhere but in a rendered Markdown, whose task list keeps its
own (20.6); `Notice.detail`; `placeMenu`. Measures and tokens are in `docs/ui-reference.md`.

## 7. On probation (identity Q9), for the human in the real app

Built, not approved: 3 and 4; 7, menus without icons (7.7); 8, the toast;
11, a field's error in ink. **10, the styled tooltip, is not built**: tooltips are still the system's.
**6, Settings as a view (#47), was rejected** on 2026-12-27 (§10).

## 8. Proposed changes (wait for the human)

- **changes #1 — a composite field takes the 2 px focus ring** (carried from
  [terminals.md](terminals.md) §8). The folder and branch pickers, the find bars and the terminal's
  search show their focus as a 1 px border, as the prototype draws it; every other field has 2 px.
  *Recommended: 2 px for all of them at once.* It moves a pattern of the prototype, so it is not done.

## 9. Left to other passes

- **38.15 (flows):** at 640 px wide an account's name is still cut in its field ("Persona"); short
  sections leave most of the pane empty.
- **38.16 (words, accessibility):** a folder that does not exist shows the system's own words ("No such
  file or directory (os error 2)"); a theme that can't be used is said twice, by a toast and under the
  select; text fields and checkboxes do not change under the pointer; the multi-line fields keep the
  WebView's grip and the plugins' "Log" its triangle; the specificity warnings of §5.
- **Kept:** the title bar's update button is the one filled button left (33.19).

## 10. Settings is a dialog again (37.18)

The human saw Settings as a view in v0.41.0 and asked for the dialog back, as #47 says: the terminals
behind it must show a font, a cursor or a theme as it changes. Only the container went back; 36.1's
rows, keys, segments, search, foot and messages stay.

- **Place and size:** where the other dialogs open (88 px from the top, centred when there is no room),
  760 px wide as before 36.1 and 608 px tall in every section, so it does not move from one to another.
- **At 640 × 500:** the sections take the dialog's whole height, beside the title and the foot, not
  between them, so the thirteen of them are in view
  ([dark](dialogs/settings-dialog-640x500-dark.webp), [light](dialogs/settings-dialog-640x500-light.webp)).
- **Behind it:** the frame's colour at 30 %, compared at 0, 20, 30 and 45 % over a full terminal in
  Hive Dark and Hive Light. At 78 % a colour can't be judged; at 45 % the terminal's colours are visibly
  washed out, most in Hive Light; at 0 and 20 % the window looks as if it could still be used. Its
  surface being the panes' own, the dialogs' shadow (`--elevation-dialog`) sets it apart.
- **Messages** are still drawn in it, above its foot, where their buttons work.

## 11. CPU and memory (37.7)

A dialog of this pass's shell, 600 px wide: one table of the open terminals, each unfolding to its
processes, and one of what closed terminals left behind, the numbers in tabular figures at the right.

- **At 1440 × 900:** [dark](dialogs/resources-dark.webp), [light](dialogs/resources-light.webp).
- **At 640 × 500** the body scrolls between the title and the foot
  ([dark](dialogs/resources-640x500-dark.webp), [light](dialogs/resources-640x500-light.webp)).
- **End** asks first, on Cancel, over the dialog that stays where it was
  ([dark](dialogs/resources-end-dark.webp), [light](dialogs/resources-end-light.webp)).

# UI reference: design tokens and glossary

> **Proposal pending human approval — stands in for the missing `docs/prototype/README.md`.**
> Extracted by an agent from `docs/prototype/HiveApp.dc.html`, `Hive Protótipo.dc.html` and `StateIcon.dc.html` (read as source). Decisions #23 (dark theme, Zed / One Dark look), #32 (prototype is the reference), #34 (UI in English, one glossary) and #35 (shortcuts) apply. Where the prototype and #35 disagree on shortcuts, #35 wins. Once the human approves, this file (or its content moved to `docs/prototype/README.md`) is the vocabulary for every screen.

The tokens live as CSS custom properties in `src/styles.css`, with Hive Dark's values (a new install's theme, 33.20); the theme shown sets them (30.5). Every theme key, the variable it sets and how to write a theme: [Themes](themes.md).

## Design tokens

### Surfaces and text

| Token | Value | Use (prototype label) |
|---|---|---|
| `--bg` | `#282C33` | Terminal / background ("Terminal / fundo"), active tab, text fields |
| `--panel` | `#2F343E` | Sidebar, tab bar, right panel, dialogs ("Painel") |
| `--bar` | `#3B414D` | Title bar and status bar ("Barra de título / status") |
| `--hover` | `#363C46` | Hover ("Hover"); also the subtle border |
| `--selected` | `#454A56` | Selected row, active icon button, scrollbar thumb ("Selecionado"): the prototype's 10 px scrollbars on every platform, macOS too (D20.5); the thumb is `--selected-hover` on hover, no track, a transparent corner |
| `--selected-hover` | `#4F5563` | Hover on a selected-colored button ("New worktree" chip) |
| `--frame-hover`, `--frame-selected`, `--frame-selected-hover` | `color-mix()` | The frame's own steps (34.1): `--text` at 4 %, 8 % and 12 % over `--bar` (title bar, status bar) or `--window` (sidebar), set on `.titlebar`, `.statusbar` and `.sidebar` and used only by their rows and buttons (tree rows, the bell, the sidebar's and status bar's buttons, the space select's trigger); a list or popover that opens from the frame keeps `--hover` and `--selected` |
| `--border` | `#464B57` | Borders ("Borda") |
| `--border-subtle` | `#363C46` | Inner separators ("sutil") |
| `--tree-line` | `#4A505C` | Subagent tree lines, Claude Code box border |
| `--focus` | `#74ADE8` | Focus ring ("Foco"): the accent's colour (33.19, changes #4; the prototype's `#47679E` was 2.20:1 on `--panel`), One Light `#3D5BCC`; a theme that sets no `colors.focus` gets its own accent. `inset 0 0 0 var(--focus-w)` on a row, a tab or a ghost button; a text field's is its border in `--focus` and `0 0 0 calc(var(--focus-w) - var(--border-w))` outside it, `--focus-w` in all; a primary or secondary button's is outside it, past `--ring-gap` |
| `--accent` | `#74ADE8` | Primary action ("Ação primária") |
| `--accent-hover` | `#8BBBEE` | Primary button hover |
| `--on-accent` | `#1F2329` | Text on the primary button |
| `--text` | `#DCE0E5` | Text ("Texto") |
| `--text-2` | `#A9AFBC` | Secondary text ("Secundário") |
| `--text-3` | `#9A9EAB` | Tertiary text ("Terciário"); One Light `#626469`. 33.19 (changes #2): AA on `--bg` and `--panel` in both themes, 3:1 or more on every surface (the prototype's `#878A98` was 3.64:1 on `--panel`) |
| `--text-4` | `#5D636F` | Breadcrumb separators, diff line numbers, kbd borders |
| `--active-line` | `rgba(255,255,255,0.04)` | The editor's cursor line and its line number (14.3, the number in `--text`); translucent so a selection under it still shows. One Light: `rgba(0,0,0,0.04)` |
| `--editor-selection` | `#294279` | The editor's and viewer's selected text (15.1): a blue as dark as One Dark's own `#3E4451`, which was nearly an added line's grey in the diff (36.5); under the cursor line's `--active-line`. One Light: `#5C78E23D` (Zed's, as the terminal's selection) |
| `--close-hover` | `#C42B1C` | Window close button hover (its cross `--on-close-hover`, `#FFFFFF`) |
| `--accent-disabled` | `#3E4A5C` | Disabled primary button (with `--text-3` text); One Light `#CDD3E8` (30.5d) |
| `--on-accent-border` | `rgba(31,35,41,0.35)` | A kbd chip's border on the primary button |
| `--danger-hover` | `#DB8A8E` | Danger button hover, both themes |
| `--warning-surface` / `--warning-border` | `rgba(222,193,132,0.10)` / `0.28` | The editor's conflict banner |
| `--match` | `rgba(222,193,132,0.3)` | Search result highlights in lists |
| `--backdrop` | the theme's `panel` | Behind a modal dialog: the frame's colour (36.1), drawn at 78 %, at 45 % beside a message, at 30 % behind Settings (37.18), not at all behind the themes' list |
| `--shadow` / `--shadow-picker` / `--shadow-toast` | `rgba(0,0,0,0.45)` / `0.4` / `0.3` | Shadow colours (dialogs and popovers / the picker / the terminal's search bar); their geometry is the `--elevation-*` tokens' (below) |

Since 30.5a no colour outside these tokens is written in `src/styles.css`; a web page's white under the Preview is the token `--page-bg` (33.1), and the checks under an SVG's image `--svg-check` and `--svg-check-alt` (38.22). Other values seen: canvas behind the prototype `#1B1E23` (not used in the app), dialog shadow `0 16px 40px`, picker shadow `0 12px 32px`, pending chip `rgba(222,193,132,0.10)` background (`0.18` hover) and `0.28` border, sidebar resize hover `rgba(71,103,158,0.6)`.

### Agent states (color + state cell, TODO 7.6, 33.20)

Each state is drawn as its **state cell** (`StateCell` in `src/shell/StateCell.tsx`, 33.20; the family the human approved on 2026-12-20, `docs/review/design/identity.md` §5.1): the logo's six-sided cell, with mass as the variable, 14 px (11 px on a subagent's line, heavier strokes), in its state's colour token. It leads an agent's row in the tree, an agent's tab (only an agent's tab has something in front of its name; the one exception is the left half of a split pair, which keeps the split mark, `.tab-split`, whatever the tab), the bell's list, the send picker, the sessions list and the empty screen's legend of the nine states. The four amber cells fill with `--amber`, are edged with `--amber-edge` and cut out in `--amber-ink` (a theme that leaves them out gets its permission colour and `--presence-ink`). A state the app does not know draws the idle cell in the muted text, named "Unknown state". Motion (33.23, `docs/review/design/motion.md`): only the working cell's core breathes (`--duration-breath`, in a box of its own, `.cell-breath`); out of focus it rests; under reduced motion it is still. A cell arrives once (`--duration-arrive`, opacity and scale from .6, `--ease-out`; under reduced motion a fade) when the service calls about its agent (`agent_state` with an `alert`: the store's `callSeq` and `agentCalls`, `useArrival` in `StateCell.tsx`); never on a first render, a snapshot, an interrupt or a change without a call. The bell's count arrives the same way when a call takes it from none.

| Token | Color | Cell | Urgency |
|---|---|---|---|
| `--state-permission` | `#DEC184` | solid with a bar (waiting for permission) · two lines (waiting for plan approval) · "?" (waiting for your answer) | high · alert (bell) |
| `--state-error` | `#D07277` | broken in four by a cross | high · alert (bell) |
| `--state-you` | `#E08A5A` | its lower half filled | medium (an interrupt: no alert) |
| `--state-working` | `#74ADE8` | a solid core, breathing | low |
| `--state-subagents` | `#B477CF` | three small cores | low |
| `--state-idle` | `#A1C181` | empty, thin | none |
| `--state-ended` | `#878A98` | a dash | none |

Hive Dark and Hive Light use three colours: neutral (working, with subagents, idle, ended), amber (the three requests and waiting for you) and red (error).

One Light's state colours (33.19, changes #3), each 3:1 or more as an icon on `--bg`, `--panel`, `--bar`, `--hover` and `--selected`: permission `#887215`, error `#CB4633`, you `#A06622`, working `#4C6ADF`, subagents `#A449AB`, idle `#527E47`, ended `#717379`; its git colours are the same ones (modified, deleted, renamed, added).

Git status colors in the files panel: modified `#DEC184`, added `#A1C181`, deleted `#D07277` (strikethrough). Diff backgrounds: added `rgba(161,193,129,0.12)`, removed `rgba(208,114,119,0.12)`, hunk header (collapsed lines) `--diff-hunk` `rgba(116,173,232,0.08)` with `--diff-hunk-text` (`#74ADE8`, One Light `#3350BF`) text.

Diff colors (28.6, the `appearance.diff_colors` setting, "Diff colors" in Settings → Appearance), the theme's `colorblind_vars` in place of the standard ones when Color-blind (30.5d), used by the diff view, the editor's gutter markers (14.4) and the files and Diff panels (status letters, names, `+a −d` counts):

| Token | Standard, One Dark | Standard, One Light | Color-blind, One Dark | Color-blind, One Light |
|---|---|---|---|---|
| `--diff-added` | `#A4C384` | `#406338` | `#85BEFF` | `#0B56B5` |
| `--diff-modified` | `#DEC184` | `#6C5910` | `#E5C890` | `#6B5800` |
| `--diff-removed` | `#F5A3A7` | `#A03728` | `#F7AD6E` | `#943F00` |
| `--diff-renamed` | `#8FBDED` | `#264BD7` | `#B4BAC6` | `#55575C` |
| `--diff-added-line` / `--diff-added-text` | `#A1C181` at `0x1F` / `0x40` alpha | same | `--diff-added` at `0x1F` / `0x40` alpha | same |
| `--diff-removed-line` / `--diff-removed-text` | `#D07277` at `0x1F` / `0x40` alpha | same | `--diff-removed` at `0x1F` / `0x40` alpha | same |
| `--diff-moved` | `#B4BAC6` | `#54575F` | same | same |
| `--diff-moved-line` | `--diff-moved` at `0x28` alpha | at `0x24` alpha | same | same |

Standard (28.24): the git status colors' hues, lightened in One Dark and darkened in One Light until they pass AA; the line tints stay the git colors'. Color-blind: added blue, removed orange, modified a yellow, renamed grey (blue is added's). In both palettes each color passes WCAG AA (4.5:1) as text on `--bg`, `--panel`, `--hover` and `--selected`, and `--text` passes on each line tint over `--bg`, in both themes: `src/contrast.test.ts`, with the reusable `passesAA` / `contrast` of `src/contrast.ts`.

Code in the editor, the diff and the Markdown preview (14.6, 28.25, 30.5a): `codeHighlighter` (`src/viewer/languages.ts`) gives each token a `tok-*` class, One Dark's highlight groups rule for rule, and `src/styles.css` colours each class with its group's tokens: `--syn-keyword`, `--syn-name`, `--syn-function`, `--syn-constant`, `--syn-type`, `--syn-operator`, `--syn-comment`, `--syn-string`, `--syn-plain` (definitions and separators in the editor, and its text outside any token), `--syn-invalid` (`#C678DD`, `#E06C75`, `#61AFEF`, `#D19A66`, `#E5C07B`, `#56B6C2`, `#7F848E`, `#98C379`, `#ABB2BF`, `#FFFFFF`); One Light uses Atom One Light's, darkened until each passes AA on its background (30.5b, Q10). Each group also has `--syn-<group>-style` (`italic` or `normal`) and `--syn-<group>-weight` (`bold` or `normal`); comments are italic.

`color-scheme` follows the theme (D20.5): `dark` in One Dark, `light` in One Light, so anything still native (a `<select>`'s popup, date inputs) matches the page.

### Typography

The UI's face is **Atkinson Hyperlegible Next** (33.20, the human's Q6 of `docs/review/design/identity.md`; OFL), weights 400/500/600, the official webfonts of `googlefonts/atkinson-hyperlegible-next` at commit `7925f50f`, unchanged, in `src/assets/fonts/` with their licence; the UI's mono is IBM Plex Mono, 400/500/600, bundled with `@fontsource/ibm-plex-mono` (no Google Fonts). Atkinson's figures are proportional: counts and times are set in tabular figures (`font-variant-numeric: tabular-nums`). The terminal and the editor use **Hive Mono** (IBM Plex Mono with Fira Code ligatures, renamed for the OFL; regular and bold) with **Symbols Nerd Font** as the fallback for Nerd Font icons and **Twemoji** (36.8, Mozilla's COLR font, CC BY 4.0; **Twemoji Text** in the editor, the same file with a smaller range) for emoji, all in `src/assets/fonts/` (built by `scripts/build-terminal-font.sh`, licences next to them); the editor via `--font-code`.

| Token | Size | Use |
|---|---|---|
| `--fs-title` | 15px / 500 | Empty-state title |
| `--fs-body` | 13px, line-height 18px | Base UI text; 13 / 500 for project names, 13 / 600 dialog title |
| `--fs-small` | 12px | Labels, metadata, bars, hints |
| `--fs-mono` | 12.5px mono | Worktree and branch names, tabs, text fields |
| `--fs-meta` | 11px | Time since, row badges, mono metadata |
| `--fs-kbd` | 10.5px mono | Keyboard hints (`<kbd>`-like chips) |
| `--fs-badge` | 10px | A badge's count or initials (33.1) |
| `--fs-h1` / `--fs-h2` / `--fs-h3` | 20 / 16 / 14px | A Markdown document's headings (33.1) |
| `--fs-button-small` | 11.5px | Small buttons, segmented control, the pickers' foot |
| `--lh-body` | 18px | Body text's line height |
| `--fs-code` / `--lh-code` | 12px / 18px | The editor's text (`--font-code`) |
| — | 13px mono, line-height 19px | Terminal text |

### Radii and sizes

| Token | Value | Use |
|---|---|---|
| `--radius-sm` | 3px | Kbd chips, checkbox, branch list rows |
| `--radius` | 4px | Buttons, text fields |
| `--radius-md` | 6px | Cards, Claude Code boxes; dialogs, the palette, menus and toasts (36.1) |
| `--radius-lg` | 10px | The panes (34.5) |
| `--bar-h` | 34px | Title bar, sidebar header, tab bar, right panel header |
| `--status-h` | 24px | Status bar |
| `--row-project-h`, `--row-worktree-h`, `--row-subagent-h`, `--row-file-h`, `--row-picker-h`, `--row-branch-h` | 26, 24, 18, 22, 30, 24px | The row heights below |
| `--button-h` / `--button-ghost-h` | 28px / 24px | Primary and secondary buttons / ghost buttons |
| `--field-h` | 28px | Text fields and selects |
| `--dialog-top` / `--dialog-label-w` | 88px / 136px | Where a dialog, the palette and the pickers all open, from the top / a dialog's column of names, left of their values (36.1) |
| `--space-1` … `--space-8` | 2, 4, 6, 8, 10, 12, 16, 24px | The spacing scale: every padding, margin and gap is a step of it or a named measure (33.1: the tree's indents, `--list-indent`; the prototype's own 1, 3, 5, 7 and 14px went onto the scale in 33.19, changes #1: an icon and its label 6px apart, the dialogs' and the empty state's rhythm 16px, a two-line row's lines 2px apart); `src/tokens.test.ts` keeps every spacing, type, radius, border, shadow, duration and colour on tokens (a rule's own token too; widths and heights are not checked), [design-system.md](review/design/design-system.md) lists them all |
| `--border-w` / `--focus-w` | 1px / 2px | Every border / the focus ring's thickness (2px since 33.19, changes #4) |
| `--border-w-thick` / `--ring-gap` | 2px / 2px | A selection, drop or toast stripe, an attention outline / the gap before a button's outer focus ring (33.1) |
| `--elevation-popover`, `--elevation-dialog`, `--elevation-picker`, `--elevation-bar` | `0 8px 24px`, `0 16px 40px`, `0 12px 32px`, `0 4px 12px` | Shadows with their colour token: menus, popovers and toasts / dialogs / the picker / the terminal's search bar (33.1) |
| `--duration-arrive`, `--duration-quick`, `--duration-busy`, `--duration-breath` | 140ms, 120ms, 1.2s, 2.8s | What the app brings arriving (a call's cell in the tree, on a tab and the bell's count, 33.23; a toast, 36.1), a dialog or the other toasts gliding into place and a toast fading, the indeterminate progress bar (33.1), the working cell's breath (33.20) |
| `--ease-out` | `cubic-bezier(0.2, 0, 0, 1)` | Every finite motion's curve (33.23), a program's progress fill stepping too (over `--duration-quick`, 34.2) |
| `--tab-h` / `--tab-min-w` | 30px / 96px | A tab's height on the strip (the open one is a pixel taller, joined to the pane) / the least width of a plain tab under load before the strip scrolls; a labelled or ended one keeps its chip and notes whole and is that much wider (34.2) |
| `--split-pad` / `--terminal-scrollbar-out` | 14px / 7px | Beside each pane of a split, at the outer edges and on the divider's two sides / how far xterm's scrollbar is past its pane's edge: a terminal's text is centred in its pane, and what floats over it keeps to the text (`--text-inset`, 38.23) |
| `--sidebar-w` | 264px | Sidebar width (resizable 200–440 in the prototype) |
| `--right-w` | 380px | Right panel width (resizable 280–640), a 36px rail of view icons included (25.3). With the view closed only the rail shows, 36px wide, no icon selected (26.12). Tab order: the rail, then the X, then the view; closed, the rail alone. Where the open view leaves the terminal area less than 200px, opening or going to a tab, a file or an agent puts it aside until there is room (38.15) |

Row heights: project 26px, worktree 24px, subagent line 18px, file row 22px, picker row 30px, branch row 24px. Indents: project 6px, worktree 20px, agent 40px, subagent 56px. Buttons: primary/secondary 28px high (empty-state primary 30px), ghost 24px, icon 26×24, window buttons 46px wide. Text fields 28px. Dialogs, the palette and the pickers 600px wide, 88px from the top (36.1); one whose rows unfold (`.dialog.unfolds`: CPU and memory, Usage history) keeps that top and grows down to 24px from the window's bottom, then its body scrolls (38.24). Settings is a dialog in the same place (#47, 37.18), 760 × 608px in every section and `--elevation-dialog` around it, less where the window is smaller: its sections on the frame's colour at its left, 168–190px wide and as tall as it, all in view at 640 × 500.

Icons (7.7): Phosphor only (`@phosphor-icons/react`), regular weight at 14px (`ICON` in `src/shell/icons.tsx`), `currentColor`, `aria-hidden` when decorative, and an accessible name (`title` or `aria-label`) on icon-only buttons. Exceptions: chevrons and stepper carets 10px bold, inline plus/check beside text 12px, the title bar's update and bell 16px bold, the window buttons light, empty-state icons 28px light (the prototype's). The scale is 10, 12, 14, 16 and 28 (33.1, `src/tokens.test.ts`). Agent states are Hive's own drawings, the state cells (above, 33.20). Files and folders in the file tree use `@react-symbols/icons`; the logo is not drawn inside the window (33.20). No leading icons on context-menu items, Settings' sections or the palette's headings (36.1; an agent's state cell, and a kind's mark where a list mixes kinds, stay).

## Glossary (PT → EN)

### Core terms

| Portuguese | English | Notes |
|---|---|---|
| projeto | project | A folder inside WSL |
| worktree | worktree | Not translated |
| agente | agent | Rows show the agent as "Claude" |
| subagente | subagent | One quiet line under its agent: its type, no prefix (9.35); "subagent" when it has no type |
| terminal | terminal | |
| branch | branch | |
| pendente / pendência | pending | An agent in a high-urgency state |
| painel direito | right panel | |
| barra lateral | sidebar | |
| barra de título | title bar | |
| barra de status | status bar | |
| aba | tab | |
| padrão / principal (branch) | default | Badge next to the default branch |

### Agent states

| Portuguese | English (label) |
|---|---|
| aguardando permissão | waiting for permission |
| aguardando aprovação do plano | waiting for plan approval |
| aguardando resposta | waiting for your answer |
| erro | error |
| aguardando você | waiting for you |
| trabalhando | working |
| com subagentes | running subagents |
| ocioso | idle |
| encerrado | ended |

Labels are lowercase in rows (as in the prototype), sentence case in headings and legends.

### Title bar and status bar

| Portuguese | English |
|---|---|
| Minimizar | Minimize |
| Maximizar | Maximize |
| Fechar | Close |
| WSL: Ubuntu | WSL: Ubuntu |
| conectado | connected |
| (new) conectando | connecting |
| (new) versão incompatível | version mismatch |
| (new) desconectado | disconnected |
| (new) As versões do app e do serviço hive diferem (block title) | The app and the hive service versions differ |
| (new) Conexão com o serviço hive perdida (block title) | Lost the connection to the hive service |
| (new) Reconectar | Reconnect |
| Distribuição WSL conectada (tooltip) | WSL connection |
| N agente ativo / N agentes ativos | 1 active agent / N active agents |

### Sidebar

| Portuguese | English |
|---|---|
| N pendente / N pendentes | 1 pending / N pending |
| Ir para o próximo agente pendente (F8) | Go to the next pending agent (F8) |
| Nenhuma pendência | Nothing pending |
| (new) As teclas no alto da lista do sino (39.14) | next pending F8 · go back Ctrl+Shift+R |
| Projeto (button) | Project |
| Adicionar projeto (tooltip) | Add project (Ctrl+Shift+O) |
| Nenhum projeto | No projects |
| Nova worktree (Alt+N) | New worktree (Ctrl+Shift+N) |
| 14 min · 1 h · agora | 14 min · 1 h · now |
| Arraste para redimensionar | Drag to resize |
| (new) Atualizar worktrees (tooltip, not in the prototype) | Refresh worktrees |
| (new) Recolher / Expandir \<projeto\> (chevron label) | Collapse / Expand \<project\> |
| (new) Conflitos (the mark on a worktree's row, 37.11) | Conflicts with fix-login: 2 files · Changed by both, too large to compare, with fix-login: 1 file |
| (new) Lista de conflitos (its dialog; its note; the palette) | Conflicts of \<worktree\> · Not compared with 3 other worktrees: git failed or took too long · Changed by both, too large to compare, with \<worktree\>: 1 file · not in this worktree · show the worktree · Show conflicts |

### Terminal area

| Portuguese | English |
|---|---|
| Novo terminal (Alt+T) | New terminal (Ctrl+Shift+T) |
| Fechar terminal | Close terminal |
| (new) Nenhum terminal na worktree (its two buttons, 39.14) | No terminal in \<worktree\> · New terminal · New chat |
| (new) Claude sem os hooks do Hive (a note on its tab, 39.14) | not followed |
| (new) Terminal encerrado (its last line; its tab says "exited", 39.14) | [exited with code 1] · [exited] |

### Worktree picker (Ctrl+Shift+T)

| Portuguese | English |
|---|---|
| Abrir terminal na worktree… | Open a terminal in worktree… |
| Nenhuma worktree encontrada | No worktrees found |
| navegar | navigate |
| abrir terminal | open (36.1: every picker's foot names its own action in a word: run, go, use, open) |
| fechar | close |

### Empty state (screen 1e)

| Portuguese | English |
|---|---|
| Nenhum projeto aberto | No project open |
| Adicione um projeto para acompanhar os agentes que rodam nas worktrees dele. | Add a project to follow the agents running in its worktrees. |
| Adicionar projeto · Ctrl O | Add project · Ctrl+Shift+O |
| O projeto é uma pasta dentro do WSL, por exemplo: | A project is a folder inside WSL, for example: |
| /home/usuario/projetos/loja | /home/user/projects/shop |

### Add project dialog (new: the prototype has no screen for it; it follows the new-worktree dialog)

| Portuguese | English |
|---|---|
| Adicionar projeto | Add project |
| Pasta no WSL | Folder in WSL |
| /home/usuario/projetos/loja (placeholder) | /home/user/projects/shop |
| Um repositório git, ou qualquer pasta dentro dele: o repositório inteiro é adicionado. | A git repository, or any folder inside one: the whole repository is added. |
| Cancelar · Esc | Cancel · Esc |
| Adicionar projeto · Enter | Add project · Enter |

Refusals are the service's `message`, shown as is (e.g. "cannot open /x: No such file or directory (os error 2)").

### Right panel: files and diff (screen 1g, Stage 3)

| Portuguese | English |
|---|---|
| Arquivos e diff | Files and diff |
| Todos | All |
| Mostrar todos os arquivos | Show all files |
| Alterados | Changed |
| Mostrar só arquivos alterados | Show only changed files |
| Recolher (Alt+B) | Close (Ctrl+Shift+B): closes the view, the rail stays (26.12) |
| N arquivo alterado / N arquivos alterados | 1 file changed / N files changed |
| Sem alterações | No changes |
| Nenhuma alteração nesta worktree. | No changes in this worktree. |
| Fechar diff | Close diff |
| (new) Comentários abertos (the count under the Comments icon, 39.14) | Comments (3 open); past 99, "99+" under the icon |
| Sem alterações neste arquivo. | No changes in this file. |
| Selecione um projeto ou agente para ver os arquivos. | Select a project or agent to see its files. |
| M / A / D | M / A / D (git status letters, unchanged) |

### New worktree dialog (screens 1c/1d)

| Portuguese | English |
|---|---|
| Nova worktree | New worktree |
| Fechar (Esc) | — (36.1: no cross in a dialog's corner; Cancel in its foot names Esc) |
| Projeto | Project |
| Nome da worktree | Worktree name |
| ex.: fix-carrinho | e.g. fix-cart |
| Use apenas letras minúsculas, números, hífen, ponto ou sublinhado. | The CLI's: `invalid worktree name "<name>": use lowercase letters, digits, '.', '_' and '-', starting with a letter or digit` |
| Já existe uma worktree com esse nome. | The CLI's: `worktree "<name>" already exists at <path>` |
| Branch de origem | Base branch |
| Filtrar branches locais e remotas | Filter local and remote branches |
| Locais | Local |
| Remotas | Remote |
| principal | default |
| Nenhuma branch encontrada | No branches found |
| Abrir terminal na nova worktree | Open a terminal in the new worktree |
| Pasta: | folder (in the dialog's foot, 36.1) |
| Branch: | branch |
| (a partir de main) | (from main) |
| \<nome\> | \<name\> |
| Cancelar · Esc | Cancel · Esc |
| Criar worktree · Enter | Create worktree · Enter |
| (new) Criada \<caminho\> (after create, only when the service sent notes) | Created \<path\> |
| (new) Fechar · Enter | Close · Enter |

The validation and create messages are the service's, worded as `hive worktree create` prints them (#33, TODO 1.6); the dialog shows them as is. The notes after a create are the CLI's stderr lines without the `hive: ` prefix.

### Style sheet labels (screen 1f, reference only)

Superfícies e texto → Surfaces and text · Estados do agente — cor + forma → Agent states: color + shape · Tipografia → Typography · Componentes base → Base components · Item da árvore → Tree item · Aba → Tab · Botão → Button · Campo de texto → Text field · primário · secundário · fantasma · ícone → primary · secondary · ghost · icon · padrão · foco · erro → default · focus · error · ativa · hover · inativa → active · hover · inactive.

Terminal content in the prototype (Claude Code output, sample code) is sample data and is not translated.

## Shortcuts (#35, not the prototype)

| Action | Shortcut | Prototype had |
|---|---|---|
| Next pending agent, the most urgent first (36.14) | F8 (macOS: ⇧⌘J or F8, which is Play/Pause on a Mac's keyboard) | F8 |
| Back to where you were before visiting agents (36.14) | Ctrl+Shift+R | — |
| Switch to an agent visited lately; Enter goes to the previous one (36.16) | Ctrl+Shift+E | — |
| Go to the agent in place 1–9 (36.16) | Ctrl+Shift+1 … 9 (macOS: ⌃⌘1 … ⌃⌘9) | — |
| Put the agent shown in place 1–9, or take it out of its own (36.16) | Ctrl+Alt+1 … 9 (macOS: ⌃⌥⌘1 … ⌃⌥⌘9) | — |
| Command palette | Ctrl+Shift+P | — |
| Worktree picker → new terminal | Ctrl+Shift+T | Alt+T |
| Split terminal | Ctrl+Shift+D | — |
| Search the focused terminal (17.21) | Ctrl+Shift+F (macOS: ⌘F or ⇧⌘F) | — |
| New worktree | Ctrl+Shift+N | Alt+N |
| Show or hide the side panel's view | Ctrl+Shift+B | Alt+B |
| Add project | Ctrl+Shift+O | Ctrl+O |
| Next / previous diagnostic of the file, in the editor (30.4b) | Alt+F8 / Alt+Shift+F8 | — |
| Copy / paste in the terminal | Ctrl+Shift+C / Ctrl+Shift+V (macOS: ⌘C / ⌘V) | — |
| Open a file whose path a terminal printed (36.19) | Ctrl+click (macOS: ⌘-click) | — |
| Next / previous occurrence of the symbol under the cursor, in the editor (30.2b) | F7 / Shift+F7 | — |
| Go to definition / find all references, in the editor (30.3; ⌘-click or Ctrl+click on a name too) | F12 / Shift+F12 | — |
| Show completions, in the editor (31.5; they also open while typing), Ctrl+Space on macOS too | Ctrl+Space | — |
| Move in the tree | ↑ ↓ ← → Enter | same |

macOS only (D17.2, 17.14, D18.10), none reaching the shell as typed (Fn + an arrow only outside the alternate screen):

| Action | Shortcut |
|---|---|
| New terminal in the selected worktree (none selected: the worktree picker) | ⌘T |
| New worktree | ⌘N (beside ⇧⌘N) |
| Close the tab shown (a file with unsaved edits asks) | ⌘W |
| Show tab 1–9 of the bar | ⌘1 … ⌘9 |
| Next / previous tab (wrapping) | ⌃Tab / ⌃⇧Tab, or ⇧⌘] / ⇧⌘[ |
| Terminal font bigger / smaller / the settings' size (every terminal, until restart) | ⌘= / ⌘- / ⌘0, or a trackpad pinch on the terminals |
| Scroll the scrollback a page up / down, to the top / bottom (in the alternate screen the program's PageUp/PageDown/Home/End) | fn↑ / fn↓ / fn← / fn→ |
| Clear the focused terminal | ⌘K |
| Line start / line end / delete to the line start (sends Ctrl+A / Ctrl+E / Ctrl+U) | ⌘← / ⌘→ / ⌘⌫ |

The terminal's search bar sits at the top right of the pane it searches: a field, the count ("3 of 12", "No results", "1000+" past the highlight limit), "Match case" (Aa), next / previous and close. It searches up from the newest output, as iTerm2 and Ghostty do: typing finds the newest match, Enter (next, the up arrow) the older one, Shift+Enter (previous, the down arrow) the newer one; Esc closes it and gives the keyboard back to the terminal, leaving the current match selected. Matches are tinted with the theme's yellow, the current one stronger and outlined.

Option-drag selects text even inside a program that takes the mouse. Option types accents unless the Terminal setting "Option as Meta" (macOS only, off by default) makes that Option key Meta: Off, Left Option, Right Option or Both (D20.1). Enter (and Esc in the review comment) that ends a composition (a dead key such as ´ ~ ^, or an IME) is the composition's, never the field's action.

Tooltips show the shortcut in parentheses, e.g. "Close (Ctrl+Shift+B)"; buttons show it as a kbd chip (e.g. "Ctrl+Shift+O"). On macOS every Ctrl+Shift+letter is Cmd+Shift+letter, shown as "⇧⌘O", and Ctrl+S is "⌘S". The settings' Shortcuts section lists the platform's commands (on macOS with the table above).

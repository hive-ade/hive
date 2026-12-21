#!/usr/bin/env python3
"""Direction B's theme pair, written from OKLCH so that it can be tuned: python3 palette.py -> theme.json"""
import json, sys
sys.path.insert(0, "@ROOT@/identity-src/tools")
from ok import oklch, cr
def c(L, C, H): return oklch(L, C, H)[0]
def fit(C, H, surfaces, ratio, light_text, lo=0.2, hi=0.98):
    """The L closest to the surfaces (least contrast) that still reaches the ratio on all of them."""
    Ls = [x/1000 for x in range(int(lo*1000), int(hi*1000), 2)]
    ok = [L for L in Ls if all(cr(c(L, C, H), s) >= ratio for s in surfaces)]
    return c(min(ok) if light_text else max(ok), C, H)
NH = 255  # the neutrals' hue (a breath of cool); chroma near zero

# ── Hive Dark ──────────────────────────────────────────────────────────────
D = {}
D["--bg"] = "#0f1012"; D["--panel"] = "#15171a"; D["--bar"] = "#1b1d21"
D["--hover"] = "#1e2024"; D["--selected"] = "#272a2f"; D["--selected-hover"] = "#30333a"
D["--border"] = "#2e3137"; D["--border-subtle"] = "#212328"; D["--tree-line"] = "#3a3d44"
DS = [D[k] for k in ("--bg", "--panel", "--bar", "--hover", "--selected")]
D["--text"] = "#f2f3f5"; D["--text-2"] = c(0.80, 0.006, NH); D["--text-3"] = fit(0.008, NH, DS, 4.6, True); D["--text-4"] = c(0.47, 0.008, NH)
D["--accent"] = "#f2f3f5"; D["--accent-hover"] = "#ffffff"; D["--accent-disabled"] = "#34373d"; D["--on-accent"] = "#0f1012"; D["--on-accent-border"] = "#0f101259"
D["--focus"] = "#f2f3f5"; D["--focus-w"] = "2px"
# states: spread in hue AND lightness (amber lightest, red and violet darkest), each >= 4.5 on every surface
D["--state-permission"] = c(0.844, 0.157, 88)
D["--state-you"] = c(0.742, 0.154, 56)
D["--state-error"] = c(0.684, 0.190, 16)
D["--state-working"] = c(0.766, 0.103, 243)
D["--state-subagents"] = c(0.678, 0.157, 316)
D["--state-idle"] = c(0.842, 0.093, 148)
D["--state-ended"] = fit(0.008, NH, DS, 4.6, True)
# git / diff: amber stays out of it (P3): modified is blue, renamed is teal
D["--git-added"] = c(0.80, 0.120, 150); D["--git-modified"] = c(0.78, 0.105, 245); D["--git-deleted"] = c(0.72, 0.160, 22); D["--git-renamed"] = c(0.80, 0.090, 200)
D["--diff-added"] = c(0.83, 0.120, 150); D["--diff-modified"] = c(0.80, 0.100, 245); D["--diff-removed"] = c(0.76, 0.140, 22); D["--diff-renamed"] = c(0.82, 0.085, 200)
D["--diff-added-line"] = D["--git-added"] + "1f"; D["--diff-added-text"] = D["--git-added"] + "40"
D["--diff-removed-line"] = D["--git-deleted"] + "1f"; D["--diff-removed-text"] = D["--git-deleted"] + "40"
D["--diff-hunk"] = "#f2f3f50d"; D["--diff-hunk-text"] = D["--text-2"]
D["--match"] = c(0.78, 0.105, 245) + "4d"; D["--warning-surface"] = D["--state-permission"] + "14"; D["--warning-border"] = D["--state-permission"] + "47"
D["--active-line"] = "#ffffff0a"; D["--editor-selection"] = "#2f3a4d"
D["--backdrop"] = "#000000a6"; D["--shadow"] = "#00000099"; D["--shadow-picker"] = "#00000099"; D["--shadow-toast"] = "#00000066"
D["--danger-hover"] = c(0.78, 0.15, 22)
# syntax: quiet, one lightness band, every token >= 4.5 on --bg
D.update({"--syn-plain": c(0.86, 0.008, NH), "--syn-keyword": c(0.76, 0.095, 285), "--syn-name": c(0.80, 0.060, 15), "--syn-function": c(0.80, 0.085, 240),
          "--syn-constant": c(0.80, 0.070, 60), "--syn-type": c(0.82, 0.070, 190), "--syn-operator": c(0.74, 0.010, NH), "--syn-string": c(0.82, 0.085, 145),
          "--syn-comment": c(0.62, 0.010, NH), "--syn-invalid": c(0.72, 0.19, 22), "--syn-comment-style": "normal"})
pres = [(22, .15), (60, .13), (95, .13), (150, .12), (200, .10), (245, .12), (305, .14), (350, .12)]
for i, (h, ch) in enumerate(pres): D[f"--presence-{i}"] = c(0.76, ch, h)
D["--presence-ink"] = "#0f1012"
DT = {"background": D["--bg"], "foreground": c(0.90, 0.006, NH), "cursor": "#f2f3f5", "cursorAccent": D["--bg"], "selectionBackground": "#333a48",
      "black": "#1b1d21", "red": c(0.72, 0.150, 22), "green": c(0.80, 0.110, 150), "yellow": c(0.84, 0.110, 90), "blue": c(0.77, 0.105, 245), "magenta": c(0.76, 0.115, 310), "cyan": c(0.81, 0.080, 200), "white": c(0.84, 0.006, NH),
      "brightBlack": fit(0.008, NH, [D["--bg"]], 4.6, True), "brightRed": c(0.79, 0.130, 22), "brightGreen": c(0.87, 0.110, 150), "brightYellow": c(0.90, 0.100, 92), "brightBlue": c(0.84, 0.085, 245), "brightMagenta": c(0.83, 0.095, 310), "brightCyan": c(0.88, 0.070, 200), "brightWhite": "#ffffff",
      "matchBackground": "#33415c", "activeMatchBackground": "#4d6494", "activeMatchBorder": "#f2f3f5", "matchOverviewRuler": c(0.78, 0.105, 245), "activeMatchColorOverviewRuler": "#f2f3f5",
      "scrollbarSliderBackground": "#272a2f", "scrollbarSliderHoverBackground": "#30333a", "scrollbarSliderActiveBackground": "#30333a"}

# ── Hive Light ────────────────────────────────────────────────────────────────
L = {}
L["--bg"] = "#fdfdfc"; L["--panel"] = "#f5f5f3"; L["--bar"] = "#ececea"
L["--hover"] = "#eeeeeb"; L["--selected"] = "#e3e3e0"; L["--selected-hover"] = "#d9d9d5"
L["--border"] = "#d3d3cf"; L["--border-subtle"] = "#e5e5e2"; L["--tree-line"] = "#c9c9c5"
LS = [L[k] for k in ("--bg", "--panel", "--bar", "--hover", "--selected")]
L["--text"] = "#111214"; L["--text-2"] = c(0.40, 0.006, NH); L["--text-3"] = fit(0.008, NH, LS, 4.6, False); L["--text-4"] = c(0.70, 0.006, NH)
L["--accent"] = "#111214"; L["--accent-hover"] = "#2b2d31"; L["--accent-disabled"] = "#c9c9c5"; L["--on-accent"] = "#fdfdfc"; L["--on-accent-border"] = "#fdfdfc59"
L["--focus"] = "#111214"; L["--focus-w"] = "2px"
L["--state-permission"] = c(0.50, 0.103, 88)
L["--state-you"] = c(0.44, 0.135, 40)
L["--state-error"] = c(0.51, 0.200, 19)
L["--state-working"] = c(0.40, 0.150, 260)
L["--state-subagents"] = c(0.50, 0.210, 312)
L["--state-idle"] = c(0.47, 0.100, 156)
L["--state-ended"] = fit(0.008, NH, LS, 4.6, False)
L["--git-added"] = c(0.48, 0.125, 150); L["--git-modified"] = c(0.47, 0.150, 255); L["--git-deleted"] = c(0.47, 0.180, 25); L["--git-renamed"] = c(0.47, 0.090, 205)
L["--diff-added"] = c(0.43, 0.115, 150); L["--diff-modified"] = c(0.42, 0.150, 255); L["--diff-removed"] = c(0.43, 0.170, 25); L["--diff-renamed"] = c(0.42, 0.085, 205)
L["--diff-added-line"] = c(0.60, 0.15, 150) + "24"; L["--diff-added-text"] = c(0.60, 0.15, 150) + "47"
L["--diff-removed-line"] = c(0.60, 0.19, 25) + "1f"; L["--diff-removed-text"] = c(0.60, 0.19, 25) + "40"
L["--diff-hunk"] = "#1112140a"; L["--diff-hunk-text"] = L["--text-2"]
L["--match"] = c(0.62, 0.15, 255) + "40"; L["--warning-surface"] = c(0.80, 0.15, 85) + "2e"; L["--warning-border"] = c(0.62, 0.13, 80) + "80"
L["--active-line"] = "#0000000a"; L["--editor-selection"] = "#cfdcf5"
L["--backdrop"] = "#11121466"; L["--shadow"] = "#0000002e"; L["--shadow-picker"] = "#0000002e"; L["--shadow-toast"] = "#00000024"
L["--danger-hover"] = c(0.40, 0.17, 25)
L.update({"--syn-plain": c(0.26, 0.008, NH), "--syn-keyword": c(0.42, 0.170, 285), "--syn-name": c(0.42, 0.130, 10), "--syn-function": c(0.44, 0.150, 250),
          "--syn-constant": c(0.44, 0.100, 60), "--syn-type": c(0.44, 0.085, 195), "--syn-operator": c(0.42, 0.010, NH), "--syn-string": c(0.44, 0.110, 148),
          "--syn-comment": c(0.50, 0.010, NH), "--syn-invalid": c(0.50, 0.20, 25), "--syn-comment-style": "normal"})
for i, (h, ch) in enumerate(pres): L[f"--presence-{i}"] = c(0.46, min(ch + .03, .17), h)
L["--presence-ink"] = "#fdfdfc"
LT = {"background": L["--bg"], "foreground": c(0.24, 0.006, NH), "cursor": "#111214", "cursorAccent": L["--bg"], "selectionBackground": "#cfdcf5",
      "black": "#111214", "red": c(0.50, 0.185, 25), "green": c(0.50, 0.130, 150), "yellow": c(0.52, 0.110, 80), "blue": c(0.50, 0.160, 255), "magenta": c(0.50, 0.170, 310), "cyan": c(0.50, 0.090, 205), "white": c(0.50, 0.008, NH),
      "brightBlack": fit(0.008, NH, [L["--bg"]], 4.6, False), "brightRed": c(0.43, 0.170, 25), "brightGreen": c(0.42, 0.115, 150), "brightYellow": c(0.44, 0.095, 78), "brightBlue": c(0.42, 0.150, 255), "brightMagenta": c(0.42, 0.160, 310), "brightCyan": c(0.42, 0.080, 205), "brightWhite": c(0.32, 0.008, NH),
      "matchBackground": "#dbe5f8", "activeMatchBackground": "#a9c1ee", "activeMatchBorder": "#111214", "matchOverviewRuler": c(0.50, 0.160, 255), "activeMatchColorOverviewRuler": "#111214",
      "scrollbarSliderBackground": "#1112142e", "scrollbarSliderHoverBackground": "#11121452", "scrollbarSliderActiveBackground": "#11121452"}

SHAPE = {"--radius-sm": "2px", "--radius": "2px", "--radius-md": "2px", "--radius-lg": "3px",
         "--font-sans": '"Instrument Sans", system-ui, sans-serif'}
D.update(SHAPE); L.update(SHAPE)
TERM_FONT = '"Martian Mono", "Symbols Nerd Font", monospace' if "--martian-terminal" in sys.argv else None
theme = {"name": "Hive Dark / Hive Light", "dark": {"vars": D, "terminal": DT}, "light": {"vars": L, "terminal": LT}}
if TERM_FONT:
    theme["dark"]["font_family"] = TERM_FONT; theme["light"]["font_family"] = TERM_FONT
    D["--font-code"] = TERM_FONT; L["--font-code"] = TERM_FONT
json.dump(theme, open(__file__.rsplit("/", 1)[0] + "/theme.json", "w"), indent=1)
print("wrote theme.json")

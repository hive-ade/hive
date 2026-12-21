#!/usr/bin/env python3
"""Direction D (Moderna): "Hive Dark" / "Hive Light" -> theme.json.
Neutral surfaces separated by lightness, one amber that only means "an agent needs you", red for error."""
import json, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent.parent / "tools"))
import ok

MONO = sys.argv[1] if len(sys.argv) > 1 else "Geist Mono"
NH = 265          # the neutrals' hue: a breath of cool, so the amber is the only warm thing on screen
def n(L, C=0.0015): return ok.oklch(L, C, NH)[0]
def c(L, C, H): return ok.oklch(L, C, H)[0]
def fit(L, C, H, surfaces, ratio, step):
    """Moves L by step until the colour reaches the ratio on every surface."""
    for _ in range(200):
        h = ok.oklch(L, C, H)[0]
        if all(ok.cr(h, s) >= ratio for s in surfaces): return h
        L += step
    raise SystemExit(f"cannot fit {C} {H} on {surfaces}")

STEPS = {}
def build(dark):
    s = +0.005 if dark else -0.005
    W, P, R = (n(.225), n(.278), n(.318)) if dark else (n(.955, .001), n(.995, .0005), "#ffffff")
    hover, sel, selh = (n(.338), n(.360), n(.388)) if dark else (n(.928), n(.898), n(.868))   # the worst case: on the raised surface (dark), on the window (light)
    # the same two steps on the other surfaces, so hover and selection weigh the same everywhere (set in the skin, never lighter in dark / darker in light than the checked ones)
    steps = {"window": (n(.262), n(.296), n(.328)), "pane": (n(.312), n(.342), n(.372))} if dark else {"pane": (n(.958), n(.928), n(.900))}
    surf = [P, R, W, hover, sel]
    text = n(.955) if dark else n(.215, .003)
    text2 = fit(.80 if dark else .40, .003, NH, surf, 6.0, s)
    text3 = fit(.68 if dark else .50, .003, NH, surf, 4.5, s)
    text4 = n(.56) if dark else n(.66)
    amber = fit(.815 if dark else .58, .155 if dark else .125, 78 if dark else 72, surf, 3.0, s)
    red = fit(.70 if dark else .56, .17 if dark else .19, 22, surf, 3.0, s)
    ink = W if dark else "#ffffff"
    if not dark:  # the white label on an amber or red fill
        for _ in range(60):
            if ok.cr(ink, amber) >= 4.5: break
            L, C, H = ok.tolch(amber); amber = ok.oklch(L - .005, C, H)[0]
    work = fit(.80 if dark else .42, .003, NH, surf, 3.0, s)
    idle = fit(.66 if dark else .52, .003, NH, surf, 3.0, s)
    ended = fit(.56 if dark else .56, .003, NH, surf, 3.0, s)
    tsurf = [P, R, hover, sel]
    g = dict(added=(150, .115 if dark else .13), modified=(252, .10 if dark else .13), removed=(20, .13 if dark else .17), renamed=(205, .085 if dark else .10))
    git = {k: fit(.76 if dark else .56, C, H, surf, 3.0, s) for k, (H, C) in g.items()}
    diff = {k: fit(.78 if dark else .50, C, H, tsurf, 4.5, s) for k, (H, C) in g.items()}
    syn = {  # few hues, low chroma; the comment is the quietest thing that still passes
     "plain": n(.90) if dark else n(.26, .005), "keyword": (300, .085), "name": (252, .045), "function": (252, .10), "constant": (25, .09),
     "type": (200, .075), "operator": (NH, .012), "string": (150, .095), "comment": (NH, .006), "invalid": (25, .18)}
    synv = {k: (v if isinstance(v, str) else fit((.80 if dark else .50) if k != "comment" else (.62 if dark else .56), v[1] * (1 if dark else 1.35), v[0], [P], 4.5 if k != "invalid" else 4.5, s)) for k, v in syn.items()}
    pres = [fit(.78 if dark else .50, .10 if dark else .13, H, [P], 3.0, s) for H in (15, 50, 95, 150, 190, 250, 300, 345)]
    v = {
     "--bg": P, "--panel": R, "--bar": W, "--hover": hover, "--selected": sel, "--selected-hover": selh,
     "--border": "#ffffff21" if dark else "#0000001f", "--border-subtle": "#ffffff14" if dark else "#00000012", "--tree-line": n(.42) if dark else n(.80),
     "--focus": text, "--accent": text, "--accent-hover": "#ffffff" if dark else n(.32, .005), "--accent-disabled": n(.40) if dark else n(.84),
     "--on-accent": W if dark else "#ffffff", "--on-accent-border": (W if dark else "#ffffff") + "59",
     "--text": text, "--text-2": text2, "--text-3": text3, "--text-4": text4,
     "--close-hover": "#c42b1c", "--on-close-hover": "#ffffff", "--danger-hover": c(.76, .15, 22) if dark else c(.48, .19, 25),
     "--warning-surface": "#ffffff0d" if dark else "#0000000a", "--warning-border": "#ffffff29" if dark else "#00000024", "--match": (c(.80, .10, 252) if dark else c(.55, .13, 252)) + "4d",
     "--backdrop": "#00000073" if dark else "#1a1b1e40", "--shadow": "#00000059" if dark else "#1a1b1e29", "--shadow-picker": "#00000059" if dark else "#1a1b1e29", "--shadow-toast": "#00000040" if dark else "#1a1b1e1f",
     "--active-line": "#ffffff0a" if dark else "#0000000a", "--editor-selection": c(.42, .05, 255) if dark else c(.88, .04, 255),
     "--state-permission": amber, "--state-you": amber, "--state-error": red, "--state-working": work, "--state-subagents": work, "--state-idle": idle, "--state-ended": ended,
     **{f"--presence-{i}": p for i, p in enumerate(pres)}, "--presence-ink": W if dark else "#ffffff",
     "--git-added": git["added"], "--git-modified": git["modified"], "--git-deleted": git["removed"], "--git-renamed": git["renamed"],
     "--diff-added": diff["added"], "--diff-modified": diff["modified"], "--diff-removed": diff["removed"], "--diff-renamed": diff["renamed"],
     "--diff-added-line": git["added"] + "1c", "--diff-added-text": git["added"] + "3d", "--diff-removed-line": git["removed"] + "1c", "--diff-removed-text": git["removed"] + "3d",
     "--diff-hunk": git["modified"] + "12", "--diff-hunk-text": diff["modified"],
     **{f"--syn-{k}": h for k, h in synv.items()}, "--syn-comment-style": "normal",
     # this direction's own: the bright amber fill of a state glyph, its edge (the accessible amber) and the ink on it
     "--amber": c(.815, .155, 78) if dark else c(.80, .16, 78), "--amber-edge": amber, "--amber-ink": n(.20) if dark else n(.20, .01), "--error-ink": n(.20) if dark else "#ffffff",
     "--window": W, "--pane": P, "--raised": R,
     "--font-sans": '"Inter", system-ui, sans-serif', "--font-mono": f'"{MONO}", monospace', "--font-code": f'"{MONO}", "Symbols Nerd Font", monospace',
     "--radius-sm": "4px", "--radius": "6px", "--radius-md": "8px", "--radius-lg": "10px", "--focus-w": "2px",
     "--button-h": "28px", "--field-h": "28px",
    }
    def a(L, C, H): return fit(L, C, H, [P], 4.5, s)
    t = {
     "background": P, "foreground": n(.93) if dark else n(.24, .005), "cursor": text, "cursorAccent": P, "selectionBackground": c(.42, .05, 255) if dark else c(.88, .04, 255),
     "black": n(.36) if dark else n(.24, .005), "red": a(.72 if dark else .52, .16, 22), "green": a(.78 if dark else .50, .13, 150), "yellow": a(.83 if dark else .52, .12, 92),
     "blue": a(.74 if dark else .50, .12, 252), "magenta": a(.76 if dark else .50, .12, 310), "cyan": a(.80 if dark else .50, .09, 200), "white": a(.80 if dark else .45, .004, NH),
     "brightBlack": a(.62 if dark else .56, .006, NH), "brightRed": a(.78 if dark else .46, .15, 22), "brightGreen": a(.85 if dark else .44, .13, 150), "brightYellow": a(.89 if dark else .46, .12, 92),
     "brightBlue": a(.81 if dark else .44, .11, 252), "brightMagenta": a(.83 if dark else .44, .11, 310), "brightCyan": a(.87 if dark else .44, .08, 200), "brightWhite": "#ffffff" if dark else n(.17, .005),
     "matchBackground": c(.42, .06, 252) if dark else c(.90, .05, 252), "activeMatchBackground": c(.50, .09, 252) if dark else c(.80, .09, 252), "activeMatchBorder": c(.74, .12, 252) if dark else c(.50, .14, 252),
     "matchOverviewRuler": c(.74, .12, 252) if dark else c(.50, .14, 252), "activeMatchColorOverviewRuler": c(.81, .11, 252) if dark else c(.44, .14, 252),
     "scrollbarSliderBackground": "#ffffff1f" if dark else "#00000026", "scrollbarSliderHoverBackground": "#ffffff38" if dark else "#00000040", "scrollbarSliderActiveBackground": "#ffffff38" if dark else "#00000040",
    }
    STEPS["dark" if dark else "light"] = steps
    return {"vars": v, "terminal": t, "font_family": f'"{MONO}", "Symbols Nerd Font", monospace'}

out = {"name": "Hive Dark / Hive Light", "dark": build(True), "light": build(False)}
(HERE / "theme.json").write_text(json.dumps(out, indent=1))
SEL = {"window": ".titlebar,.sidebar,.statusbar", "pane": ".terminals,.right-panel"}
css = ""
for m in ("dark", "light"):
    for k, (h, se, sh) in STEPS[m].items():
        css += ",".join(f':root[data-appearance="{m}"] {x}' for x in SEL[k].split(",")) + f"{{--hover:{h};--selected:{se};--selected-hover:{sh}}}\n"
(HERE / "surfaces.css").write_text(css)
(HERE / "steps.json").write_text(json.dumps(STEPS))
for m in ("dark", "light"):
    v = out[m]["vars"]; print(m, {k: v[k] for k in ("--bar", "--bg", "--panel", "--hover", "--selected", "--text", "--text-2", "--text-3", "--state-permission", "--state-error", "--state-working", "--state-idle", "--state-ended", "--amber")})

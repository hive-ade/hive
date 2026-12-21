#!/usr/bin/env python3
"""Direction A's cell glyphs (states) and core icons, on a 16x16 grid. Stroke = currentColor."""
import json, math, sys
sys.path.insert(0, "@ROOT@/identity-src/logo")
from marks import hexpts, rpoly, hexpath

C = 8.0
def cell(r=6.3, rad=1.3): return hexpath(C, C, r, rad)
S = 'fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"'
OUT = cell()
SOLID = hexpath(C, C, 7.05, 1.5)   # the solid cell is the outline's outer edge
PERIM = 6 * 6.3 - 4                 # ~ the outline's length (rounded corners)

G = {}
# working: a faint wall and a travelling dash
G["working"] = f'<path d="{OUT}" {S} opacity=".36"/><path class="a-dash" d="{OUT}" {S} pathLength="60" stroke-dasharray="20 40"/>'
# with subagents: the cell with three inside
tri = [(8, 5.55), (5.9, 9.2), (10.1, 9.2)]
G["with_subagents"] = f'<path d="{OUT}" {S}/>' + "".join(f'<circle cx="{x}" cy="{y}" r="1.2" fill="currentColor"/>' for x, y in tri)
# the three "needs you, blocked": a solid honey cell with a cut-out glyph (fill = var(--amber), edge = currentColor)
def solid(cut):
    return f'<path d="{SOLID}" fill="var(--amber, currentColor)" stroke="var(--amber-edge, currentColor)" stroke-width="1" stroke-linejoin="round" transform="translate(8 8) scale(.93) translate(-8 -8)"/>{cut}'
INK = 'var(--amber-ink, currentColor)'
G["waiting_permission"] = solid(f'<circle cx="8" cy="6.55" r="1.95" fill="{INK}"/><path d="M7.2,7.6h1.6l.85,3.75h-3.3Z" fill="{INK}"/>')
G["waiting_plan"] = solid(f'<path d="M5.3,6.35h5.4M5.3,9.65h3.3" fill="none" stroke="{INK}" stroke-width="1.7" stroke-linecap="round"/>')
G["waiting_answer"] = solid(f'<path d="M6.3,6.45a1.75,1.75 0 1 1 2.6,1.5c-.6.36-.9.7-.9,1.3" fill="none" stroke="{INK}" stroke-width="1.45" stroke-linecap="round"/><circle cx="8" cy="11.2" r=".95" fill="{INK}"/>')
# waiting for you: the cell and its occupant
G["waiting_you"] = f'<path d="{OUT}" {S}/><circle cx="8" cy="8" r="2.15" fill="currentColor"/>'
# error: the cell crossed
G["error"] = f'<path d="{OUT}" {S}/><path d="M6.05,6.05l3.9,3.9M9.95,6.05l-3.9,3.9" {S}/>'
# idle: an empty cell, ticked
G["idle"] = f'<path d="{OUT}" {S}/><path d="M5.75,8.2l1.6,1.6 2.9-3.3" {S}/>'
# ended: the capped cell
G["ended"] = f'<path d="{SOLID}" fill="currentColor" opacity=".55" transform="translate(8 8) scale(.93) translate(-8 -8)"/><path d="{OUT}" {S}/>'

I = {}   # the concept icons were cut in the second pass: Phosphor stays for everything but the states

def svg(body, size=16, extra=""):
    return f'<svg viewBox="0 0 16 16" width="{size}" height="{size}" fill="none" aria-hidden="true" {extra}>{body}</svg>'

if __name__ == "__main__":
    json.dump({"states": G, "icons": {k: {"name": v[0], "svg": v[1]} for k, v in I.items()}}, open(__file__.replace("glyphs.py", "glyphs.json"), "w"), ensure_ascii=False, indent=1)
    cols = {"working": "#75caf2", "with_subagents": "#bd81e1", "waiting_permission": "#f4b93c", "waiting_plan": "#f4b93c", "waiting_answer": "#f4b93c", "waiting_you": "#e07937", "error": "#ff8598", "idle": "#98df9a", "ended": "#849086"}
    lcols = {"working": "#0573aa", "with_subagents": "#6e228b", "waiting_permission": "#844c00", "waiting_plan": "#844c00", "waiting_answer": "#844c00", "waiting_you": "#bd5200", "error": "#a30038", "idle": "#2d8949", "ended": "#6d786e"}
    row = lambda cs, sz, st="": "".join(f'<span style="color:{cs[k]};{st}" title="{k}">{svg(G[k], sz)}</span>' for k in G)
    icons = lambda sz: "".join(f'<span title="{k}">{svg(v[1], sz)}</span>' for k, v in I.items())
    html = f'''<!doctype html><meta charset="utf-8"><style>body{{margin:0;font:12px -apple-system}}div{{padding:18px;display:flex;gap:18px;align-items:center}}
    .d{{background:#1a211c;color:#cbc8b6;--amber:#f4b93c;--amber-edge:#f4b93c;--amber-ink:#1a1606}}.l{{background:#f2efe3;color:#3c4c3f;--amber:#f4b93c;--amber-edge:#9c5e00;--amber-ink:#1a1606}}.g{{filter:grayscale(1)}}</style>
    <div class="d">{row(cols, 64)}</div><div class="d">{row(cols, 28)}{row(cols, 14)}</div><div class="d">{row(cols, 11)}</div><div class="d g">{row(cols, 28)}{row(cols, 14)}</div>
    <div class="l">{row(lcols, 64)}</div><div class="l">{row(lcols, 28)}{row(lcols, 14)}</div><div class="l g">{row(lcols, 28)}{row(lcols, 14)}</div>
    <div class="d">{icons(64)}</div><div class="d">{icons(28)}{icons(16)}</div><div class="l">{icons(28)}{icons(16)}</div>'''
    open(__file__.replace("glyphs.py", "glyphs.html"), "w").write(html)
    print("ok", len(G), len(I))

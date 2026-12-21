#!/usr/bin/env python3
"""R's state family: the cell of the Anel's geometry (a pointy-top hexagon on a 16 grid), with mass as the variable.
Stroke and plain fills = currentColor (the theme's state colour). The amber solids take --r-fill / --r-edge / --r-ink,
each falling back to currentColor or the frame, so the shapes hold under any theme.
  python3 glyphs.py            -> glyphs.json (+ variants.json for the test sheet)"""
import json, math, sys
from pathlib import Path
sys.path.insert(0, "@ROOT@/identity-src/logo")
from marks import hexpts, rpoly, hexpath
HERE = Path(__file__).resolve().parent
C = 8.0
SW = 'stroke-width="var(--r-sw,1.5)"'
def out(r=6.35, rad=1.0, cx=C, cy=C, sw=SW, extra=""):
    return f'<path d="{hexpath(cx, cy, r, rad)}" fill="none" stroke="currentColor" {sw} stroke-linejoin="round" {extra}/>'
def core(r, cx=C, cy=C, cls="r-core"):
    return f'<path class="{cls}" d="{hexpath(cx, cy, r, .55)}" fill="currentColor"/>'
FILL, EDGE, INK = "var(--r-fill,currentColor)", "var(--r-edge,currentColor)", "var(--r-ink,var(--bar))"
def solid(cut, r=6.85):
    return f'<path d="{hexpath(C, C, r, 1.15)}" fill="{FILL}" stroke="{EDGE}" stroke-width="1" stroke-linejoin="round"/>{cut}'

def clip(poly, n, d):
    """Sutherland-Hodgman: keep the part of poly where p·n <= d."""
    res = []
    for i in range(len(poly)):
        a, b = poly[i], poly[(i+1) % len(poly)]
        da, db = a[0]*n[0] + a[1]*n[1] - d, b[0]*n[0] + b[1]*n[1] - d
        if da <= 0: res.append(a)
        if (da < 0) != (db < 0) and da != db:
            t = da / (da - db); res.append((a[0] + (b[0]-a[0])*t, a[1] + (b[1]-a[1])*t))
    return res

G = {}
# idle: an empty cell, thin and dim
G["idle"] = out(sw='stroke-width="var(--r-sw-thin,1.3)"')
# working: an occupied cell; the core breathes
G["working"] = out() + core(3.1)
# with subagents: the cell occupied by three small ones (same silhouette as working: one group)
def trio(r=1.8, d=2.3):
    return out() + "".join(f'<path class="r-core" d="{hexpath(C + d*math.cos(math.radians(a)), C + d*math.sin(math.radians(a)), r, .35)}" fill="currentColor"/>' for a in (-90, 30, 150))
G["with_subagents"] = trio()
# waiting for you: half a cell of amber (your turn, nothing blocked)
a = 6.35*math.sqrt(3)/2
half = f"M{C-a:.2f},{C+.35:.2f}H{C+a:.2f}V{C+6.35/2:.2f}L{C:.2f},{C+6.35:.2f}L{C-a:.2f},{C+6.35/2:.2f}Z"
G["waiting_you"] = f'<path d="{half}" fill="{FILL}"/>' + out()
# the three that block on you: a solid cell, one bold cut each
G["waiting_permission"] = solid(f'<rect x="4.55" y="6.95" width="6.9" height="2.1" rx=".5" fill="{INK}"/>')
G["waiting_plan"] = solid(f'<rect x="4.7" y="5.25" width="6.6" height="1.9" rx=".45" fill="{INK}"/><rect x="4.7" y="8.85" width="4.1" height="1.9" rx=".45" fill="{INK}"/>')
G["waiting_answer"] = solid(f'<path d="M6.05,6.3a1.95,1.95 0 1 1 2.95,1.68c-.68.4-1,.78-1,1.42" fill="none" stroke="{INK}" stroke-width="1.75" stroke-linecap="round"/><circle cx="8" cy="11.75" r="1.05" fill="{INK}"/>')
# error: the cell broken in four by a cross that reaches the edges (structure, not an inner mark)
def broken(gap=2.5, slide=.75, r=7.1, rad=.9):
    hx = hexpts(C, C, r)
    u = (math.cos(math.radians(-60)), math.sin(math.radians(-60)))     # along the break ("/")
    n = (-u[1], u[0])                                                   # across it
    d0 = C*n[0] + C*n[1]
    p1 = clip(hx, n, d0 - gap/2); p2 = clip(hx, (-n[0], -n[1]), -(d0 + gap/2))
    p1 = [(x + u[0]*slide, y + u[1]*slide) for x, y in p1]; p2 = [(x - u[0]*slide, y - u[1]*slide) for x, y in p2]
    return "".join(f'<path d="{rpoly(p, rad)}" fill="currentColor"/>' for p in (p1, p2))
def quartered(gap=2.1, r=7.25, rad=.7):
    hx = hexpts(C, C, r); out_ = ""
    for s1 in (1, -1):
        for s2 in (1, -1):
            n1 = (s1*math.cos(math.radians(45)), s1*math.sin(math.radians(45))); n2 = (s2*math.cos(math.radians(135)), s2*math.sin(math.radians(135)))
            p = clip(clip(hx, n1, C*n1[0] + C*n1[1] - gap/2), n2, C*n2[0] + C*n2[1] - gap/2)
            out_ += f'<path d="{rpoly(p, rad)}" fill="currentColor"/>'
    return out_
G["error"] = quartered()
# ended: no cell, a short dash
G["ended"] = '<path d="M4.4,8H11.6" fill="none" stroke="currentColor" stroke-width="var(--r-sw-dash,1.8)" stroke-linecap="round"/>'

def broken2(gap=2.3, slide=.5, r=7.1, rad=.9, ang=-60):
    hx = hexpts(C, C, r)
    u = (math.cos(math.radians(ang)), math.sin(math.radians(ang))); n = (-u[1], u[0]); d0 = C*n[0] + C*n[1]
    p1 = clip(hx, n, d0 - gap/2); p2 = clip(hx, (-n[0], -n[1]), -(d0 + gap/2))
    p1 = [(x + u[0]*slide, y + u[1]*slide) for x, y in p1]; p2 = [(x - u[0]*slide, y - u[1]*slide) for x, y in p2]
    return "".join(f'<path d="{rpoly(p, rad)}" fill="currentColor"/>' for p in (p1, p2))
def subs_right(mr=4.6, cr=2.3):
    mx, my = 5.9, 8.0; ap = mr*math.sqrt(3)/2; d = ap + .75 + .75 + cr*math.sqrt(3)/2
    return out(mr, .8, mx, my) + core(2.1, mx, my) + f'<path d="{hexpath(mx + d, my, cr, .45)}" fill="currentColor"/>'
def subs_two(mr=4.6, cr=2.15):
    mx, my = 5.6, 8.0; ap = mr*math.sqrt(3)/2; d = ap + .75 + .7 + cr*math.sqrt(3)/2
    kids = "".join(f'<path d="{hexpath(mx + d*math.cos(math.radians(a)), my + d*math.sin(math.radians(a)), cr, .45)}" fill="currentColor"/>' for a in (-30, 30))
    return out(mr, .8, mx, my) + core(2.1, mx, my) + kids
def subs_lower():
    mx, my, mr = 7.0, 6.3, 5.0
    ap = mr*math.sqrt(3)/2; cr_ = 2.75; dist = ap + .75 + .85 + cr_*math.sqrt(3)/2
    return out(mr, .85, mx, my) + core(2.35, mx, my) + f'<path d="{hexpath(mx + dist*.5, my + dist*.866, cr_, .5)}" fill="currentColor"/>'
def subs_pair(r=3.9):
    # two occupied cells side by side, the second smaller: a parent and its child
    return out(4.4, .8, 5.3, 6.6) + core(2.0, 5.3, 6.6) + out(3.0, .6, 11.9, 11.2, sw='stroke-width="var(--r-sw,1.5)"') 
V = {  # variants, for the test sheet only
 "waiting_you/solid": f'<path d="{hexpath(C, C, 6.85, 1.15)}" fill="{FILL}" stroke="{EDGE}" stroke-width="1" stroke-linejoin="round"/>',
 "error/slash": broken2(2.3, 0),
 "error/slip": broken2(2.3, .45),
 "error/slabs": broken(),
 "error/flat": broken2(2.3, .9, ang=-30),
 "with_subagents/right": subs_right(),
 "with_subagents/two": subs_two(),
 "with_subagents/pair": subs_pair(),
 "with_subagents/lower": subs_lower(),
 "waiting_plan/tri": solid(f'<path d="M6.3,4.95V11.05L11.3,8Z" fill="{INK}" stroke="{INK}" stroke-width=".8" stroke-linejoin="round"/>'),
 "working/now": G["working"],
 "waiting_permission/now": G["waiting_permission"],
}
if __name__ == "__main__":
    (HERE / "glyphs.json").write_text(json.dumps(G, indent=0))
    (HERE / "variants.json").write_text(json.dumps(V, indent=0))
    print("ok", len(G), "glyphs;", {k: len(v) for k, v in G.items()})

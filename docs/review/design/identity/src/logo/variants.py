import math
from marks import *
V = {}
V["5a w15"] = hsinal()
V["5b w19 dot11"] = hsinal(w=19, R=42, dotr=11)
def brackets(frac=0.42, sw=11, R=38, dotr=10, hexdot=False):
    p = hexpts(48, 48, R)
    def lerp(a, b, t): return (a[0] + (b[0]-a[0])*t, a[1] + (b[1]-a[1])*t)
    l = [lerp(p[5], p[0], frac), p[5], p[4], lerp(p[4], p[3], frac)]
    r = [lerp(p[1], p[0], frac), p[1], p[2], lerp(p[2], p[3], frac)]
    d = lambda pts: "M" + "L".join(f"{x:.2f},{y:.2f}" for x, y in pts)
    o = f'<path d="{d(l)}{d(r)}" fill="none" stroke="currentColor" stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round"/>'
    o += (f'<path d="{hexpath(48,48,dotr+1.5,2.5)}" {HL}/>' if hexdot else f'<circle cx="48" cy="48" r="{dotr}" {HL}/>')
    return o
V["5c brackets .42"] = brackets()
V["5d brackets .25"] = brackets(0.25)
V["5e brackets .6 hexdot"] = brackets(0.6, hexdot=True)
def hs2(w=17, R=42, dotr=10.5, cut=1.0):
    # stems whose inner top/bottom corners are cut along the roof line: bolder, squarer
    p = hexpts(48, 48, R); ul, ll = p[5], p[4]
    s = (p[0][1] - ul[1]) / (p[0][0] - ul[0]) * cut
    left = [(ul[0], ul[1]), (ul[0]+w, ul[1] + s*w), (ll[0]+w, ll[1] - s*w), (ll[0], ll[1])]
    right = [(96-x, y) for x, y in left][::-1]
    return f'<path d="{rpoly(left, 4)}"/><path d="{rpoly(right, 4)}"/><circle cx="48" cy="48" r="{dotr}" {HL}/>'
V["5f w17 steep"] = hs2(cut=1.6)
def hs3(w=16, dotr=10):
    # tall stems (H proportions) with outward chamfers: a hexagon's silhouette cut by the H
    x0, x1, yt, yb = 16, 80, 12, 84; c = 9
    left = [(x0, yt + c), (x0 + w, yt), (x0 + w, yb), (x0, yb - c)]
    right = [(96-x, y) for x, y in left][::-1]
    return f'<path d="{rpoly(left, 3.5)}"/><path d="{rpoly(right, 3.5)}"/><circle cx="48" cy="48" r="{dotr}" {HL}/>'
V["5g tall chamfer"] = hs3()
def hs4():
    # the dot as states: ring
    return hsinal(dot=False, w=17, R=42) + f'<circle cx="48" cy="48" r="8" fill="none" stroke="var(--hl)" stroke-width="5.5"/>'
V["5h ring"] = hs4()
def anel2(g=0.2, sw=11, R=36, lit=0, dot=False):
    pts = hexpts(48, 48, R); out = ""
    for i in range(6):
        a, b = pts[i], pts[(i+1) % 6]
        p = (a[0] + (b[0]-a[0])*g, a[1] + (b[1]-a[1])*g); q = (a[0] + (b[0]-a[0])*(1-g), a[1] + (b[1]-a[1])*(1-g))
        col = 'stroke="var(--hl)"' if i == lit else 'stroke="currentColor"'
        out += f'<path d="M{p[0]:.2f},{p[1]:.2f}L{q[0]:.2f},{q[1]:.2f}" {col} stroke-width="{sw}" stroke-linecap="round" fill="none"/>'
    if dot: out += f'<circle cx="48" cy="48" r="7"/>'
    return out
V["4a"] = anel2()
V["4b thick g.24"] = anel2(0.24, 13, 35)
V["4c g.14"] = anel2(0.14, 10, 37)
V["4d dot"] = anel2(0.22, 11, 37, dot=True)
def hc(s=24, g=6, r=5.5, lit=4, shape="sq"):
    o = (96 - (3*s + 2*g)) / 2; out = ""
    for row in range(3):
        for col in range(3):
            if col == 1 and row != 1: continue
            x, y = o + col*(s+g), o + row*(s+g); idx = row*3 + col
            if idx == lit and shape == "dot": out += f'<circle cx="{x+s/2}" cy="{y+s/2}" r="{s/2}" {HL}/>'
            elif idx == lit and shape == "hex": out += f'<path d="{hexpath(x+s/2, y+s/2, s/2+2, 3)}" {HL}/>'
            else: out += f'<g {HL if idx == lit else ""}>{rrect(x, y, s, s, r)}</g>'
    return out
V["6a"] = hc()
V["6b tight"] = hc(26, 4, 4)
V["6c dot"] = hc(shape="dot")
V["6d hex"] = hc(shape="hex")
V["6e lit top-right"] = hc(lit=2)
def ent(R=36, sw=10, dotr=10):
    pts = hexpts(48, 50, R)
    seq = [pts[1], pts[2], pts[3], pts[4], pts[5], pts[0]]
    d = "M" + "L".join(f"{x:.2f},{y:.2f}" for x, y in seq)
    mx, my = (pts[0][0]+pts[1][0])/2 + 5, (pts[0][1]+pts[1][1])/2 - 8
    return f'<path d="{d}" fill="none" stroke="currentColor" stroke-width="{sw}" stroke-linejoin="round" stroke-linecap="round"/><circle cx="{mx:.2f}" cy="{my:.2f}" r="{dotr}" {HL}/>'
V["8a"] = ent()
def sv(body, size, ink="currentColor"):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="{size}" height="{size}" fill="{ink}" style="--hl:#f0a72a;color:{ink}">{body}</svg>'
cells = "".join(f'<div class="c"><div class="big">{sv(b,120)}</div><div class="row"><span class="d">{sv(b,48)}</span><span class="d">{sv(b,22)}</span><span class="d">{sv(b,16)}</span><span class="l">{sv(b,22,"#19181a")}</span><span class="l">{sv(b,16,"#19181a")}</span></div><b>{k}</b></div>' for k, b in V.items())
open("variants.html", "w").write(f'<!doctype html><meta charset="utf-8"><style>body{{margin:0;background:#141316;color:#eceae4;font:12px/1.4 -apple-system;padding:16px;display:grid;grid-template-columns:repeat(6,1fr);gap:10px}}.c{{background:#1d1c20;border:1px solid #2f2d33;border-radius:12px;padding:12px}}.big{{display:grid;place-items:center;height:140px}}.row{{display:flex;align-items:center;gap:8px;margin:6px 0 8px}}.row span{{display:grid;place-items:center;padding:5px;border-radius:6px}}.d{{background:#26252a}}.l{{background:#f1efe9}}</style>{cells}')

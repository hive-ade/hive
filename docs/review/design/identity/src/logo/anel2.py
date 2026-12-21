"""The Anel, fixed (round 2): five walls joined into one angular stroke and the sixth wall detached and lit.
Geometry on the 96 grid, as filled polygons (no strokes, no masks), so the two icon layers are plain paths."""
import math
from marks import hexpts, rpoly

def _unit(a, b):
    d = (b[0]-a[0], b[1]-a[1]); l = math.hypot(*d); return (d[0]/l, d[1]/l), l

def anel2(R=34.0, sw=12.0, gap=5.0, stub=None, push=0.0, rad=1.6, door_rad=None, cx=48.0, cy=48.0):
    """Returns (body_d, lit_d): path data. The lit wall is the upper right one (top vertex to upper right vertex).
    gap: the slit's width; stub: how much of the sixth wall stays on each corner (default: just the corner's mitre);
    push: how far the lit wall is pushed outward (0 = flush)."""
    k = (sw/2) / math.cos(math.radians(30))
    V = hexpts(cx, cy, R); O = hexpts(cx, cy, R + k); I = hexpts(cx, cy, R - k)
    u, L = _unit(V[0], V[1])
    n = (u[1], -u[0])                       # outward normal of the upper right wall (points up and right)
    if n[0]*(V[0][0]+V[1][0]-2*cx) + n[1]*(V[0][1]+V[1][1]-2*cy) < 0: n = (-n[0], -n[1])
    smin = (sw/2) * math.tan(math.radians(30))
    s = smin if stub is None else max(stub, smin)
    def P(t, side, off=0.0): return (V[0][0] + u[0]*t + n[0]*(side*sw/2 + off), V[0][1] + u[1]*t + n[1]*(side*sw/2 + off))
    body = [P(s, +1), O[0], O[5], O[4], O[3], O[2], O[1], P(L-s, +1), P(L-s, -1), I[1], I[2], I[3], I[4], I[5], I[0], P(s, -1)]
    # drop points that coincide (the minimal stub ends exactly on the inner corner)
    clean = []
    for p in body:
        if not clean or math.hypot(p[0]-clean[-1][0], p[1]-clean[-1][1]) > 0.05: clean.append(p)
    if math.hypot(clean[0][0]-clean[-1][0], clean[0][1]-clean[-1][1]) < 0.05: clean.pop()
    t1, t2 = s + gap, L - s - gap
    door = [P(t1, +1, push), P(t2, +1, push), P(t2, -1, push), P(t1, -1, push)]
    return rpoly(clean, rad), rpoly(door, rad if door_rad is None else door_rad)

def svg2(size, ink="currentColor", hl="#f0a72a", extra="", **kw):
    b, l = anel2(**kw)
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="{size}" height="{size}" {extra}><path d="{b}" fill="{ink}"/><path d="{l}" fill="{hl}"/></svg>'

def anel3(R=35.5, sw=12.5, g=0.23, join="round", cap="round", push=0.0, g_door=None, cx=48.0, cy=48.0):
    """The Anel as picked, with its five unlit walls joined: the two corners beside the lit wall stay open.
    Returns (body, lit) as SVG elements with a {c} colour slot (strokes)."""
    V = hexpts(cx, cy, R)
    def at(i, f): a, b = V[i % 6], V[(i+1) % 6]; return (a[0] + (b[0]-a[0])*f, a[1] + (b[1]-a[1])*f)
    start, end = at(1, g), at(5, 1-g)
    pts = [start, V[2], V[3], V[4], V[5], end]
    d = "M" + "L".join(f"{x:.2f},{y:.2f}" for x, y in pts)
    body = f'<path d="{d}" stroke="{{c}}" stroke-width="{sw}" stroke-linecap="{cap}" stroke-linejoin="{join}" stroke-miterlimit="4" fill="none"/>'
    gd = g if g_door is None else g_door
    p, q = at(0, gd), at(0, 1-gd)
    u, L = _unit(V[0], V[1]); n = (u[1], -u[0])
    if n[0]*(V[0][0]+V[1][0]-2*cx) + n[1]*(V[0][1]+V[1][1]-2*cy) < 0: n = (-n[0], -n[1])
    p = (p[0]+n[0]*push, p[1]+n[1]*push); q = (q[0]+n[0]*push, q[1]+n[1]*push)
    lit = f'<path d="M{p[0]:.2f},{p[1]:.2f}L{q[0]:.2f},{q[1]:.2f}" stroke="{{c}}" stroke-width="{sw}" stroke-linecap="{cap}" fill="none"/>'
    return body, lit

def anelx(R=34.0, sw=12.0, gap=5.0, rad=1.2, push=0.0, cx=48.0, cy=48.0):
    """Radial slits through the two corners: the sixth wall is the whole wall, a trapezoid."""
    k = (sw/2) / math.cos(math.radians(30))
    O = hexpts(cx, cy, R + k); I = hexpts(cx, cy, R - k)
    def sh(p, q, t):  # move p toward q by t
        u, L = _unit(p, q); return (p[0]+u[0]*t, p[1]+u[1]*t)
    h = gap / 2 / math.cos(math.radians(30))   # along the edge, for a slit of width `gap` across the bisector
    body = [sh(O[0], O[5], h), O[5], O[4], O[3], O[2], sh(O[1], O[2], h), sh(I[1], I[2], h), I[2], I[3], I[4], I[5], sh(I[0], I[5], h)]
    u, L = _unit(O[0], O[1]); n = (u[1], -u[0])
    if n[0]*(O[0][0]+O[1][0]-2*cx) + n[1]*(O[0][1]+O[1][1]-2*cy) < 0: n = (-n[0], -n[1])
    door = [sh(O[0], O[1], h), sh(O[1], O[0], h), sh(I[1], I[0], h), sh(I[0], I[1], h)]
    door = [(x+n[0]*push, y+n[1]*push) for x, y in door]
    return f'<path d="{rpoly(body, rad)}" fill="{{c}}"/>', f'<path d="{rpoly(door, rad)}" fill="{{c}}"/>'

def svg_of(pair, size, ink="currentColor", hl="#f0a72a", extra=""):
    b, l = pair
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="{size}" height="{size}" {extra}>{b.replace("{c}", ink)}{l.replace("{c}", hl)}</svg>'

def anelz(R=35.0, sw=12.5, g=0.23, rad=2.6, push=0.0, g_door=None, cx=48.0, cy=48.0):
    """Five walls joined into one angular piece (soft corners of radius `rad`), the sixth wall a separate bar.
    The two corners beside the sixth wall stay open, as in the drawing picked on 2026-12-20. Filled paths with a {c} slot."""
    k = (sw/2) / math.cos(math.radians(30))
    V = hexpts(cx, cy, R); O = hexpts(cx, cy, R + k); I = hexpts(cx, cy, R - k)
    def at(i, f): a, b = V[i % 6], V[(i+1) % 6]; return (a[0] + (b[0]-a[0])*f, a[1] + (b[1]-a[1])*f)
    def nrm(i):
        u, _ = _unit(V[i % 6], V[(i+1) % 6]); n = (u[1], -u[0]); m = at(i, .5)
        return n if n[0]*(m[0]-cx) + n[1]*(m[1]-cy) > 0 else (-n[0], -n[1])
    def off(p, n, d): return (p[0] + n[0]*d, p[1] + n[1]*d)
    s, e, n1, n5 = at(1, g), at(5, 1-g), nrm(1), nrm(5)
    body = [off(s, n1, sw/2), O[2], O[3], O[4], O[5], off(e, n5, sw/2), off(e, n5, -sw/2), I[5], I[4], I[3], I[2], off(s, n1, -sw/2)]
    gd = g if g_door is None else g_door
    p, q, n0 = at(0, gd), at(0, 1-gd), nrm(0)
    door = [off(p, n0, sw/2 + push), off(q, n0, sw/2 + push), off(q, n0, -sw/2 + push), off(p, n0, -sw/2 + push)]
    return f'<path d="{rpoly(body, rad)}" fill="{{c}}"/>', f'<path d="{rpoly(door, rad)}" fill="{{c}}"/>'

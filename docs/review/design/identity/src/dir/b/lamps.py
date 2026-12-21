#!/usr/bin/env python3
"""Direction B's lamps (the agent states as silhouettes) and core icons, as SVG on a 16 px grid.
Writes lamps.json {state: inner svg} and icons.json; imported by build scripts."""
import json
DIAMOND = "M8 .8 15.2 8 8 15.2 .8 8Z"
def masked(mid, shape, cut):
    return f'<mask id="{mid}" maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16"><rect width="16" height="16" fill="#000"/>{shape.replace("currentColor", "#fff")}<g fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="butt" stroke-linejoin="miter">{cut}</g></mask><rect width="16" height="16" fill="currentColor" mask="url(#{mid})"/>'
LAMPS = {
 # a ring with a quarter arc: the only lamp that turns
 "working": '<circle cx="8" cy="8" r="5.75" fill="none" stroke="currentColor" stroke-width="1.5" opacity=".38"/><path class="lamp-arc" d="M8 2.25A5.75 5.75 0 0 1 13.75 8" fill="none" stroke="currentColor" stroke-width="2.2"/>',
 # a ring holding three dots
 "with_subagents": '<circle cx="8" cy="8" r="6.25" fill="none" stroke="currentColor" stroke-width="1.5"/><circle cx="8" cy="5.2" r="1.35" fill="currentColor"/><circle cx="5.45" cy="9.6" r="1.35" fill="currentColor"/><circle cx="10.55" cy="9.6" r="1.35" fill="currentColor"/>',
 # solid diamonds: a keyhole, the lines of a plan, a question mark
 "waiting_permission": masked("lm-perm", f'<path d="{DIAMOND}" fill="currentColor"/>', '<circle cx="8" cy="6.7" r="1.15" fill="#000" stroke="none"/><path d="M8 7.2V10.9" stroke-width="1.7"/>'),
 "waiting_plan": masked("lm-plan", f'<path d="{DIAMOND}" fill="currentColor"/>', '<path d="M5.6 5.9H10.4M4.6 8H11.4M5.6 10.1H10.4" stroke-width="1.25"/>'),
 "waiting_answer": masked("lm-ans", f'<path d="{DIAMOND}" fill="currentColor"/>', '<path d="M6.3 6.4C6.3 5.2 7.1 4.6 8.05 4.6 9.1 4.6 9.8 5.3 9.8 6.2 9.8 7.5 8 7.4 8 9.1" stroke-width="1.4"/><rect x="7.25" y="10.3" width="1.5" height="1.5" fill="#000" stroke="none"/>'),
 # a solid disc: the lamp is on, it is your turn
 "waiting_you": '<circle cx="8" cy="8" r="6.25" fill="currentColor"/>',
 # a solid square with a cross
 "error": masked("lm-err", '<rect x="2" y="2" width="12" height="12" fill="currentColor"/>', '<path d="M5.4 5.4 10.6 10.6M10.6 5.4 5.4 10.6" stroke-width="1.7"/>'),
 # a small hollow circle: nothing to do
 "idle": '<circle cx="8" cy="8" r="3.25" fill="none" stroke="currentColor" stroke-width="1.5"/>',
 # a dash: over
 "ended": '<rect x="3.25" y="7.1" width="9.5" height="1.8" fill="currentColor"/>',
}
# the lamp reduced to its silhouette, for 6 px in the menu bar icon and the tightest strip
MINI = {
 "working": '<circle cx="8" cy="8" r="5.2" fill="none" stroke="currentColor" stroke-width="3"/>',
 "with_subagents": '<circle cx="8" cy="8" r="5.2" fill="none" stroke="currentColor" stroke-width="3"/><circle cx="8" cy="8" r="1.6" fill="currentColor"/>',
 "waiting_permission": f'<path d="{DIAMOND}" fill="currentColor"/>', "waiting_plan": f'<path d="{DIAMOND}" fill="currentColor"/>', "waiting_answer": f'<path d="{DIAMOND}" fill="currentColor"/>',
 "waiting_you": '<circle cx="8" cy="8" r="6.6" fill="currentColor"/>',
 "error": '<rect x="2" y="2" width="12" height="12" fill="currentColor"/>',
 "idle": '<circle cx="8" cy="8" r="3" fill="currentColor"/>',
 "ended": '<rect x="2" y="6.2" width="12" height="3.6" fill="currentColor"/>',
}
S = 'fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter"'
ICONS = {
 "agent": f'<g {S}><path d="M3 2.75V13.25M13 2.75V13.25"/></g><circle cx="8" cy="8" r="2.1" fill="currentColor"/>',
 "worktree": f'<g {S}><path d="M3.75 2V11.75H8.75M3.75 5.25H8.75"/><rect x="9.25" y="3.75" width="3" height="3"/><rect x="9.25" y="10.25" width="3" height="3"/></g>',
 "branch": f'<g {S}><path d="M4.5 5V11M11.5 5V6.5L4.5 9.5"/><rect x="3.25" y="2.25" width="2.5" height="2.5"/><rect x="3.25" y="11.25" width="2.5" height="2.5"/><rect x="10.25" y="2.25" width="2.5" height="2.5"/></g>',
 "terminal": f'<g {S}><rect x="1.75" y="2.75" width="12.5" height="10.5"/><path d="M4.5 6 6.75 8 4.5 10M8.5 10.25H11.25"/></g>',
 "diff": f'<g {S}><path d="M4.75 2.5V7.5M2.25 5H7.25M8.75 11H13.75M12 2 4 14"/></g>',
 "files": f'<g {S}><path d="M3.75 1.75H9.25L12.25 4.75V14.25H3.75Z"/><path d="M9 2V5H12"/></g>',
 "folder": f'<g {S}><path d="M1.75 3.25H6.25L7.75 4.75H14.25V12.75H1.75Z"/></g>',
 "panel-left": f'<g {S}><rect x="1.75" y="2.75" width="12.5" height="10.5"/><path d="M6 2.75V13.25"/></g><rect x="2.5" y="3.5" width="3" height="9" fill="currentColor" opacity=".35"/>',
 "panel-right": f'<g {S}><rect x="1.75" y="2.75" width="12.5" height="10.5"/><path d="M10 2.75V13.25"/></g><rect x="10.5" y="3.5" width="3" height="9" fill="currentColor" opacity=".35"/>',
 "bell": f'<g {S}><path d="M3.75 11.25V7A4.25 4.25 0 0 1 12.25 7V11.25ZM2.25 11.25H13.75M6.75 13.75H9.25"/></g>',
 "settings": f'<g {S}><path d="M2 4.75H14M2 11.25H14"/><rect x="8.75" y="3.25" width="3" height="3" fill="var(--icon-bg,transparent)"/><rect x="4.25" y="9.75" width="3" height="3" fill="var(--icon-bg,transparent)"/></g>',
 "play": f'<g {S}><path d="M4.75 2.75 12.25 8 4.75 13.25Z"/></g>',
 "search": f'<g {S}><circle cx="7" cy="7" r="4.25"/><path d="M10.25 10.25 13.75 13.75"/></g>',
 "plus": f'<g {S}><path d="M8 3V13M3 8H13"/></g>',
 "close": f'<g {S}><path d="M3.75 3.75 12.25 12.25M12.25 3.75 3.75 12.25"/></g>',
 "chevron": f'<g {S}><path d="M6 3.75 10.25 8 6 12.25"/></g>',
 "comment": f'<g {S}><path d="M2.25 2.75H13.75V11.25H7.5L4.75 13.75V11.25H2.25Z"/></g>',
 "history": f'<g {S}><path d="M2.5 8A5.5 5.5 0 1 0 4.2 4.05M2.5 2V4.5H5M8 5V8.25L10.25 9.75"/></g>',
 "pull": f'<g {S}><path d="M4 5V11M12 11V6.25L9.75 4H8"/><rect x="2.75" y="2.25" width="2.5" height="2.5"/><rect x="2.75" y="11.25" width="2.5" height="2.5"/><rect x="10.75" y="11.25" width="2.5" height="2.5"/></g>',
 "check": f'<g {S}><path d="M3 8.5 6.5 12 13 4.5"/></g>',
 "refresh": f'<g {S}><path d="M13.25 8A5.25 5.25 0 1 1 11.5 4.1M13.5 1.75V4.5H10.75"/></g>',
}
# the mark (hsinal) on the 16 grid: the two walls of a cell; the centre is a lamp
WALLS = '<path d="M1.1 4.55 4.1 2.82V13.18L1.1 11.45Z"/><path d="M14.9 4.55 11.9 2.82V13.18L14.9 11.45Z"/>'
def mark(centre='<circle cx="8" cy="8" r="1.75"/>'):
    return f'<g fill="currentColor">{WALLS}</g>{centre}'
# the mark the human provisionally picked (logo option A, "anel" in logo/marks.json): six walls of a cell.
# anel(): the sheet's drawing scaled to the 16 px grid, one ink. anel_small(): the cut for 16-20 px, where the
# sheet's stroke closes the six walls into a plain circle: same hexagon, thinner stroke, wider gaps.
# The centre is free for the most urgent state's silhouette (menu bar icon).
def anel(centre=""):
    import json as _j
    svg = _j.load(open("@ROOT@/identity-src/logo/marks.json"))["anel"]["svg"]
    svg = svg.replace('stroke="var(--hl)"', 'stroke="currentColor"')
    return f'<g transform="scale(.1666667)">{svg}</g>{centre}'
def anel_small(centre="", R=6.8, g=0.2, w=1.3):
    import math
    pts = [(8 + R * math.sin(math.radians(60 * i)), 8 - R * math.cos(math.radians(60 * i))) for i in range(6)]
    d = ""
    for i in range(6):
        a, b = pts[i], pts[(i + 1) % 6]
        p = (a[0] + (b[0] - a[0]) * g, a[1] + (b[1] - a[1]) * g); q = (a[0] + (b[0] - a[0]) * (1 - g), a[1] + (b[1] - a[1]) * (1 - g))
        d += f"M{p[0]:.2f} {p[1]:.2f}L{q[0]:.2f} {q[1]:.2f}"
    return f'<path d="{d}" fill="none" stroke="currentColor" stroke-width="{w}" stroke-linecap="round"/>{centre}'
def lamp_svg(state, size=14, cls="lamp", mini=False, extra=""):
    src = MINI if mini else LAMPS
    return f'<svg class="{cls}" data-state="{state}" viewBox="0 0 16 16" width="{size}" height="{size}" aria-hidden="true" {extra}>{src[state]}</svg>'
def icon_svg(name, size=16):
    return f'<svg class="bi" viewBox="0 0 16 16" width="{size}" height="{size}" aria-hidden="true">{ICONS[name]}</svg>'
if __name__ == "__main__":
    d = __file__.rsplit("/", 1)[0]
    json.dump({"lamps": LAMPS, "mini": MINI, "icons": ICONS, "walls": WALLS}, open(d + "/lamps.json", "w"), indent=1)
    cells = "".join(f'<div class="c"><div>{lamp_svg(k, 96)}</div><div class="r">{lamp_svg(k, 32)}{lamp_svg(k, 16)}{lamp_svg(k, 14)}{lamp_svg(k, 12)}{lamp_svg(k, 11)} · {lamp_svg(k, 12, mini=True)}{lamp_svg(k, 8, mini=True)}{lamp_svg(k, 6, mini=True)}</div><b>{k}</b></div>' for k in LAMPS)
    icons = "".join(f'<div class="c"><div>{icon_svg(k, 64)}</div><div class="r">{icon_svg(k, 32)}{icon_svg(k, 16)}{icon_svg(k, 14)}</div><b>{k}</b></div>' for k in ICONS)
    marks = "".join(f'<div class="c"><div><svg viewBox="0 0 16 16" width="96" height="96">{mark(c)}</svg></div><div class="r"><svg viewBox="0 0 16 16" width="32" height="32">{mark(c)}</svg><svg viewBox="0 0 16 16" width="16" height="16">{mark(c)}</svg></div><b>mark</b></div>' for c in ['<circle cx="8" cy="8" r="1.75" fill="currentColor"/>', f'<g transform="translate(8 8) scale(.4) translate(-8 -8)" style="color:#f5c542">{MINI["waiting_permission"]}</g>', f'<g transform="translate(8 8) scale(.4) translate(-8 -8)" style="color:#f07a5a">{MINI["error"]}</g>', f'<g transform="translate(8 8) scale(.4) translate(-8 -8)" style="color:#6fb5f5">{MINI["working"]}</g>'])
    col = {"working": "#6fb5f5", "with_subagents": "#c58af5", "waiting_permission": "#f5c542", "waiting_plan": "#f5c542", "waiting_answer": "#f5c542", "waiting_you": "#f58a3c", "error": "#f5645a", "idle": "#6fd6a0", "ended": "#8f9399"}
    css = "".join(f'[data-state="{k}"]{{color:{v}}}' for k, v in col.items())
    open(d + "/lamps.html", "w").write(f'<!doctype html><meta charset="utf-8"><style>body{{margin:0;background:#0f1012;color:#f2f3f5;font:12px -apple-system;padding:16px;display:grid;grid-template-columns:repeat(9,1fr);gap:8px}}.c{{background:#15171a;border:1px solid #2e3137;padding:12px;text-align:center}}.r{{display:flex;gap:8px;align-items:center;justify-content:center;margin:10px 0 6px;color:inherit}}.c>div:first-child{{height:100px;display:grid;place-items:center}}{css}h4{{grid-column:1/-1;margin:8px 0 0}}.l{{background:#f5f5f3;color:#111214;border-color:#d3d3cf}}</style><h4>lamps</h4>{cells}<h4>icons</h4>{icons}<h4>mark</h4>{marks}')
    print("ok")

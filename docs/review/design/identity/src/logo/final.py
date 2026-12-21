"""The three finalist marks, refined, with their app icons (layers and the four macOS 26 looks),
menu bar icons with state slots, and mono versions. Everything is SVG text."""
import math, json
from marks import hexpts, rpoly, hexpath, rrect
from anel2 import anelz

SQ3 = math.sqrt(3)

# ── the marks on a 96 grid: body (ink) and lit (highlight) kept apart, as the icon's two layers ──
def anel_old(lit=0, g=0.23, sw=12.5, R=35.5):
    """The Anel as picked on 2026-12-20: six loose walls. Kept only to show what changed."""
    pts = hexpts(48, 48, R); body = lit_ = ""
    for i in range(6):
        a, b = pts[i], pts[(i+1) % 6]
        p = (a[0] + (b[0]-a[0])*g, a[1] + (b[1]-a[1])*g); q = (a[0] + (b[0]-a[0])*(1-g), a[1] + (b[1]-a[1])*(1-g))
        seg = f'<path d="M{p[0]:.2f},{p[1]:.2f}L{q[0]:.2f},{q[1]:.2f}" stroke-width="{sw}" stroke-linecap="round" fill="none" stroke="{{c}}"/>'
        if i == lit: lit_ += seg
        else: body += seg
    return body, lit_

# The Anel, fixed (round 2): five walls joined into one angular piece, the sixth wall apart (anel2.anelz).
ANEL = dict(R=35.0, sw=12.5, g=0.18, g_door=0.14, rad=2.6)          # 24 px and up
ANEL_SMALL = dict(R=38.0, sw=11.5, g=0.24, g_door=0.13, rad=1.5)    # the optical cut for 20 px and below: fills the box, wider openings
def anel(): return anelz(**ANEL)
def anel_small(): return anelz(**ANEL_SMALL)
def pair(p, size, ink="currentColor", hl="#f0a72a", extra=""):
    b, l = p
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="{size}" height="{size}" {extra}>{b.replace("{c}", ink)}{l.replace("{c}", hl)}</svg>'
def mark_small(size, ink, hl):
    return pair(anel_small(), size, ink, hl, 'role="img" aria-label="Hive"')
def mark_old(size, ink="currentColor", hl="#f0a72a"):
    return pair(anel_old(), size, ink, hl)

def hsinal(w=19, R=42, dotr=11):
    p = hexpts(48, 48, R); ul, ll = p[5], p[4]
    s = (p[0][1] - ul[1]) / (p[0][0] - ul[0])
    left = [(ul[0], ul[1]), (ul[0]+w, ul[1] + s*w), (ll[0]+w, ll[1] - s*w), (ll[0], ll[1])]
    right = [(96-x, y) for x, y in left][::-1]
    body = f'<path d="{rpoly(left, 4)}" fill="{{c}}"/><path d="{rpoly(right, 4)}" fill="{{c}}"/>'
    return body, f'<circle cx="48" cy="48" r="{dotr}" fill="{{c}}"/>'

def hcaixas(s=24, g=6, r=5.5):
    o = (96 - (3*s + 2*g)) / 2; body = lit_ = ""
    for row in range(3):
        for col in range(3):
            if col == 1 and row != 1: continue
            x, y = o + col*(s+g), o + row*(s+g)
            el = f'<rect x="{x:.2f}" y="{y:.2f}" width="{s}" height="{s}" rx="{r}" fill="{{c}}"/>'
            if row == 1 and col == 1: lit_ += el
            else: body += el
    return body, lit_

MARKS = {"anel": anel(), "hsinal": hsinal(), "hcaixas": hcaixas()}
NAMES = {"anel": "Anel", "hsinal": "H‑sinal", "hcaixas": "H de caixas"}

def mark(key, size, ink="currentColor", hl="#f0a72a", extra=""):
    b, l = MARKS[key]
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="{size}" height="{size}" {extra}>{b.replace("{c}", ink)}{l.replace("{c}", hl)}</svg>'

# ── app icon ──
def squircle(n=5.0, half=512, c=512):
    pts = []
    for i in range(240):
        t = 2*math.pi*i/240; ct, st = math.cos(t), math.sin(t)
        pts.append((c + half*math.copysign(abs(ct)**(2/n), ct), c + half*math.copysign(abs(st)**(2/n), st)))
    return "M" + "L".join(f"{x:.1f},{y:.1f}" for x, y in pts) + "Z"
SQ = squircle()

PAL = {
 # bg0 (top), bg1 (bottom), body0, body1, lit0, lit1
 "anel":    {"default": ("#34322f", "#141312", "#fbf8ef", "#d6d2c6", "#ffcd5c", "#f09a1c"), "dark": ("#1b1a18", "#080807", "#e8e5dc", "#b5b1a6", "#ffc94f", "#e88f14"),
             "light": ("#fdfcf8", "#e9e6dd", "#2b2a27", "#131211", "#f6b93a", "#e08a10")},
 "hsinal":  {"default": ("#34373e", "#111215", "#ffffff", "#cfd2d8", "#ffcf5c", "#f39a17"), "dark": ("#17181b", "#060607", "#eceef1", "#b4b7be", "#ffc64a", "#e98f10")},
 "hcaixas": {"default": ("#fffdf6", "#ebe4d3", "#2a3040", "#141925", "#ffc447", "#ee9412"), "dark": ("#1b2130", "#0a0d14", "#f4f1e8", "#c9c5b8", "#ffc64a", "#e98f10")},
}
LOOKS = {"default": "default", "dark": "dark", "light": "light", "clear": "clear", "tinted": "tinted"}
def appicon(key, look="default", size=256, uid="", small=False):
    """small: the cut for 32 px and below (the Anel only): the small mark, larger in the tile."""
    b, l = (anel_small() if small and key == "anel" else MARKS[key]); u = f"{key}{look}{uid}{int(small)}"
    k = (0.70 if small and key == "anel" else 0.60) if key != "hcaixas" else 0.56
    sc = k*1024/96; off = (1024 - 96*sc)/2
    T = f'transform="translate({off:.1f} {off:.1f}) scale({sc:.4f})"'
    if look in ("default", "dark", "light"):
        bg0, bg1, c0, c1, h0, h1 = PAL[key][look]
        defs = f'''<linearGradient id="bg{u}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{bg0}"/><stop offset="1" stop-color="{bg1}"/></linearGradient>
<linearGradient id="bd{u}" gradientUnits="userSpaceOnUse" x1="0" y1="8" x2="0" y2="88"><stop offset="0" stop-color="{c0}"/><stop offset="1" stop-color="{c1}"/></linearGradient>
<linearGradient id="lt{u}" gradientUnits="userSpaceOnUse" x1="0" y1="20" x2="0" y2="76"><stop offset="0" stop-color="{h0}"/><stop offset="1" stop-color="{h1}"/></linearGradient>
<linearGradient id="rim{u}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="{0.34 if bg0 < "#8" else 0.9}"/><stop offset="0.35" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity="0.18"/></linearGradient>
<filter id="sh{u}" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="1.6" stdDeviation="1.6" flood-color="#000" flood-opacity="{0.45 if bg0 < "#8" else 0.22}"/></filter>'''
        body = f'''<path d="{SQ}" fill="url(#bg{u})"/>
<g {T} filter="url(#sh{u})">{b.replace("{c}", f"url(#bd{u})")}{l.replace("{c}", f"url(#lt{u})")}</g>
<path d="{SQ}" fill="none" stroke="url(#rim{u})" stroke-width="10" transform="translate(5.1 5.1) scale(0.99)"/>'''
    elif look == "clear":
        defs = f'''<linearGradient id="bg{u}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="0.34"/><stop offset="1" stop-color="#fff" stop-opacity="0.12"/></linearGradient>
<linearGradient id="rim{u}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#fff" stop-opacity="0.95"/><stop offset="0.4" stop-color="#fff" stop-opacity="0.15"/><stop offset="1" stop-color="#fff" stop-opacity="0.45"/></linearGradient>
<filter id="sh{u}" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="1.2" stdDeviation="1.4" flood-color="#000" flood-opacity="0.25"/></filter>'''
        body = f'''<path d="{SQ}" fill="url(#bg{u})"/>
<g {T} filter="url(#sh{u})">{b.replace("{c}", "rgba(255,255,255,.72)")}{l.replace("{c}", "#ffffff")}</g>
<path d="{SQ}" fill="none" stroke="url(#rim{u})" stroke-width="12" transform="translate(6.2 6.2) scale(0.988)"/>'''
    else:  # tinted: one hue, the system's tint (shown with a blue and the body dimmer than the lit part)
        tint = "#5aa2ff"
        defs = f'''<linearGradient id="bg{u}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#26303f"/><stop offset="1" stop-color="#0b0e14"/></linearGradient>
<linearGradient id="rim{u}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{tint}" stop-opacity="0.7"/><stop offset="0.4" stop-color="{tint}" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity="0.2"/></linearGradient>
<filter id="sh{u}" x="-20%" y="-20%" width="140%" height="150%"><feDropShadow dx="0" dy="1.4" stdDeviation="1.5" flood-color="#000" flood-opacity="0.4"/></filter>'''
        body = f'''<path d="{SQ}" fill="url(#bg{u})"/>
<g {T} filter="url(#sh{u})">{b.replace("{c}", tint).replace("<path", '<path opacity=".62"').replace("<rect", '<rect opacity=".62"')}{l.replace("{c}", "#d6e8ff")}</g>
<path d="{SQ}" fill="none" stroke="url(#rim{u})" stroke-width="10" transform="translate(5.1 5.1) scale(0.99)"/>'''
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="{size}" height="{size}" role="img" aria-label="Hive app icon ({NAMES[key]}, {look})"><defs>{defs}</defs>{body}</svg>'

def tile(key, look, size, uid="", small=False):
    """The icon as the Dock and the Finder draw it: the shape takes 824 of the tile's 1024, so at 16 px it is 13 px."""
    inner = appicon(key, look, 1024, uid=f"t{size}{uid}", small=small)
    inner = inner[inner.index(">") + 1:inner.rindex("</svg>")]
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="{size}" height="{size}" role="img" aria-label="Hive app icon at {size} px"><g transform="translate(100 100) scale(0.8047)">{inner}</g></svg>'

def layer(key, which):
    """A layer as it goes into AppIcon.icon/Assets: black on a 1024 canvas."""
    b, l = MARKS[key]; k = 0.60 if key != "hcaixas" else 0.56
    sc = k*1024/96; off = (1024 - 96*sc)/2
    inner = (b if which == "body" else l).replace("{c}", "#000000")
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024"><g transform="translate({off:.1f} {off:.1f}) scale({sc:.4f})">{inner}</g></svg>'

# ── menu bar: 18 pt, the body is the template; the centre slot carries the most urgent state ──
SLOT = {  # (label, colour or None for template, slot shape)
 "calm":       ("calmo", None, "base"),
 "working":    ("trabalhando", None, "ring"),
 "permission": ("parado até você responder (permissão, plano, pergunta)", "#b97d00", "diamond"),
 "you":        ("terminou a vez, aguardando você", "#c96a1b", "disc"),
 "error":      ("erro", "#d0453a", "cross"),
}
def slot(shape, c, cx=9.0, cy=9.0):
    if shape == "ring": return f'<circle cx="{cx}" cy="{cy}" r="2.1" fill="none" stroke="{c}" stroke-width="1.5"/>'
    if shape == "diamond": return f'<path d="M{cx},{cy-3.6}L{cx+3.6},{cy}L{cx},{cy+3.6}L{cx-3.6},{cy}Z" fill="{c}"/>'
    if shape == "disc": return f'<circle cx="{cx}" cy="{cy}" r="3.1" fill="{c}"/>'
    if shape == "cross": return f'<path d="M{cx-2.6},{cy-2.6}L{cx+2.6},{cy+2.6}M{cx+2.6},{cy-2.6}L{cx-2.6},{cy+2.6}" stroke="{c}" stroke-width="1.8" stroke-linecap="round" fill="none"/>'
    return ""
def menubar(key, state="calm", ink="#000", size=18):
    label, col, shape = SLOT[state]; c = col or ink
    if key == "hsinal":
        body = f'<path d="M1.9,4.9L4.5,3.4V14.6L1.9,13.1Z" fill="{c}" stroke="{c}" stroke-width=".9" stroke-linejoin="round"/><path d="M16.1,4.9L13.5,3.4V14.6L16.1,13.1Z" fill="{c}" stroke="{c}" stroke-width=".9" stroke-linejoin="round"/>'
        s = f'<circle cx="9" cy="9" r="2.1" fill="{c}"/>' if shape == "base" else slot(shape, c).replace("3.6", "3.3").replace('r="3.1"', 'r="2.9"')
    elif key == "anel":
        pts = hexpts(9, 9, 6.9); body = ""
        for i in range(6):
            a, b = pts[i], pts[(i+1) % 6]; g = 0.24
            p = (a[0] + (b[0]-a[0])*g, a[1] + (b[1]-a[1])*g); q = (a[0] + (b[0]-a[0])*(1-g), a[1] + (b[1]-a[1])*(1-g))
            body += f'<path d="M{p[0]:.2f},{p[1]:.2f}L{q[0]:.2f},{q[1]:.2f}" stroke="{c}" stroke-width="2" stroke-linecap="round" fill="none"/>'
        s = "" if shape == "base" else slot(shape, c).replace('r="3.1"', 'r="2.7"').replace("3.6", "3.1")
    else:
        body = ""
        for row in range(3):
            for colx in range(3):
                if colx == 1: continue
                body += f'<rect x="{2 + colx*5}" y="{2 + row*5}" width="4" height="4" rx="1" fill="{c}"/>'
        s = f'<rect x="7" y="7" width="4" height="4" rx="1" fill="{c}"/>' if shape == "base" else slot(shape, c).replace('r="3.1"', 'r="2.5"').replace("3.6", "3.0").replace('r="2.1"', 'r="1.7"').replace("2.6", "2.0")
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" width="{size}" height="{size}" role="img" aria-label="{label}">{body}{s}</svg>'

if __name__ == "__main__":
    out = {"marks": {k: {"body": v[0], "lit": v[1]} for k, v in MARKS.items()}}
    json.dump(out, open("final.json", "w"))
    # a contact sheet to look at
    h = '<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#8a8f99;font:12px -apple-system;padding:20px;color:#fff}.r{display:flex;gap:18px;align-items:flex-end;margin-bottom:22px;flex-wrap:wrap}.w{background:linear-gradient(135deg,#35507a,#7a4f86 55%,#c8765f);padding:16px;border-radius:14px;display:flex;gap:16px;align-items:flex-end}.mb{display:flex;gap:14px;padding:5px 12px;border-radius:6px;align-items:center}.l{background:#e4e2ea}.d{background:#24222c}</style>'
    for k in MARKS:
        h += f'<div class="r"><div class="w">' + "".join(appicon(k, lk, s, uid=str(s)) for lk in ("default", "dark", "clear", "tinted") for s in (200,)) + "</div><div class='w'>" + "".join(appicon(k, "default", s, uid=f"s{s}") for s in (128, 64, 32, 16)) + "</div></div>"
        h += '<div class="r">' + "".join(f'<div class="mb {m}">' + "".join(menubar(k, st, "#1b1b1f" if m == "l" else "#f2f1f6") for st in SLOT) + "</div>" for m in ("l", "d")) + "".join(f'<div class="mb {m}">' + "".join(menubar(k, st, "#1b1b1f" if m == "l" else "#f2f1f6", 72) for st in SLOT) + "</div>" for m in ("l", "d")) + "</div>"
    open("final.html", "w").write(h)
    print("ok")

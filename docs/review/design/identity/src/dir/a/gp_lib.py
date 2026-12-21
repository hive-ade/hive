"""Helpers for direction A's section."""
import json, sys, html, subprocess
HERE = __file__.rsplit("/", 1)[0]
SRC = HERE.rsplit("/", 2)[0]
sys.path.insert(0, SRC + "/tools")
import contrast as C
T = json.load(open(HERE + "/theme.json"))
GL = json.load(open(HERE + "/glyphs.json"))
G = GL["states"]
MARK = json.load(open(SRC + "/logo/marks.json"))["anel"]["svg"]
D, L = T["dark"]["vars"], T["light"]["vars"]
DT, LT = T["dark"]["terminal"], T["light"]["terminal"]
esc = html.escape

def cr(fg, bg): return C.cr(fg, bg)
def st(state, size=14, extra=""):
    return f'<svg class="st" data-state="{state}" viewBox="0 0 16 16" width="{size}" height="{size}" fill="none" aria-hidden="true" {extra}>{G[state]}</svg>'
PH = json.load(open(HERE + "/phosphor.json"))
def ph(name, w="regular", size=14):
    """A Phosphor icon (the app's own set), for the live specimens."""
    paths = "".join(f'<path d="{p["d"]}"' + (f' opacity="{p["o"]}"' if p["o"] else "") + "/>" for p in PH[name][w])
    return f'<svg viewBox="0 0 256 256" width="{size}" height="{size}" fill="currentColor" aria-hidden="true">{paths}</svg>'
def mark(size=16, hl="currentColor"):
    return f'<svg viewBox="0 0 96 96" width="{size}" height="{size}" fill="currentColor" style="--hl:{hl}" aria-hidden="true">{MARK}</svg>'
def dims(rel):
    import struct
    d = open(SRC.rsplit("/", 1)[0] + "/identity/" + rel, "rb").read(30)
    if d[12:16] != b"VP8L": return ""
    b = struct.unpack("<I", d[21:25])[0]
    return f' width="{(b & 0x3FFF) + 1}" height="{((b >> 14) & 0x3FFF) + 1}"'
def ba(scene, cap, a="a"):
    d, l = f"img/{a}/{scene}-dark.webp", f"img/{a}/{scene}-light.webp"
    td, tl = f"img/today/{scene}-dark.webp", f"img/today/{scene}-light.webp"
    return (f'<div class="ba"><img src="{d}" data-src-dark="{d}" data-src-light="{l}" alt="Direção A: {esc(cap)}"{dims(d)} loading="lazy">'
            f'<div class="ba-top"><img src="{td}" data-src-dark="{td}" data-src-light="{tl}" alt="Hoje: {esc(cap)}"{dims(td)} loading="lazy"></div>'
            f'<div class="ba-line"></div><div class="ba-knob">⇆</div><span class="ba-tag l">hoje</span><span class="ba-tag r">Direção A</span>'
            f'<input type="range" min="0" max="100" value="50" aria-label="Compare hoje e a Direção A: {esc(cap)}"></div>'
            f'<p class="ba-cap"><span>{cap}</span><span><a href="{d}" data-zoom-href="{d}" data-cap="Direção A, escuro: {esc(cap)}">ampliar escuro</a> · '
            f'<a href="{l}" data-zoom-href="{l}" data-cap="Direção A, claro: {esc(cap)}">claro</a></span></p>')
def shot(scene, cap, a="a", w=None):
    d, l = f"img/{a}/{scene}-dark.webp", f"img/{a}/{scene}-light.webp"
    style = f' style="max-width:{w}px"' if w else ""
    return f'<figure class="shot"{style}><img src="{d}" data-src-dark="{d}" data-src-light="{l}" alt="{esc(cap)}"{dims(d)} loading="lazy"><figcaption>{cap}</figcaption></figure>'
def sw(name, hx, note="", hl=False):
    return f'<div class="sw{" hl" if hl else ""}"><i style="background:{hx}"></i><b>{name}</b><span>{hx}{" · " + note if note else ""}</span></div>'
def swatches(items): return '<div class="swatches">' + "".join(items) + "</div>"
def seg(target, label="Tema das amostras"):
    return (f'<div class="toolbar"><span class="lbl">{label}</span><div class="seg" data-target="{target}" data-attr="mode">'
            f'<button data-value="dark" aria-pressed="true">Escuro</button><button data-value="light" aria-pressed="false">Claro</button></div></div>')
def themevars(v, t):
    out = [f"{k}:{val}" for k, val in v.items()]
    out += [f"--t-{k}:{val}" for k, val in t.items()]
    out += [f"--t-fg:{t['foreground']}", f"--t-cursor:{t['cursor']}", f"--t-sel:{t['selectionBackground']}"]
    return ";".join(out)
def contrast_html():
    return subprocess.run([sys.executable, SRC + "/tools/contrast.py", HERE + "/theme.json", "--html"], capture_output=True, text=True, check=True).stdout
def failing():
    out = subprocess.run([sys.executable, SRC + "/tools/contrast.py", HERE + "/theme.json"], capture_output=True, text=True).stdout
    return out.strip().splitlines()[-1]

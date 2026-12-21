"""Helpers for direction D's section (the part and its page CSS)."""
import json, sys, html, struct, subprocess
from pathlib import Path
HERE = Path(__file__).resolve().parent
SRC = HERE.parent.parent
OUT = SRC.parent / "identity"
T = json.loads((HERE / "theme.json").read_text())
GL = json.loads((HERE / "glyphs.json").read_text())
STEPS = json.loads((HERE / "steps.json").read_text())
G = GL["states"]
D, L = T["dark"]["vars"], T["light"]["vars"]
DT, LT = T["dark"]["terminal"], T["light"]["terminal"]
PH = json.loads((SRC / "dir" / "a" / "phosphor.json").read_text())   # the app's own icon set, read only
esc = html.escape
sys.path.insert(0, str(SRC / "tools"))
import contrast as C

NAMES = {"working": "working", "with_subagents": "running subagents", "waiting_permission": "waiting for permission", "waiting_plan": "waiting for plan approval",
         "waiting_answer": "waiting for your answer", "waiting_you": "waiting for you", "error": "error", "idle": "idle", "ended": "ended"}
ORDER = ["working", "with_subagents", "idle", "ended", "waiting_permission", "waiting_plan", "waiting_answer", "waiting_you", "error"]
PT = {"working": "trabalhando", "with_subagents": "com subagentes", "idle": "ocioso", "ended": "encerrado", "waiting_permission": "pede permissão",
      "waiting_plan": "pede aprovar o plano", "waiting_answer": "fez uma pergunta", "waiting_you": "é a sua vez", "error": "erro"}

def st(state, size=14, extra=""):
    return f'<svg class="st" data-state="{state}" viewBox="1 1 14 14" width="{size}" height="{size}" fill="none" aria-hidden="true" {extra}>{G[state]}</svg>'
def ph(name, size=14, w="regular"):
    if name not in PH: return ""
    paths = "".join(f'<path d="{p["d"]}"' + (f' opacity="{p["o"]}"' if p.get("o") else "") + "/>" for p in PH[name][w])
    return f'<svg viewBox="0 0 256 256" width="{size}" height="{size}" fill="currentColor" aria-hidden="true">{paths}</svg>'
def mark(size=16, hl="currentColor", cls="mk"):
    return f'<svg class="{cls}" viewBox="0 0 96 96" width="{size}" height="{size}" fill="none" style="--hl:{hl}" aria-hidden="true">{GL["mark_small"]}</svg>'
def menubar_icon(kind, size, amber, red):
    """The menu bar icon: the mark, alone when calm; a centre dot and the lit segment in amber when an agent needs you; a cross and red on error."""
    hl = {"calm": "currentColor", "you": amber, "error": red}[kind]
    centre = {"calm": "", "you": f'<circle cx="48" cy="48" r="11.5" fill="{amber}"/>',
              "error": f'<path d="M38.5,38.5L57.5,57.5M57.5,38.5L38.5,57.5" stroke="{red}" stroke-width="9" stroke-linecap="round"/>'}[kind]
    return f'<svg viewBox="0 0 96 96" width="{size}" height="{size}" fill="none" style="--hl:{hl}" aria-hidden="true">{GL["mark_small"]}{centre}</svg>'
def dims(rel):
    try: d = (OUT / rel).open("rb").read(32)
    except OSError: return ""
    k = d[12:16]
    if k == b"VP8L":
        b = struct.unpack("<I", d[21:25])[0]; w, h = (b & 0x3FFF) + 1, ((b >> 14) & 0x3FFF) + 1
    elif k == b"VP8 ":
        w, h = struct.unpack("<HH", d[26:30]); w &= 0x3FFF; h &= 0x3FFF
    elif k == b"VP8X":
        w = int.from_bytes(d[24:27], "little") + 1; h = int.from_bytes(d[27:30], "little") + 1
    else: return ""
    return f' width="{w}" height="{h}"'
def ba(scene, cap):
    d, l = f"img/d/{scene}-dark.webp", f"img/d/{scene}-light.webp"
    td, tl = f"img/today/{scene}-dark.webp", f"img/today/{scene}-light.webp"
    return (f'<div class="ba"><img src="{d}" data-src-dark="{d}" data-src-light="{l}" alt="Direção D: {esc(cap)}"{dims(d)} loading="lazy">'
            f'<div class="ba-top"><img src="{td}" data-src-dark="{td}" data-src-light="{tl}" alt="Hoje: {esc(cap)}"{dims(td)} loading="lazy"></div>'
            f'<div class="ba-line"></div><div class="ba-knob">⇆</div><span class="ba-tag l">hoje</span><span class="ba-tag r">Direção D</span>'
            f'<input type="range" min="0" max="100" value="50" aria-label="Compare hoje e a Direção D: {esc(cap)}"></div>'
            f'<p class="ba-cap"><span>{cap}</span><span><a href="{d}" data-zoom-href="{d}" data-cap="Direção D, escuro: {esc(cap)}">ampliar escuro</a> · '
            f'<a href="{l}" data-zoom-href="{l}" data-cap="Direção D, claro: {esc(cap)}">claro</a></span></p>')
def shot(scene, cap, w=None):
    d, l = f"img/d/{scene}-dark.webp", f"img/d/{scene}-light.webp"
    style = f' style="max-width:{w}px"' if w else ""
    return f'<figure class="shot"{style}><img src="{d}" data-src-dark="{d}" data-src-light="{l}" alt="{esc(cap)}"{dims(d)} loading="lazy"><figcaption>{cap}</figcaption></figure>'
def crop(rel, x, y, w, h, cap, light=None):
    sw_ = f' data-src-dark="{rel}" data-src-light="{light}"' if light else ""
    return (f'<figure class="plain" style="width:{w}px;max-width:100%"><div class="crop" style="width:{w}px;max-width:100%;height:{h}px"><img src="{rel}"{sw_} alt="{esc(cap)}" width="1440" height="900" '
            f'style="left:-{x}px;top:-{y}px" loading="lazy"></div><figcaption>{cap}</figcaption></figure>')
def crop2(scene, x, y, w, h, cap):
    return crop(f"img/d/{scene}-dark.webp", x, y, w, h, cap, f"img/d/{scene}-light.webp")
def sw(name, hx, note=""):
    return f'<div class="sw"><i style="background:{hx}"></i><b>{name}</b><span>{hx}{" · " + note if note else ""}</span></div>'
def swatches(items): return '<div class="swatches">' + "".join(items) + "</div>"
def seg(target, label="Tema das amostras"):
    return (f'<div class="toolbar"><span class="lbl">{label}</span><div class="seg" data-target="{target}" data-attr="mode">'
            f'<button data-value="dark" aria-pressed="true">Escuro</button><button data-value="light" aria-pressed="false">Claro</button></div></div>')
def themevars(v, t):
    out = [f"{k}:{val}" for k, val in v.items() if not k.startswith("--font")]
    out += [f"--t-{k}:{val}" for k, val in t.items()] + [f"--t-fg:{t['foreground']}"]
    return ";".join(out)
def contrast_html():
    return subprocess.run([sys.executable, str(SRC / "tools" / "contrast.py"), str(HERE / "theme.json"), "--html"], capture_output=True, text=True, check=True).stdout
def failing():
    return subprocess.run([sys.executable, str(SRC / "tools" / "contrast.py"), str(HERE / "theme.json")], capture_output=True, text=True).stdout.strip().splitlines()[-1]
def cr(a, b): return C.cr(a, b)

def amber_light():
    """(fill worst, fill best, edge worst, edge on the pane) of the amber disc on every light surface it can sit on."""
    surf = [L["--bar"], L["--bg"], L["--panel"], L["--hover"], L["--selected"]] + STEPS["light"]["pane"][:2]
    f = [cr(L["--amber"], s) for s in surf]; e = [cr(L["--amber-edge"], s) for s in surf]
    def n(x): return f"{int(x * 100) / 100:.2f}".replace(".", ",")
    return n(min(f)), n(max(f)), n(min(e)), n(cr(L["--amber-edge"], L["--bg"]))
def tree_shot(key, cap):
    d, l = f"img/{key}/states-dark.webp", f"img/{key}/states-light.webp"
    return (f'<figure class="plain" style="width:264px"><img src="{d}" data-src-dark="{d}" data-src-light="{l}" alt="{esc(cap)}"{dims(d)} loading="lazy" '
            f'style="border:1px solid var(--line);border-radius:10px"><figcaption>{cap}</figcaption></figure>')

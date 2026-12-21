"""Round 2 figures for the Anel: what changed, pixel-honest sizes, the spinner test, the menu bar at real metrics,
the Dock at true scale, and the mark beside the nine state cells. SVG text only; raster2.html is shot at 1x and 2x."""
import math, re, json
from pathlib import Path
import final as F
from anel2 import anelz, anel3, anelx
from marks import hexpts, hexpath, rpoly

SIZES = (12, 14, 16, 18, 20, 24, 32)
INK = {"d": "#eceae4", "l": "#19181a"}
HL = {"d": "#f0a72a", "l": "#d98a00"}
BG = {"d": "#1b1c1c", "l": "#f3f1ea"}
RED = {"d": "#ff6b5e", "l": "#c8372d"}
AMB_MB = {"d": "#f0b429", "l": "#b97d00"}     # on the menu bar: the dark bar takes the lighter amber
MBINK = {"d": "#f2f1f6", "l": "#1b1b1f"}
MBBG = {"d": "linear-gradient(#2a2733,#201e29)", "l": "linear-gradient(#e9e7ee,#dedce6)"}

def fixed(size, m="d", hl=None, ink=None, small=None):
    small = size <= 20 if small is None else small
    return F.pair(F.anel_small() if small else F.anel(), size, ink or INK[m], hl or HL[m])

# ── spinner shapes, drawn here, to test the mark against ──
def spinner(kind, size, c):
    if kind == "ticks":
        el = "".join(f'<path d="M48,10V28" stroke="{c}" stroke-width="9" stroke-linecap="round" opacity="{0.25 + 0.75*i/7:.2f}" transform="rotate({i*45} 48 48)"/>' for i in range(8))
    elif kind == "dashes":
        el = f'<circle cx="48" cy="48" r="34" fill="none" stroke="{c}" stroke-width="11" stroke-linecap="round" stroke-dasharray="18 17.6"/>'
    else:
        el = f'<circle cx="48" cy="48" r="34" fill="none" stroke="{c}" stroke-width="11" opacity=".28"/><path d="M48,14A34,34 0 0 1 82,48" fill="none" stroke="{c}" stroke-width="11" stroke-linecap="round"/>'
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="{size}" height="{size}">{el}</svg>'

# ── the nine state cells ──
# Fork S draws the real family; until its layer exists these follow the director's brief to S (and say so in the caption).
def s_cells():
    """Fork S's glyphs if its layer is there: {state: inner svg}, viewBox, else None."""
    p = Path(__file__).resolve().parent.parent / "dir" / "r" / "10-states.js"
    if not p.exists(): return None
    m = re.search(r"^const G = (\{.*\});?\s*$", p.read_text(), re.M)
    if not m: return None
    try: g = json.loads(m.group(1))
    except Exception: return None
    vb = re.search(r"setAttribute\('viewBox', '([^']+)'\)", p.read_text())
    return g, (vb.group(1) if vb else "0 0 16 16")
STATES = [("idle", "ocioso"), ("working", "trabalhando"), ("with_subagents", "com subagentes"), ("waiting_you", "aguardando você"),
          ("waiting_permission", "permissão"), ("waiting_plan", "plano"), ("waiting_answer", "pergunta"), ("error", "erro"), ("ended", "encerrado")]
def _theme(m):
    d = Path(__file__).resolve().parent.parent / "dir" / "r"; v = {}
    for f in ("theme.base.json", "theme.states.json"):
        if (d / f).exists(): v.update(json.loads((d / f).read_text()).get({"d": "dark", "l": "light"}[m], {}).get("vars", {}))
    return v
SVAR = {"idle": "--state-idle", "working": "--state-working", "with_subagents": "--state-subagents", "waiting_you": "--state-you", "waiting_permission": "--state-permission",
        "waiting_plan": "--state-permission", "waiting_answer": "--state-permission", "error": "--state-error", "ended": "--state-ended"}
def cell(state, size, m="d", bg=None):
    r = s_cells()
    if r and state in r[0]:
        g, vb = r; v = _theme(m); col = v.get(SVAR[state], INK[m]); amb = v.get("--amber", "#f9b434")
        style = f'color:{col};--r-fill:{amb};--r-edge:{v.get("--amber-edge", amb)};--r-ink:{v.get("--amber-ink", "#161617")};--bg:{bg or BG[m]}'
        return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}" width="{size}" height="{size}" fill="none" style="{style};overflow:visible">{g[state]}</svg>'
    return cell_brief(state, size, m, bg)
def cell_brief(state, size, m="d", bg=None):
    ink, bg = INK[m], bg or BG[m]
    dim = "#8d8e90" if m == "d" else "#6f6e6b"; amb = "#f9b434" if m == "d" else "#b97d00"; red = RED[m]
    H = lambda r, rad=2.5: hexpath(48, 48, r, rad)
    if state == "idle": el = f'<path d="{H(35)}" fill="none" stroke="{dim}" stroke-width="7"/>'
    elif state == "working": el = f'<path d="{H(35)}" fill="none" stroke="{ink}" stroke-width="8"/><path d="{H(17, 1.5)}" fill="{ink}"/>'
    elif state == "with_subagents": el = f'<path d="{hexpath(42, 42, 31, 2.5)}" fill="none" stroke="{ink}" stroke-width="8"/><path d="{hexpath(42, 42, 14, 1.5)}" fill="{ink}"/><path d="{hexpath(76, 72, 15, 1.5)}" fill="{ink}" stroke="{bg}" stroke-width="5"/>'
    elif state == "waiting_you": el = f'<clipPath id="hf{m}{size}"><rect x="0" y="48" width="96" height="48"/></clipPath><path d="{H(38)}" fill="{amb}" clip-path="url(#hf{m}{size})"/><path d="{H(35)}" fill="none" stroke="{amb}" stroke-width="7"/>'
    elif state == "waiting_permission": el = f'<path d="{H(40)}" fill="{amb}"/><rect x="29" y="42" width="38" height="12" rx="2" fill="{bg}"/>'
    elif state == "waiting_plan": el = f'<path d="{H(40)}" fill="{amb}"/><path d="M38,30L64,48L38,66Z" fill="{bg}"/>'
    elif state == "waiting_answer": el = f'<path d="{H(40)}" fill="{amb}"/><path d="M37,38a11,11 0 1 1 15,10.5q-4,2 -4,7" fill="none" stroke="{bg}" stroke-width="8" stroke-linecap="round"/><circle cx="48" cy="67" r="5" fill="{bg}"/>'
    elif state == "error": el = f'<path d="{H(40)}" fill="{red}"/><path d="M14,70L82,26" stroke="{bg}" stroke-width="11"/>'
    else: el = f'<rect x="28" y="43" width="40" height="10" rx="3" fill="{dim}"/>'
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="{size}" height="{size}">{el}</svg>'
def cells_row(size, m="d", gap=10, labels=False):
    out = ""
    for st, lab in STATES:
        c = cell(st, size, m)
        out += f'<figure>{c}<span>{lab}</span></figure>' if labels else c
    return out

# ── the menu bar ──
MB = [("quiet", "calmo, ou só trabalhando"), ("need", "um agente precisa de você"), ("error", "um agente deu erro"), ("down", "o serviço do Hive não está rodando")]
def mb(state, m, size=18, variant="wall"):
    """The menu bar glyph: an 18 pt canvas, the mark about 16 pt. variant: wall (only the sixth wall takes the colour),
    whole (the whole mark takes it, as today's hexagon does), cell (the alert states use the state cells)."""
    ink = MBINK[m]; col = {"need": AMB_MB[m], "error": RED[m]}.get(state)
    vb = "-3.5 -3.5 103 103"
    b, l = F.anel_small()
    if variant == "cell" and state in ("need", "error"):
        H = hexpath(48, 48, 43, 2.5)
        el = f'<path d="{H}" fill="{col}"/>' + (f'<path d="M10,72L86,24" stroke="#000" stroke-width="12" style="mix-blend-mode:destination-out"/>' if state == "error" else "")
        if state == "error":   # a real gap, not a painted line: two halves
            el = f'<clipPath id="e1{m}{size}"><path d="M-10,62L106,-12V-20H-10Z"/></clipPath><clipPath id="e2{m}{size}"><path d="M-10,82L106,8V120H-10Z"/></clipPath><path d="{H}" fill="{col}" clip-path="url(#e1{m}{size})"/><path d="{H}" fill="{col}" clip-path="url(#e2{m}{size})"/>'
    elif state == "down":
        el = f'<g opacity=".42">{b.replace("{c}", ink)}{l.replace("{c}", ink)}</g>'
    elif variant == "whole" and col:
        el = b.replace("{c}", col) + l.replace("{c}", col)
    else:
        el = b.replace("{c}", ink) + l.replace("{c}", col or ink)
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{vb}" width="{size}" height="{size}">{el}</svg>'
def mb_today(state, m, size=18):
    """Today's menu bar icon (30.11): a hexagon outline, radius 16 of 36, stroke 4, in the state's colour when urgent."""
    ink = MBINK[m]; col = {"need": "#b97d00" if m == "l" else "#f0b429", "error": RED[m]}.get(state, ink)
    op = ' opacity=".42"' if state == "down" else ""
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36" width="{size}" height="{size}"><path d="{rpoly(hexpts(18, 18, 14), 0.4)}" fill="none" stroke="{col}" stroke-width="4"{op}/></svg>'
def standins(ink):
    """Neutral neighbours at real scale: plain shapes, no other product's artwork."""
    a = f'<svg viewBox="0 0 22 18" width="22" height="18"><rect x="1" y="5" width="17" height="8.5" rx="2.4" fill="none" stroke="{ink}" stroke-opacity=".55" stroke-width="1"/><rect x="2.6" y="6.6" width="11" height="5.3" rx="1.2" fill="{ink}"/><rect x="19.2" y="7.6" width="1.4" height="3.3" rx=".7" fill="{ink}" fill-opacity=".55"/></svg>'
    b = f'<svg viewBox="0 0 18 18" width="18" height="18"><circle cx="9" cy="9" r="6.2" fill="none" stroke="{ink}" stroke-width="1.6"/><path d="M9,5.4V9.4L11.6,11" fill="none" stroke="{ink}" stroke-width="1.5" stroke-linecap="round"/></svg>'
    c = f'<svg viewBox="0 0 18 18" width="18" height="18"><rect x="2.6" y="3.4" width="12.8" height="11.2" rx="2.6" fill="none" stroke="{ink}" stroke-width="1.6"/><path d="M5.6,7.4H12.4M5.6,10.6H10" stroke="{ink}" stroke-width="1.5" stroke-linecap="round"/></svg>'
    d = f'<svg viewBox="0 0 18 18" width="18" height="18"><circle cx="8" cy="8" r="4.6" fill="none" stroke="{ink}" stroke-width="1.7"/><path d="M11.4,11.4L15,15" stroke="{ink}" stroke-width="1.9" stroke-linecap="round"/></svg>'
    return a, b, c, d
def bar(m, glyph, h=24, clock="Dom 20 dez  21:40"):
    a, b, c, d = standins(MBINK[m])
    return (f'<div class="mbar" style="height:{h}px;background:{MBBG[m]};color:{MBINK[m]}"><span class="mbl"><b>Hive</b><span>File</span><span>Edit</span><span>View</span><span>Window</span></span>'
            f'{c}{glyph}{b}{d}{a}<span class="mbc">{clock}</span></div>')

# ── the Dock at true scale ──
def nb(kind, size):
    g = {"blue": ("#58b0ff", "#1767e0", '<circle cx="512" cy="512" r="250" fill="none" stroke="#fff" stroke-width="64"/>'),
         "sky": ("#7fd6ff", "#1b8fe8", '<rect x="250" y="340" width="524" height="344" rx="48" fill="#fff"/>'),
         "dark": ("#3a3d44", "#0e0f12", '<path d="M300,380L450,512L300,644" fill="none" stroke="#fff" stroke-width="64" stroke-linecap="round" stroke-linejoin="round"/><path d="M520,650H730" stroke="#fff" stroke-width="64" stroke-linecap="round"/>'),
         "cream": ("#fffbe6", "#ffd84d", '<path d="M300,400H724M300,512H724M300,624H600" stroke="#7a5b00" stroke-width="48" stroke-linecap="round"/>'),
         "red": ("#ff8493", "#e8284f", '<circle cx="512" cy="512" r="190" fill="#fff"/>'),
         "grey": ("#c4c8d0", "#6f7480", '<circle cx="512" cy="512" r="210" fill="none" stroke="#fff" stroke-width="110"/>'),
         "green": ("#7be08a", "#1faa4a", '<rect x="330" y="330" width="364" height="364" rx="80" fill="#fff"/>')}[kind]
    u = f"nb{kind}{size}"
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="{size}" height="{size}" aria-hidden="true"><defs><linearGradient id="{u}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{g[0]}"/><stop offset="1" stop-color="{g[1]}"/></linearGradient></defs>'
            f'<g transform="translate(100 100) scale(0.8047)"><path d="{F.SQ}" fill="url(#{u})"/>{g[2]}</g></svg>')
def dockrow(size, look="default", small=None, uid=""):
    small = size <= 32 if small is None else small
    hive = F.tile("anel", look, size, uid=f"dk{uid}{int(small)}", small=small)
    return "".join([nb("blue", size), nb("sky", size), nb("dark", size), hive, nb("cream", size), nb("red", size), nb("grey", size), nb("green", size)])

CSS = '''body{margin:0;font:11px -apple-system,system-ui;background:#777}svg{display:block;flex:none}
.blk{display:inline-block}.row{display:flex;align-items:center;gap:10px;padding:7px 10px}.d{background:#1b1c1c;color:#eceae4}.l{background:#f3f1ea;color:#19181a}
.mbar{display:flex;align-items:center;gap:14px;padding:0 12px;width:520px;font:500 13px/1 -apple-system,system-ui}.mbl{margin-right:auto;display:flex;gap:16px}.mbl b{font-weight:700}.mbc{font-variant-numeric:tabular-nums}
.mbv{display:flex;align-items:center;gap:14px;padding:3px 12px;height:24px}.dk{display:flex;align-items:flex-end;gap:0;padding:6px 8px}.dkd{background:linear-gradient(140deg,#35507a,#7a4f86 55%,#c8765f)}.dkk{background:linear-gradient(140deg,#10131c,#1d1830 55%,#2c1d24)}'''

def raster_html():
    h = f'<!doctype html><meta charset="utf-8"><style>{CSS}</style>'
    # sizes: as picked, fixed (one drawing), fixed with the small cut; colour and one colour
    for m in "dl":
        h += f'<div><div class="blk" id="sizes-{m}">'
        for row in ("old", "fixed", "cut"):
            for hl in (HL[m], INK[m]):
                h += f'<div class="row {m}">'
                for s in SIZES:
                    if row == "old": h += F.mark_old(s, INK[m], hl)
                    else: h += F.pair(F.anel_small() if (row == "cut" and s <= 20) else F.anel(), s, INK[m], hl)
                h += "</div>"
        h += "</div></div>"
    # the spinner test at 16 and 18 px, one colour
    for m in "dl":
        h += f'<div><div class="blk" id="spin-{m}"><div class="row {m}" style="gap:16px">'
        for s in (16, 18):
            h += spinner("ticks", s, INK[m]) + spinner("dashes", s, INK[m]) + spinner("arc", s, INK[m]) + F.mark_old(s, INK[m], INK[m]) + F.pair(F.anel_small(), s, INK[m], INK[m]) + F.pair(F.anel_small(), s, INK[m], HL[m])
            h += '<span style="width:14px"></span>'
        h += "</div></div></div>"
    # the menu bar at real metrics: 24 pt bars with the four states, then a 22 pt bar
    for m in "dl":
        h += f'<div><div class="blk" id="mb-{m}">' + "".join(bar(m, mb(st, m, 18, "whole"), 24) for st, _ in MB) + bar(m, mb("quiet", m, 18, "whole"), 22) + bar(m, mb("need", m, 18, "whole"), 22) + "</div></div>"
    # the variants, glyph only: today's hexagon, the wall takes the colour, the whole mark takes it, the alert states as cells
    for m in "dl":
        h += f'<div><div class="blk" id="mbv-{m}">'
        for var in ("today", "wall", "whole", "cell"):
            h += f'<div class="mbv" style="background:{MBBG[m]}">' + "".join((mb_today(st, m) if var == "today" else mb(st, m, 18, var)) for st, _ in MB) + "</div>"
        h += "</div></div>"
    # the Dock at true scale: 16 and 32 px tiles, the normal mark and the small cut
    for cls in ("dkd", "dkk"):
        look = "default" if cls == "dkd" else "dark"
        h += f'<div><div class="blk" id="dock-{cls}">'
        for s in (32, 16):
            for small in (False, True):
                h += f'<div class="dk {cls}">{dockrow(s, look, small, uid=f"{cls}{s}")}</div>'
        h += "</div></div>"
    # the mark beside the nine state cells, at 14 and 16 px
    for m in "dl":
        h += f'<div><div class="blk" id="cells-{m}">'
        for s in (14, 16):
            h += f'<div class="row {m}" style="gap:9px">{F.pair(F.anel_small(), s, INK[m], INK[m])}{F.pair(F.anel_small(), s, INK[m], HL[m])}<span style="width:10px"></span>{cells_row(s, m)}</div>'
        h += "</div></div>"
    (Path(__file__).resolve().parent / "raster2.html").write_text(h)
    return h

if __name__ == "__main__":
    raster_html(); print("ok", s_cells() is not None)

"""Hive mark concepts as SVG (96x96 grid). Ink = currentColor, highlight = var(--hl)."""
import math, json

def hexpts(cx, cy, r, pointy=True):
    off = -90 if pointy else 0
    return [(cx + r*math.cos(math.radians(off + 60*i)), cy + r*math.sin(math.radians(off + 60*i))) for i in range(6)]

def rpoly(pts, rad):
    """Closed polygon with rounded corners (arc of radius rad at every vertex)."""
    n = len(pts); d = []
    for i in range(n):
        p = pts[i]; a = pts[i-1]; b = pts[(i+1) % n]
        va = (a[0]-p[0], a[1]-p[1]); vb = (b[0]-p[0], b[1]-p[1])
        la = math.hypot(*va); lb = math.hypot(*vb)
        ua = (va[0]/la, va[1]/la); ub = (vb[0]/lb, vb[1]/lb)
        cosang = max(-1, min(1, ua[0]*ub[0] + ua[1]*ub[1])); ang = math.acos(cosang)
        t = min(rad / math.tan(ang/2), la/2, lb/2)
        r = t * math.tan(ang/2)
        p1 = (p[0] + ua[0]*t, p[1] + ua[1]*t); p2 = (p[0] + ub[0]*t, p[1] + ub[1]*t)
        cross = ua[0]*ub[1] - ua[1]*ub[0]
        sweep = 0 if cross > 0 else 1
        d.append(("M" if i == 0 else "L") + f"{p1[0]:.2f},{p1[1]:.2f}")
        d.append(f"A{r:.2f},{r:.2f} 0 0 {sweep} {p2[0]:.2f},{p2[1]:.2f}")
    return "".join(d) + "Z"

def hexpath(cx, cy, r, rad=0, pointy=True):
    return rpoly(hexpts(cx, cy, r, pointy), rad)

def rrect(x, y, w, h, r):
    return f'<rect x="{x:.2f}" y="{y:.2f}" width="{w:.2f}" height="{h:.2f}" rx="{r}"/>'

HL = 'fill="var(--hl)"'
SQ3 = math.sqrt(3)
M = {}

# 1 — today's: seven cells, one lit
def today():
    r = 14.6; dx = SQ3*r + 2.6; dy = 1.5*r + 2.2; cx, cy = 48, 48
    cells = [(cx-dx/2, cy-dy), (cx+dx/2, cy-dy), (cx-dx, cy), (cx, cy), (cx+dx, cy), (cx-dx/2, cy+dy), (cx+dx/2, cy+dy)]
    out = ""
    for i, (x, y) in enumerate(cells):
        out += f'<path d="{hexpath(x, y, r, 2.4)}" {HL if i == 1 else "opacity=\".78\""}/>'
    return out
M["hoje"] = ("Favo de sete (hoje)", "Sete células, uma acesa. É o ícone atual.", today())

# 2 — trio
def trio():
    r = 20.5; dx = SQ3*r + 3.4; dy = 1.5*r + 3
    c = [(48-dx/2, 34), (48+dx/2, 34), (48, 34+dy)]
    return "".join(f'<path d="{hexpath(x, y, r, 3.4)}" {HL if i == 1 else ""}/>' for i, (x, y) in enumerate(c))
M["trio"] = ("Trio", "O favo reduzido a três células: aguenta melhor em 16 px.", trio())

# 3 — inhabited cell
def habitada():
    o = hexpath(48, 48, 40, 6); i = hexpath(48, 48, 28.5, 3.5)
    return f'<path fill-rule="evenodd" d="{o}{i}"/><path d="{hexpath(48, 48, 13, 3)}" {HL}/>'
M["habitada"] = ("Célula habitada", "Uma célula com alguém dentro: o agente no seu worktree.", habitada())

# 4 — ring of six
def anel():
    R = 36; pts = hexpts(48, 48, R); out = ""
    for i in range(6):
        a, b = pts[i], pts[(i+1) % 6]
        g = 0.2
        p = (a[0] + (b[0]-a[0])*g, a[1] + (b[1]-a[1])*g); q = (a[0] + (b[0]-a[0])*(1-g), a[1] + (b[1]-a[1])*(1-g))
        col = 'stroke="var(--hl)"' if i == 0 else 'stroke="currentColor"'
        out += f'<path d="M{p[0]:.2f},{p[1]:.2f}L{q[0]:.2f},{q[1]:.2f}" {col} stroke-width="11" stroke-linecap="round" fill="none"/>'
    return out
M["anel"] = ("Anel de seis", "Seis paredes, seis agentes à sua volta; a que acende é a que precisa de você.", anel())

# 5 — H-signal: the cell's two walls + the signal dot
def hsinal(dot=True, w=15, R=41, dotr=9.5):
    p = hexpts(48, 48, R)  # top, ur, lr, bottom, ll, ul
    ul, ll, ur, lr = p[5], p[4], p[1], p[2]
    s = (p[0][1] - ul[1]) / (p[0][0] - ul[0])  # roof slope (negative)
    left = [(ul[0], ul[1]), (ul[0]+w, ul[1] + s*w), (ll[0]+w, ll[1] - s*w), (ll[0], ll[1])]
    right = [(96-x, y) for x, y in left][::-1]
    out = f'<path d="{rpoly(left, 3.2)}"/><path d="{rpoly(right, 3.2)}"/>'
    if dot: out += f'<circle cx="48" cy="48" r="{dotr}" {HL}/>'
    return out
M["hsinal"] = ("H‑sinal", "As duas paredes de uma célula e, no lugar da barra do H, o sinal do agente. A marca muda com o estado.", hsinal())

# 6 — H of boxes
def hcaixas(lit=4):
    s, g = 24, 6; o = (96 - (3*s + 2*g)) / 2; out = ""; k = 0
    for row in range(3):
        for col in range(3):
            if col == 1 and row != 1: continue
            x, y = o + col*(s+g), o + row*(s+g)
            idx = row*3 + col
            out += f'<g {HL if idx == lit else ""}>{rrect(x, y, s, s, 5.5)}</g>'
    return out
M["hcaixas"] = ("H de caixas", "Sete caixas formam o H: caixas de apiário, worktrees lado a lado, painéis da janela. Uma está acesa.", hcaixas())

# 7 — negative H in a hexagon (the cliché, for honesty)
def hneg():
    o = hexpath(48, 48, 42, 6)
    h = "M33,28h9v15.5h12V28h9v40h-9V52.5H42V68h-9Z"
    return f'<path fill-rule="evenodd" d="{o}{h}"/>'
M["hneg"] = ("H no hexágono", "O caminho óbvio. Mostrado para descartar: é o desenho de HackerRank, HashiCorp e dezenas de outros.", hneg())

# 8 — entrance: a cell with a gap and one out
def entrada():
    R = 36; pts = hexpts(48, 50, R); out = ""
    seq = [pts[1], pts[2], pts[3], pts[4], pts[5], pts[0]]
    d = "M" + "L".join(f"{x:.2f},{y:.2f}" for x, y in seq)
    out += f'<path d="{d}" fill="none" stroke="currentColor" stroke-width="10" stroke-linejoin="round" stroke-linecap="round"/>'
    mx, my = (pts[0][0]+pts[1][0])/2 + 6, (pts[0][1]+pts[1][1])/2 - 9
    out += f'<circle cx="{mx:.2f}" cy="{my:.2f}" r="10" {HL}/>'
    return out
M["entrada"] = ("A entrada", "Uma célula aberta e alguém do lado de fora chamando: o aviso de pendência vira a própria marca.", entrada())

# 9 — waggle dance: the signal that says where to look
def danca():
    out = '<g transform="rotate(-30 48 48)" fill="none" stroke="currentColor" stroke-width="9" stroke-linecap="round" stroke-linejoin="round">'
    out += '<path d="M48,20 A21,28 0 1 0 48,76"/><path d="M48,20 A21,28 0 1 1 48,76"/>'
    out += '</g><g transform="rotate(-30 48 48)" fill="none" stroke="var(--hl)" stroke-width="9" stroke-linecap="round" stroke-linejoin="round"><path d="M48,25 l-6,7.6 12,7.6 -12,7.6 12,7.6 -12,7.6 6,7.6"/></g>'
    return out
M["danca"] = ("A dança", "A dança em oito com que a abelha diz às outras onde olhar. É o que o Hive faz: aponta quem precisa de você.", danca())

# 10 — swarm
def enxame():
    dots = [(48, 48, 11, True), (22, 30, 6.5, False), (70, 22, 5, False), (80, 50, 7, False), (64, 76, 5.5, False), (30, 70, 7.5, False), (12, 54, 4, False), (44, 16, 4.5, False), (84, 78, 3.5, False), (50, 86, 3.2, False)]
    return "".join(f'<circle cx="{x}" cy="{y}" r="{r}" {HL if h else ""}/>' for x, y, r, h in dots)
M["enxame"] = ("Enxame", "Muitos pontos, um chama. Diz “vários agentes ao mesmo tempo”, mas não tem silhueta própria.", enxame())

# 11 — the watch: the cell's roofs + the dot = an eye
def vigia():
    R = 41; p = hexpts(48, 48, R)
    top = f"M{p[5][0]:.2f},{p[5][1]:.2f}L{p[0][0]:.2f},{p[0][1]:.2f}L{p[1][0]:.2f},{p[1][1]:.2f}"
    bot = f"M{p[4][0]:.2f},{p[4][1]:.2f}L{p[3][0]:.2f},{p[3][1]:.2f}L{p[2][0]:.2f},{p[2][1]:.2f}"
    return f'<path d="{top}{bot}" fill="none" stroke="currentColor" stroke-width="11" stroke-linejoin="round" stroke-linecap="round"/><circle cx="48" cy="48" r="11" {HL}/>'
M["vigia"] = ("O vigia", "O telhado e o chão da célula, sem as paredes, e o ponto no meio: um olho. Observar sem controlar.", vigia())

# 12 — branches: one repository, three worktrees, three agents
def ramos():
    out = '<g fill="none" stroke="currentColor" stroke-width="9" stroke-linecap="round" stroke-linejoin="round">'
    out += '<path d="M48,86V34"/><path d="M48,66 C48,52 22,56 22,36"/><path d="M48,66 C48,52 74,56 74,36"/></g>'
    out += f'<circle cx="48" cy="20" r="9"/><circle cx="22" cy="22" r="9"/><circle cx="74" cy="22" r="9" {HL}/>'
    return out
M["ramos"] = ("Ramos", "Um repositório, três worktrees, três agentes: o desenho do produto. Lembra demais um ícone de git.", ramos())

# 13 — the Langstroth stack
def caixa():
    out = rrect(14, 12, 68, 11, 4) + rrect(20, 27, 56, 17, 3.5) + f'<g {HL}>{rrect(20, 48, 56, 17, 3.5)}</g>'
    out += '<path fill-rule="evenodd" d="M23.5,69h49a3.5,3.5 0 0 1 3.5,3.5v10a3.5,3.5 0 0 1-3.5,3.5h-49a3.5,3.5 0 0 1-3.5-3.5v-10a3.5,3.5 0 0 1 3.5-3.5ZM39,79h18a2,2 0 0 1 0,4h-18a2,2 0 0 1 0-4Z"/>'
    return out
M["caixa"] = ("A caixa", "A colmeia de verdade do apicultor: caixas empilhadas, uma pintada. Literal; perto do logo do beehiiv.", caixa())

# 14 — filling cell
def enchendo():
    o = hexpath(48, 48, 41, 6); i = hexpath(48, 48, 30.5, 3.5)
    pts = hexpts(48, 48, 24.5)
    lvl = 46
    # honey: lower part of inner hexagon, with a gentle meniscus
    lx = pts[4][0]; rx = pts[2][0]
    honey = f"M{lx:.2f},{lvl} Q48,{lvl+7} {rx:.2f},{lvl} L{pts[2][0]:.2f},{pts[2][1]:.2f} L{pts[3][0]:.2f},{pts[3][1]:.2f} L{pts[4][0]:.2f},{pts[4][1]:.2f}Z"
    return f'<path fill-rule="evenodd" d="{o}{i}"/><path d="{honey}" {HL} stroke="var(--hl)" stroke-width="4" stroke-linejoin="round"/>'
M["enchendo"] = ("Célula enchendo", "O trabalho como mel subindo na célula: vazia, enchendo, cheia. A marca é também uma medida.", enchendo())

# 15 — lowercase h with the signal as its dot
def hmin():
    out = '<path d="M22,10h13v30.5l15-8.7a10,10 0 0 1 10,0l9,5.2a10,10 0 0 1 5,8.7V86H61V50.5l-6-3.5-20,11.5V86H22Z"/>'
    out += f'<circle cx="67.5" cy="17" r="8.5" {HL}/>'
    return out
M["hmin"] = ("h com sinal", "Um h minúsculo com o ombro em ângulo de favo e o pingo do i como sinal. Marca tipográfica.", hmin())

# 16 — seven states
def sete():
    r = 10.2; dx = 28.5; dy = 24.7; cx, cy = 48, 48
    c = [(cx-dx/2, cy-dy), (cx+dx/2, cy-dy), (cx-dx, cy), (cx, cy), (cx+dx, cy), (cx-dx/2, cy+dy), (cx+dx/2, cy+dy)]
    o = ""
    x, y = c[0]; o += f'<circle cx="{x}" cy="{y}" r="{r-2.2}" fill="none" stroke="currentColor" stroke-width="4.4" stroke-dasharray="6.5 5.2" stroke-linecap="round"/>'
    x, y = c[1]; o += f'<circle cx="{x}" cy="{y}" r="{r}" {HL}/>'
    x, y = c[2]; o += f'<circle cx="{x}" cy="{y}" r="{r-2.2}" fill="none" stroke="currentColor" stroke-width="4.4"/>'
    x, y = c[3]; o += f'<circle cx="{x}" cy="{y}" r="{r-2.2}" fill="none" stroke="currentColor" stroke-width="4.4"/><circle cx="{x}" cy="{y}" r="3.4"/>'
    x, y = c[4]; o += f'<path d="{rpoly([(x-r, y-r), (x+r, y-r), (x+r, y+r), (x-r, y+r)], 3)}"/>'
    x, y = c[5]; o += f'<path d="{rpoly([(x, y-r-1), (x+r+1, y+r-1.5), (x-r-1, y+r-1.5)], 2.6)}"/>'
    x, y = c[6]; o += f'<circle cx="{x}" cy="{y}" r="{r-2.2}" fill="none" stroke="currentColor" stroke-width="4.4" opacity=".5"/>'
    return o
M["sete"] = ("Sete estados", "O favo de hoje, mas cada célula é um estado de agente. Rico como ilustração; some em tamanho pequeno.", sete())

def svg(key, size=96, hl="#f0a72a", ink="currentColor", extra=""):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 96 96" width="{size}" height="{size}" fill="{ink}" style="--hl:{hl};color:{ink}" role="img" aria-label="{M[key][0]}" {extra}>{M[key][2]}</svg>'

if __name__ == "__main__":
    json.dump({k: {"name": v[0], "note": v[1], "svg": v[2]} for k, v in M.items()}, open("marks.json", "w"), ensure_ascii=False, indent=1)
    cells = ""
    for k, (name, note, body) in M.items():
        cells += f'<div class="c"><div class="big">{svg(k, 132)}</div><div class="row"><span class="d">{svg(k, 64)}</span><span class="d">{svg(k, 32)}</span><span class="d">{svg(k, 16)}</span><span class="l">{svg(k, 32, ink="#19181a")}</span><span class="l">{svg(k, 16, ink="#19181a")}</span></div><b>{name}</b><p>{note}</p></div>'
    open("sheet.html", "w").write(f'<!doctype html><meta charset="utf-8"><style>body{{margin:0;background:#141316;color:#eceae4;font:13px/1.4 -apple-system;padding:20px;display:grid;grid-template-columns:repeat(4,1fr);gap:14px}}.c{{background:#1d1c20;border:1px solid #2f2d33;border-radius:12px;padding:16px}}.big{{display:grid;place-items:center;height:170px}}.row{{display:flex;align-items:center;gap:10px;margin:6px 0 10px}}.row span{{display:grid;place-items:center;padding:6px;border-radius:6px}}.d{{background:#26252a}}.l{{background:#f1efe9}}p{{margin:4px 0 0;color:#a9a59c;font-size:12px}}</style>{cells}')
    print(len(M), "marks")

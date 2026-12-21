#!/usr/bin/env python3
"""Contrast and colour-blind checks of a direction's theme pair.
  python3 contrast.py <dir>/theme.json            -> failing pairs on the console
  python3 contrast.py <dir>/theme.json --html     -> an HTML fragment (tables) on stdout
Floors (33.19): text >= 4.5:1, icons / non-text / focus ring >= 3:1, on every surface they appear on."""
import json, math, sys, itertools, html
BASE = json.load(open("@WT@/src/transport/mockThemes.json"))

def rgb(h):
    h = h.lstrip("#")
    if len(h) == 3: h = "".join(c*2 for c in h)
    return tuple(int(h[i:i+2], 16)/255 for i in (0, 2, 4)), (int(h[6:8], 16)/255 if len(h) >= 8 else 1.0)
def lin(c): return c/12.92 if c <= 0.04045 else ((c+0.055)/1.055)**2.4
def over(fg, bg):
    """fg (maybe with alpha) composited on bg -> opaque rgb"""
    (f, a), (b, _) = rgb(fg), rgb(bg)
    return tuple(f[i]*a + b[i]*(1-a) for i in range(3))
def lum(c): return 0.2126*lin(c[0]) + 0.7152*lin(c[1]) + 0.0722*lin(c[2])
def cr(fg, bg):
    b = rgb(bg)[0]; f = over(fg, bg)
    la, lb = lum(f), lum(b); hi, lo = max(la, lb), min(la, lb)
    return (hi+0.05)/(lo+0.05)
# colour-blind simulation (Machado, Oliveira & Fernandes 2009, severity 1.0), in linear RGB
CVD = {
 "protanopia":   [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
 "deuteranopia": [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]],
 "tritanopia":   [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]],
}
def sim(c, kind):
    l = [lin(x) for x in c]
    if kind == "normal": return l
    m = CVD[kind]; return [max(0, min(1, sum(m[i][j]*l[j] for j in range(3)))) for i in range(3)]
def oklab(l):
    L = 0.4122214708*l[0] + 0.5363325363*l[1] + 0.0514459929*l[2]
    M = 0.2119034982*l[0] + 0.6806995451*l[1] + 0.1073969566*l[2]
    S = 0.0883024619*l[0] + 0.2817188376*l[1] + 0.6299787005*l[2]
    L, M, S = (x ** (1/3) for x in (L, M, S))
    return (0.2104542553*L + 0.7936177850*M - 0.0040720468*S, 1.9779984951*L - 2.4285922050*M + 0.4505937099*S, 0.0259040371*L + 0.7827717662*M - 0.8086757660*S)
def de(a, b, kind):
    A, B = oklab(sim(rgb(a)[0], kind)), oklab(sim(rgb(b)[0], kind))
    return 100*math.sqrt(sum((A[i]-B[i])**2 for i in range(3)))
def tohex(l):
    def g(x): return 12.92*x if x <= 0.0031308 else 1.055*x**(1/2.4) - 0.055
    return "#%02x%02x%02x" % tuple(round(255*max(0, min(1, g(x)))) for x in l)

SURF = ["--bg", "--panel", "--bar", "--hover", "--selected"]
TEXT = ["--text", "--text-2", "--text-3"]
STATES = ["--state-working", "--state-subagents", "--state-permission", "--state-you", "--state-error", "--state-idle", "--state-ended"]
GIT = ["--git-added", "--git-modified", "--git-deleted", "--git-renamed"]
DIFF = ["--diff-added", "--diff-modified", "--diff-removed", "--diff-renamed"]
SYN = ["--syn-plain", "--syn-keyword", "--syn-name", "--syn-function", "--syn-constant", "--syn-type", "--syn-operator", "--syn-string", "--syn-comment"]
ANSI = ["foreground", "red", "green", "yellow", "blue", "magenta", "cyan", "white", "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue", "brightMagenta", "brightCyan", "brightWhite"]

def resolve(theme, ap):
    base = BASE[ap]["one-dark" if ap == "dark" else "one-light"]
    v = {**base["vars"], **theme.get(ap, {}).get("vars", {})}
    t = {**base["terminal"]["colors"], **theme.get(ap, {}).get("terminal", {})}
    return v, t

def rows(theme, ap):
    v, t = resolve(theme, ap); out = []
    for k in TEXT: out.append(("Texto", k, v[k], [(s, cr(v[k], v[s])) for s in SURF], 4.5))
    out.append(("Destaque", "--accent", v["--accent"], [(s, cr(v["--accent"], v[s])) for s in SURF], 3.0))
    out.append(("Foco", "--focus", v["--focus"], [(s, cr(v["--focus"], v[s])) for s in SURF], 3.0))
    for k in STATES: out.append(("Estados", k, v[k], [(s, cr(v[k], v[s])) for s in SURF], 3.0))
    for k in GIT: out.append(("Git (ícones)", k, v[k], [(s, cr(v[k], v[s])) for s in SURF], 3.0))
    for k in DIFF: out.append(("Diff (texto)", k, v[k], [(s, cr(v[k], v[s])) for s in ["--bg", "--panel", "--hover", "--selected"]], 4.5))
    return out, v, t

def singles(v, t):
    s = [("--on-accent sobre --accent", cr(v["--on-accent"], v["--accent"]), 4.5), ("--on-accent sobre --accent-hover", cr(v["--on-accent"], v["--accent-hover"]), 4.5),
         ("--on-accent sobre --state-you", cr(v["--on-accent"], v["--state-you"]), 4.5), ("--on-accent sobre --state-permission", cr(v["--on-accent"], v["--state-permission"]), 4.5),
         ("--presence-ink sobre --presence-0", cr(v["--presence-ink"], v["--presence-0"]), 4.5)]
    for k in SYN: s.append((f"sintaxe {k[6:]} {v[k]} sobre --bg", cr(v[k], v["--bg"]), 4.5))
    for k in ANSI: s.append((f"terminal {k} {t[k]} sobre o fundo", cr(t[k], t["background"]), 4.5))
    s.append(("terminal cursor sobre o fundo", cr(t["cursor"], t["background"]), 3.0))
    s.append(("terminal texto sobre a seleção", cr(t["foreground"], tohex([lin(x) for x in over(t["selectionBackground"], t["background"])])), 4.5))
    return s

def cvd(v):
    res = []
    for kind in ("normal", "protanopia", "deuteranopia", "tritanopia"):
        worst = sorted(((de(v[a], v[b], kind), a, b) for a, b in itertools.combinations(STATES, 2)))[:3]
        res.append((kind, worst))
    return res

def main():
    path = sys.argv[1]; theme = json.load(open(path)); as_html = "--html" in sys.argv
    fails = 0; H = []
    for ap, label in (("dark", "Escuro"), ("light", "Claro")):
        rws, v, t = rows(theme, ap)
        if as_html:
            H.append(f'<h4>{label}: contraste em cada superfície</h4><div class="tablewrap"><table><tr><th>Cor</th><th>Valor</th>' + "".join(f'<th class="n">{s[2:]}<br><span style="display:inline-block;width:28px;height:10px;border-radius:3px;background:{v[s]};border:1px solid var(--line)"></span></th>' for s in SURF) + '<th class="n">mínimo</th></tr>')
        for grp, k, val, cs, floor in rws:
            cells = ""; by = dict(cs)
            for s in SURF:   # every value under its own surface's column; a pair that is never drawn stays empty
                if s not in by:
                    cells += '<td class="n" title="este par não aparece na tela">–</td>'; continue
                c = by[s]; bad = c < floor
                fails += bad
                if bad and not as_html: print(f"FAIL {ap} {k} {val} on {s} {v[s]}: {c:.2f} < {floor}")
                cells += f'<td class="n {"bad" if bad else ""}">{c:.2f}</td>'
            if as_html: H.append(f'<tr><td><span style="display:inline-block;width:12px;height:12px;border-radius:50%;background:{val};vertical-align:-1px;margin-right:6px;border:1px solid var(--line)"></span>{grp} <code>{k}</code></td><td class="n">{val}</td>{cells}<td class="n">{floor}</td></tr>')
        if as_html: H.append("</table></div>")
        sg = singles(v, t)
        if as_html: H.append(f'<div class="tablewrap"><table><tr><th>{label}: pares únicos</th><th class="n">contraste</th><th class="n">mínimo</th></tr>')
        for name, c, floor in sg:
            bad = c < floor; fails += bad
            if bad and not as_html: print(f"FAIL {ap} {name}: {c:.2f} < {floor}")
            if as_html: H.append(f'<tr><td>{html.escape(name)}</td><td class="n {"bad" if bad else ""}">{c:.2f}</td><td class="n">{floor}</td></tr>')
        if as_html: H.append("</table></div>")
        cv = cvd(v)
        if as_html:
            H.append(f'<div class="tablewrap"><table><tr><th>{label}: estados sob daltonismo simulado</th>' + "".join(f"<th>{k[8:] or 'estado'}</th>" for k in STATES) + "<th>pares mais próximos (ΔE OKLab × 100)</th></tr>")
            names = {"normal": "Visão comum", "protanopia": "Protanopia (sem vermelho)", "deuteranopia": "Deuteranopia (sem verde)", "tritanopia": "Tritanopia (sem azul)"}
            for kind, worst in cv:
                sw = "".join(f'<td><span style="display:inline-block;width:34px;height:18px;border-radius:4px;background:{tohex(sim(rgb(v[k])[0], kind))}"></span></td>' for k in STATES)
                H.append(f"<tr><td>{names[kind]}</td>{sw}<td>" + " · ".join(f"{a[8:]}/{b[8:]} {d:.0f}" for d, a, b in worst) + "</td></tr>")
            H.append("</table></div>")
        else:
            for kind, worst in cv: print(f"  {ap} {kind}: closest states " + ", ".join(f"{a[8:]}/{b[8:]}={d:.1f}" for d, a, b in worst))
    if as_html: print("\n".join(H))
    else: print(f"{fails} failing pair(s)")

if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""A test sheet of the state family: sizes, surfaces, one grey, colour-blind simulation, squint, and the two older
families beside it.  python3 sheet.py [out.html]"""
import json, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent; SRC = HERE.parent.parent.parent
T = json.loads((HERE.parent / "theme.base.json").read_text())
P = HERE.parent / "theme.states.json"
if P.exists():
    for m, d in json.loads(P.read_text()).items(): T[m]["vars"].update(d.get("vars", {}))
G = json.loads((HERE / "glyphs.json").read_text()); V = json.loads((HERE / "variants.json").read_text())
GA = json.loads((SRC / "dir/a/glyphs.json").read_text())["states"]; GD = json.loads((SRC / "dir/d/glyphs.json").read_text())["states"]
ORDER = ["idle", "working", "with_subagents", "waiting_you", "waiting_permission", "waiting_plan", "waiting_answer", "error", "ended"]
COL = {"idle": "--state-idle", "working": "--state-working", "with_subagents": "--state-subagents", "waiting_you": "--state-you",
       "waiting_permission": "--state-permission", "waiting_plan": "--state-permission", "waiting_answer": "--state-permission",
       "error": "--state-error", "ended": "--state-ended"}
def svg(body, st, size, vb="0 0 16 16", cls=""):
    return f'<svg class="g {cls}" data-state="{st}" viewBox="{vb}" width="{size}" height="{size}" fill="none" style="color:var({COL[st]})">{body}</svg>'
def row(fam, size, vb="0 0 16 16", cls="", order=ORDER):
    return "".join(f'<span class="c">{svg(fam[s], s, size, vb, cls)}</span>' for s in order)
def vars_(m):
    return ";".join(f"{k}:{v}" for k, v in T[m]["vars"].items() if v.startswith("#"))
CSS = """
body{margin:0;font:12px/1.3 system-ui;background:#888;color:#111}
.th{padding:10px 14px;display:inline-block;vertical-align:top}
.sf{display:flex;align-items:center;gap:0;padding:5px 8px}
.sf b{width:74px;font-weight:400;font-size:10px;color:var(--text-3)}
.c{display:inline-flex;width:26px;height:20px;align-items:center;justify-content:center}
.g{overflow:visible;--r-fill:var(--amber);--r-edge:var(--amber-edge);--r-ink:var(--amber-ink);
   --g-base:var(--state-ended);--g-lit:var(--text);--g-fill:var(--amber);--g-edge:var(--amber-edge);--g-ink:var(--error-ink)}
.g[data-state=error]{--g-fill:var(--state-error);--g-edge:var(--state-error)}
.g.s11{--r-sw:1.9;--r-sw-thin:1.7;--r-sw-dash:2.3}
.g[data-state=waiting_permission],.g[data-state=waiting_plan],.g[data-state=waiting_answer]{color:var(--amber-edge)}
.grey .g{color:var(--text-2)!important;--r-fill:var(--text-2);--r-edge:var(--text-2);--r-ink:var(--bar);--g-fill:var(--text-2);--g-edge:var(--text-2);--g-base:var(--text-2);--g-lit:var(--text-2);--amber:var(--text-2);--amber-edge:var(--text-2)}
.big .c{width:84px;height:76px}
h3{margin:8px 14px 2px;font-size:12px}
.lab{display:flex;padding:0 8px 0 82px;font-size:8px;color:var(--text-3)}.lab span{width:26px;text-align:center;overflow:hidden}
.big .lab span,.big+.lab span{width:84px}
"""
FILT = """<svg width="0" height="0" style="position:absolute"><defs>
<filter id="deut" color-interpolation-filters="linearRGB"><feColorMatrix type="matrix" values="0.367322 0.860646 -0.227968 0 0  0.280085 0.672501 0.047413 0 0  -0.011820 0.042940 0.968881 0 0  0 0 0 1 0"/></filter>
<filter id="prot" color-interpolation-filters="linearRGB"><feColorMatrix type="matrix" values="0.152286 1.052583 -0.204868 0 0  0.114503 0.786281 0.099216 0 0  -0.003882 -0.048116 1.051998 0 0  0 0 0 1 0"/></filter>
</defs></svg>"""
SURF = [("frame", "--bar"), ("pane", "--bg"), ("hover", "--hover"), ("selected", "--selected"), ("sel. hover", "--selected-hover")]
def block(m, fam, name, vb="0 0 16 16", extra=""):
    h = f'<div class="th {extra}" style="{vars_(m)};background:var(--bar)"><div style="color:var(--text-2);font-size:10px;padding:0 8px 4px">{name} · {m}</div>'
    h += '<div class="lab">' + "".join(f"<span>{s.replace('waiting_', 'w_')[:6]}</span>" for s in ORDER) + "</div>"
    for label, v in SURF:
        h += f'<div class="sf" style="background:var({v})"><b>{label} 14</b>{row(fam, 14, vb)}</div>'
        h += f'<div class="sf" style="background:var({v})"><b>{label} 11</b>{row(fam, 11, vb, "s11")}</div>'
    return h + "</div>"
def strip(names):
    """A compact page with a few blocks, for a hard-pixel enlargement: <family>-<mode>[-grey|-deut|-prot|-blur]"""
    global SURF
    SURF = [SURF[0], SURF[3]]
    fams = {"new": (G, "0 0 16 16"), "d": (GD, "1 1 14 14"), "old": (GA, "0 0 16 16")}
    h = f"<!DOCTYPE html><meta charset=utf-8><style>{CSS}body{{background:#555}}</style>{FILT}<div id=s style='display:inline-block'>"
    for n in names:
        f, m, *x = n.split("-"); x = x[0] if x else ""
        b = block(m, fams[f][0], n, fams[f][1], "grey" if x == "grey" else "")
        if x in ("deut", "prot"): b = f'<div style="display:inline-block;filter:url(#{x})">{b}</div>'
        if x == "blur": b = f'<div style="display:inline-block;filter:blur(.8px)">{b}</div>'
        h += b
    if not names:   # the variants
        vs = list(V)
        import os
        for m in os.environ.get("MODES", "dark").split(","):
            for g in ("", "grey"):
                h += f'<div class="th {g}" style="{vars_(m)};background:var(--bar)"><div class="lab" style="padding-left:8px">' + "".join(f"<span style='width:30px'>{k.split('/')[1][:5]}</span>" for k in vs) + "</div>"
                for size, cls in ((14, ""), (11, "s11")):
                    h += '<div class="sf" style="background:var(--bar)">' + "".join(f'<span class="c" style="width:30px">{svg(V[k], k.split("/")[0], size, cls=cls)}</span>' for k in vs) + "</div>"
                h += "</div>"
    (HERE / "strip.html").write_text(h + "</div>")
def main():
    if len(sys.argv) > 1 and sys.argv[1] == "strip": return strip(sys.argv[2:])
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE / "sheet.html"
    h = f"<!DOCTYPE html><meta charset=utf-8><style>{CSS}</style>{FILT}"
    for m in ("dark", "light"):
        h += f'<div class="th big" style="{vars_(m)};background:var(--bar)"><div class="sf" style="background:var(--bar)">{row(G, 64)}</div><div class="sf" style="background:var(--bg)">{row(G, 32)}{row(G, 22)}</div></div>'
    h += "<h3>new family</h3>" + block("dark", G, "new") + block("light", G, "new")
    h += "<h3>one grey</h3>" + block("dark", G, "new, grey", extra="grey") + block("light", G, "new, grey", extra="grey")
    h += "<h3>deuteranopia / protanopia</h3>" + "".join(f'<div style="display:inline-block;filter:url(#{f})">{block(m, G, f)}</div>' for f in ("deut", "prot") for m in ("dark", "light"))
    h += "<h3>squint (blur 1px)</h3>" + "".join(f'<div style="display:inline-block;filter:blur(1px)">{block(m, G, "blur")}</div>' for m in ("dark", "light"))
    h += "<h3>D's family</h3>" + block("dark", GD, "D", "1 1 14 14") + block("light", GD, "D", "1 1 14 14") + block("dark", GD, "D grey", "1 1 14 14", "grey")
    h += "<h3>old mix (A's cells, three colours)</h3>" + block("dark", GA, "old mix") + block("light", GA, "old mix") + block("dark", GA, "old mix grey", extra="grey")
    vs = list(V)
    h += "<h3>variants: " + ", ".join(vs) + "</h3>"
    for m in ("dark", "light"):
        h += f'<div class="th" style="{vars_(m)};background:var(--bar)">'
        for size, cls in ((48, ""), (14, ""), (11, "s11")):
            h += '<div class="sf" style="background:var(--bar)">' + "".join(f'<span class="c" style="width:{max(26, size+12)}px;height:{size+8}px">{svg(V[k], k.split("/")[0], size, cls=cls)}</span>' for k in vs) + "</div>"
        h += "</div>"
    out.write_text(h); print("wrote", out)
if __name__ == "__main__": main()

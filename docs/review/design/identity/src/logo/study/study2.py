import sys; sys.path.insert(0, "..")
import final as F
from anel2 import anel3, anelx, svg_of
SIZES = (12, 14, 16, 18, 20, 24, 32)
V = {
 "old":      None,
 "z-round":  anel3(),
 "z-mitre":  anel3(join="miter", cap="butt", g=0.20),
 "z-mround": anel3(join="miter", cap="round"),
 "z-wide":   anel3(g=0.28, sw=12),
 "z-ajar":   anel3(push=5.5, R=34),
 "x-5":      anelx(gap=5),
 "x-7":      anelx(gap=7.5),
 "x-ajar":   anelx(gap=5, push=5, R=33),
 "x-thick":  anelx(gap=8, sw=13.5, R=34),
}
def one(name, size, ink, hl):
    if name == "old": return F.mark("anel", size, ink, hl)
    return svg_of(V[name], size, ink, hl)
h = '<!doctype html><meta charset="utf-8"><style>body{margin:0;font:11px -apple-system;background:#777}.r{display:flex}.c{display:flex;gap:10px;align-items:center;padding:8px 10px}.d{background:#1b1c1c;color:#eee}.l{background:#f3f1ea;color:#111}.t{background:#1b1c1c;color:#eee}.u{background:#f3f1ea;color:#111}svg{display:block}b{width:54px;font-weight:400}</style>'
for name in V:
    h += '<div class="r">'
    for cls, ink, hl in (("d", "#eceae4", "#f0a72a"), ("l", "#19181a", "#d98a00"), ("t", "#eceae4", "#eceae4"), ("u", "#19181a", "#19181a")):
        h += f'<div class="c {cls}"><b>{name}</b>' + "".join(one(name, s, ink, hl) for s in SIZES) + "</div>"
    h += "</div>"
open("study2.html", "w").write('<div id="all" style="display:inline-block">' + h + "</div>")
big = '<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#1b1c1c;color:#eee;font:12px -apple-system}div{display:inline-block;padding:10px;text-align:center}.l{background:#f3f1ea;color:#111}</style><div id="all" style="display:block;padding:0">'
for name in V: big += f'<div>{one(name, 130, "#eceae4", "#f0a72a")}<br>{name}</div>'
big += "<br>"
for name in V: big += f'<div class="l">{one(name, 130, "#19181a", "#19181a")}<br>{name}</div>'
open("big2.html", "w").write(big + "</div>")

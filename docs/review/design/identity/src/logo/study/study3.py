import sys; sys.path.insert(0, "..")
import final as F
from anel2 import anel3, anelz, svg_of
SIZES = (12, 14, 16, 18, 20, 24, 32)
V = {
 "old":      None,
 "z-round":  anel3(),
 "soft2.6":  anelz(),
 "soft4":    anelz(rad=4.2),
 "soft-g18": anelz(g=0.18, g_door=0.14),
 "soft-g28": anelz(g=0.28, g_door=0.20, sw=12),
 "soft-ajar":anelz(push=5, R=34, g_door=0.16),
 "small-a":  anelz(R=38, sw=11.5, g=0.30, g_door=0.20, rad=1.5),
 "small-b":  anelz(R=38, sw=13, g=0.32, g_door=0.22, rad=1.5),
 "small-r":  anel3(R=38, sw=11, g=0.32),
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
open("study3.html", "w").write('<div id="all" style="display:inline-block">' + h + "</div>")
big = '<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#1b1c1c;color:#eee;font:12px -apple-system}div{display:inline-block;padding:10px;text-align:center}.l{background:#f3f1ea;color:#111}</style><div id="all" style="display:block;padding:0">'
for name in V: big += f'<div>{one(name, 130, "#eceae4", "#f0a72a")}<br>{name}</div>'
big += "<br>"
for name in V: big += f'<div class="l">{one(name, 130, "#19181a", "#19181a")}<br>{name}</div>'
open("big3.html", "w").write(big + "</div>")

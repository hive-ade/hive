import sys; sys.path.insert(0, "..")
import final as F
from anel2 import svg2
SIZES = (12, 14, 16, 18, 20, 24, 32)
V = {
 "old":      None,
 "oldsmall": None,
 "flush":    dict(R=34, sw=12, gap=5),
 "flushw":   dict(R=34, sw=12, gap=7.5),
 "stub":     dict(R=34, sw=12, gap=5, stub=9),
 "ajar":     dict(R=33, sw=12, gap=5, push=5),
 "ajarw":    dict(R=33, sw=11.5, gap=6.5, push=6.5),
 "thick":    dict(R=33.5, sw=14, gap=7),
 "thin":     dict(R=35.5, sw=9.5, gap=7),
}
def one(name, size, ink, hl):
    if name == "old": return F.mark("anel", size, ink, hl)
    if name == "oldsmall": return F.mark_small(size, ink, hl)
    return svg2(size, ink, hl, **V[name])
h = '<!doctype html><meta charset="utf-8"><style>body{margin:0;font:11px -apple-system;background:#777}.r{display:flex}.c{display:flex;gap:10px;align-items:center;padding:8px 10px}.d{background:#1b1c1c;color:#eee}.l{background:#f3f1ea;color:#111}.t{background:#1b1c1c;color:#eee}.u{background:#f3f1ea;color:#111}svg{display:block}b{width:54px;font-weight:400}</style>'
for name in V:
    h += '<div class="r" id="row-%s">' % name
    for cls, ink, hl in (("d", "#eceae4", "#f0a72a"), ("l", "#19181a", "#d98a00"), ("t", "#eceae4", "#eceae4"), ("u", "#19181a", "#19181a")):
        h += f'<div class="c {cls}"><b>{name}</b>' + "".join(one(name, s, ink, hl) for s in SIZES) + "</div>"
    h += "</div>"
open("study.html", "w").write('<div id="all" style="display:inline-block">' + h + "</div>")
big = '<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#1b1c1c;color:#eee;font:12px -apple-system}div{display:inline-block;padding:14px;text-align:center}.l{background:#f3f1ea;color:#111}</style><div id="all" style="display:block;padding:0">'
for name in V:
    big += f'<div>{one(name, 150, "#eceae4", "#f0a72a")}<br>{name}</div>'
big += "<br>"
for name in V:
    big += f'<div class="l">{one(name, 150, "#19181a", "#d98a00")}<br>{name}</div>'
open("big.html", "w").write(big + "</div>")
print("ok")

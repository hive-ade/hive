#!/usr/bin/env python3
"""The proof pictures of the state family, for the page: each is rendered at 1x (or 2x) and enlarged with hard pixels.
  python3 figs.py     -> identity/img/r/s-*.png"""
import base64, struct, subprocess, sys
from pathlib import Path
import sheet as S
HERE = Path(__file__).resolve().parent
OUT = HERE.parent.parent.parent.parent / "identity/img/r"; OUT.mkdir(parents=True, exist_ok=True)
WT = "@WT@"
SHOT = str(HERE.parent.parent.parent / "tools/shot.mjs")
SHORT = {"idle": "idle", "working": "working", "with_subagents": "subagents", "waiting_you": "for you", "waiting_permission": "permission",
         "waiting_plan": "plan", "waiting_answer": "answer", "error": "error", "ended": "ended"}
FAM = {"new": (S.G, "0 0 16 16", "R"), "d": (S.GD, "1 1 14 14", "D"), "old": (S.GA, "0 0 16 16", "old mix")}
ALL = [("frame", "--bar"), ("pane", "--bg"), ("hover", "--hover"), ("selected", "--selected"), ("selected + hover", "--selected-hover")]
CSS = S.CSS + """
body{background:transparent}
.th{padding:8px 10px 10px}.c{width:44px;height:22px}.sf{padding:2px 6px}.sf b{width:92px;font-size:9px;color:var(--text-3)}
.lab{padding:0 6px 2px 98px;font-size:7.5px;color:var(--text-3)}.lab span{width:44px}
.cap{font-size:9px;color:var(--text-2);padding:0 6px 5px}
"""
def block(mode, fam, title, surfaces, sizes=(14, 11), cls="", wrap=""):
    g, vb, _ = FAM[fam]
    h = f'<div class="th {cls}" style="{S.vars_(mode)};background:var(--bar)"><div class="cap">{title}</div>'
    h += '<div class="lab">' + "".join(f"<span>{SHORT[s]}</span>" for s in S.ORDER) + "</div>"
    for label, v in surfaces:
        for size in sizes:
            row = "".join(f'<span class="c">{S.svg(g[s], s, size, vb, "s11" if size == 11 else "")}</span>' for s in S.ORDER)
            h += f'<div class="sf" style="background:var({v})"><b>{label}, {size} px</b>{row}</div>'
    h += "</div>"
    return f'<div style="display:inline-block;vertical-align:top;{wrap}">{h}</div>' if wrap else h
def render(name, html, k, scale=1, width=1500):
    page = HERE / "fig.html"
    page.write_text(f"<!DOCTYPE html><meta charset=utf-8><style>{CSS}</style>{S.FILT}<div id=s style='display:inline-block;font-size:0'>{html}</div>")
    raw = HERE / "fig-raw.png"
    subprocess.run(["node", SHOT, str(page), str(raw), str(width), "600", "#s", str(scale)], cwd=WT, check=True, capture_output=True)
    b = raw.read_bytes(); w, h = struct.unpack(">II", b[16:24])
    z = HERE / "fig-z.html"
    z.write_text(f'<!DOCTYPE html><body style="margin:0"><img id="z" src="data:image/png;base64,{base64.b64encode(b).decode()}" width="{w*k}" height="{h*k}" style="image-rendering:pixelated;display:block">')
    subprocess.run(["node", SHOT, str(z), str(OUT / name), str(w*k + 20), str(h*k + 20), "#z", "1"], cwd=WT, check=True, capture_output=True)
    print(name, w, h, "x", k)
def tried(mode):
    """The drawings that were tried and dropped, beside the ones kept."""
    V = S.V; G = S.G
    rows = [("with subagents", [("kept", G["with_subagents"]), ("cell at the lower right", V["with_subagents/lower"]), ("cell at the right", V["with_subagents/right"]), ("two cells", V["with_subagents/two"]), ("a second ring", V["with_subagents/pair"])], "with_subagents"),
            ("error", [("kept", G["error"]), ("one cut", V["error/slash"]), ("one cut, slid", V["error/slabs"]), ("flat cut", V["error/flat"])], "error"),
            ("plan", [("kept", G["waiting_plan"]), ("play triangle", V["waiting_plan/tri"])], "waiting_plan")]
    h = f'<div class="th" style="{S.vars_(mode)};background:var(--bar)">'
    for name, items, st in rows:
        h += '<div class="lab" style="padding-left:98px">' + "".join(f'<span style="width:88px">{lab}</span>' for lab, _ in items) + "</div>"
        for size in (14, 11):
            h += f'<div class="sf"><b>{name}, {size} px</b>' + "".join(f'<span class="c" style="width:88px">{S.svg(b, st, size, cls="s11" if size == 11 else "")}</span>' for _, b in items) + "</div>"
    return h + "</div>"
def crop(src, name, y, h, k=2):
    """A band of a tree picture (264 px wide), enlarged."""
    b = Path(src).read_bytes()
    z = HERE / "fig-z.html"
    z.write_text(f'<!DOCTYPE html><body style="margin:0"><div id="z" style="width:{264*k}px;height:{h*k}px;overflow:hidden;position:relative"><img src="data:image/webp;base64,{base64.b64encode(b).decode()}" width="{264*k}" style="position:absolute;left:0;top:{-y*k}px;image-rendering:pixelated"></div>')
    subprocess.run(["node", SHOT, str(z), str(OUT / name), "800", "400", "#z", "1"], cwd=WT, check=True, capture_output=True)
    print(name)
IMG = OUT.parent
if len(sys.argv) > 1 and sys.argv[1] == "crops":
    # after the final capture: python3 figs.py crops   (uses img/r/states-*.webp when it exists, else this layer's own key)
    for m in ("dark", "light"):
        fin = IMG / f"r/states-{m}.webp"; src = fin if fin.exists() else IMG / f"r-s/states-{m}.webp"
        crop(IMG / f"today/states-{m}.webp", f"s-time-before-{m}.png", 300, 112)
        crop(src, f"s-time-after-{m}.png", 300, 112)
    sys.exit(0)
for m in ("dark", "light"):
    render(f"s-sizes-{m}.png", block(m, "new", "one display pixel per pixel (an ordinary monitor)", ALL), 4)
    render(f"s-sizes-2x-{m}.png", block(m, "new", "two display pixels per pixel (a Retina screen)", ALL[:2] + ALL[3:4]), 2, scale=2)
    two = [ALL[0], ALL[3]]
    proofs = block(m, "new", "one grey: no colour at all", two, cls="grey") + block(m, "new", "deuteranopia (simulated)", two, wrap="filter:url(#deut)") \
        + "<br>" + block(m, "new", "protanopia (simulated)", two, wrap="filter:url(#prot)") + block(m, "new", "blurred: what a glance keeps", two, wrap="filter:blur(.8px)")
    render(f"s-proofs-{m}.png", proofs, 3)
    fam = "".join(block(m, f, FAM[f][2] + (" · one grey" if c else ""), two, cls=c) + ("<br>" if c else "") for f in ("old", "d", "new") for c in ("", "grey"))
    render(f"s-families-{m}.png", fam, 3)
    render(f"s-tried-{m}.png", tried(m), 3)

#!/usr/bin/env python3
"""Direction D: the agent state glyphs (one round family on a 16 grid) and the mark -> glyphs.json."""
import json, math
from pathlib import Path
HERE = Path(__file__).resolve().parent
C, R, SW = 8, 5.25, 1.5            # centre, ring radius, stroke: the ring's outer edge lands on a whole pixel (r 6)
def pt(r, deg): a = math.radians(deg); return C + r * math.cos(a), C + r * math.sin(a)
def arc(r, a0, a1):
    (x0, y0), (x1, y1) = pt(r, a0), pt(r, a1)
    return f"M{x0:.2f},{y0:.2f}A{r},{r} 0 0 1 {x1:.2f},{y1:.2f}"
HALF = 15.25                        # each of the six segments: 30.5 degrees of arc plus its round caps, 1.2 px between caps
def segs():
    out = ""
    for i in range(6):              # the first one is the mark's lit segment: upper right
        mid = -60 + 60 * i
        out += f'<path class="d-seg" d="{arc(R, mid - HALF, mid + HALF)}" stroke="var(--g-base)" stroke-width="{SW}" stroke-linecap="round"/>'
    return out
RING = f'<circle cx="8" cy="8" r="{R}" stroke="currentColor" stroke-width="{SW}"/>'
DISC = '<circle cx="8" cy="8" r="5.5" fill="var(--g-fill)" stroke="var(--g-edge)" stroke-width="1"/>'
states = {
 # neutral: the ring of the mark at work, the same with a ring inside it, a plain ring, a dash
 "working": segs(),
 "with_subagents": segs() + f'<circle cx="8" cy="8" r="1.75" stroke="var(--g-lit)" stroke-width="{SW}"/>',
 "idle": RING,
 "ended": f'<path d="M5,8H11" stroke="currentColor" stroke-width="{SW}" stroke-linecap="round"/>',
 # amber: stopped until you answer = the full disc (the kind is said in words); your turn = ring and centre dot
 "waiting_permission": DISC, "waiting_plan": DISC, "waiting_answer": DISC,
 "waiting_you": f'<circle cx="8" cy="8" r="{R}" stroke="var(--g-edge)" stroke-width="{SW}"/><circle cx="8" cy="8" r="2.25" fill="var(--g-edge)"/>',
 # red: the disc with a cross cut in it
 "error": DISC + '<path d="M5.9,5.9L10.1,10.1M10.1,5.9L5.9,10.1" stroke="var(--g-ink)" stroke-width="1.6" stroke-linecap="round"/>',
}
def hexpts(cx, cy, r): return [(cx + r * math.sin(math.radians(60 * i)), cy - r * math.cos(math.radians(60 * i))) for i in range(6)]
def anel(g=0.23, sw=12.5, r=35.5, lit=0):
    p = hexpts(48, 48, r); out = ""
    for i in range(6):
        a, b = p[i], p[(i + 1) % 6]
        s = (a[0] + (b[0] - a[0]) * g, a[1] + (b[1] - a[1]) * g); e = (a[0] + (b[0] - a[0]) * (1 - g), a[1] + (b[1] - a[1]) * (1 - g))
        out += f'<path d="M{s[0]:.2f},{s[1]:.2f}L{e[0]:.2f},{e[1]:.2f}" stroke="{"var(--hl,currentColor)" if i == lit else "currentColor"}" stroke-width="{sw}" stroke-linecap="round" fill="none"/>'
    return out
(HERE / "glyphs.json").write_text(json.dumps({"states": states, "mark": anel(), "mark_small": anel(sw=13.5)}, indent=1))
print("glyphs.json", len(states), "states")

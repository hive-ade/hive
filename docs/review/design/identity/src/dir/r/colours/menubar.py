#!/usr/bin/env python3
"""The menu bar icon under the two colour rules: a drawing, not a capture (the tray is native, the mock has none).
The mark is the fixed one (logo/final.py, the small cut); the whole mark takes the colour, as rule 18.5 says today.

  python3 dir/r/colours/menubar.py     writes dir/r/colours/menubar.html (blocks #mb-<a|b>-<d|l>)"""
import sys
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent.parent.parent / "logo"))
import final as F
from anel_figs import MBINK, MBBG, AMB_MB, RED, standins
from make7 import SEVEN
BLUE = {"d": SEVEN["dark"]["--state-working"], "l": SEVEN["light"]["--state-working"]}
ORANGE = {"d": SEVEN["dark"]["--state-you"], "l": SEVEN["light"]["--state-you"]}
CASES = [("idle", "todos ociosos"), ("working", "só trabalhando"), ("you", "um esperando você"), ("permission", "um pedindo permissão"), ("error", "um com erro")]
def colour(rule, case, m):
    """Rule a: the most urgent state's colour (today: idle is the bar's own colour). Rule b: amber or red, else quiet."""
    if case == "error": return RED[m]
    if case == "permission": return AMB_MB[m]
    if case == "you": return ORANGE[m] if rule == "a" else AMB_MB[m]
    if case == "working" and rule == "a": return BLUE[m]
    return MBINK[m]
def mark(col, size):
    b, l = F.anel_small()
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="-3.5 -3.5 103 103" width="{size}" height="{size}">{b.replace("{c}", col)}{l.replace("{c}", col)}</svg>'
CSS = '''body{margin:0;font:12px -apple-system,system-ui;background:#777}svg{display:block;flex:none}
.blk{display:inline-block;padding:10px 12px}.blk.d{background:#161617;color:#c9cacc}.blk.l{background:#f4f4f5;color:#3a3b3d}
.row{display:flex;align-items:center;gap:12px;padding:5px 0}.lab{width:132px;flex:none}
.mbar{display:flex;align-items:center;justify-content:flex-end;gap:14px;padding:0 12px;width:216px;height:24px;border-radius:3px;font:500 13px/1 -apple-system,system-ui}
.mbc{font-variant-numeric:tabular-nums}.zoom{display:flex;align-items:center;justify-content:center;width:64px;height:64px;border-radius:6px}'''
def html():
    h = f'<!doctype html><meta charset="utf-8"><style>{CSS}</style>'
    for rule in "ab":
        for m in "dl":
            a, b, c, d = standins(MBINK[m])
            h += f'<div><div class="blk {m}" id="mb-{rule}-{m}">'
            for case, label in CASES:
                col = colour(rule, case, m)
                h += (f'<div class="row"><span class="lab">{label}</span>'
                      f'<div class="mbar" style="background:{MBBG[m]};color:{MBINK[m]}">{c}{mark(col, 18)}{b}{d}<span class="mbc">21:40</span></div>'
                      f'<div class="zoom" style="background:{MBBG[m]}">{mark(col, 48)}</div></div>')
            h += '</div></div>'
    (HERE / "menubar.html").write_text(h)
    return h
if __name__ == "__main__": html(); print("ok menubar.html")

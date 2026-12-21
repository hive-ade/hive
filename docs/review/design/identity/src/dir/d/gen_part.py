#!/usr/bin/env python3
"""Writes parts/75-dir-d.html and css/dir-d.css. Usage: gen_part.py [wip|ok]"""
import subprocess, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from gp_lib import *
import gp_1, gp_2
status = sys.argv[1] if len(sys.argv) > 1 else "wip"
FONTS = Path("@ROOT@/dl/fonts")
def face(family, rel, w): return subprocess.run([sys.executable, str(SRC / "tools" / "fontface.py"), "url", family, str(FONTS / rel), w], capture_output=True, text=True, check=True).stdout
css = face("Geist Mono", "_fontsource-variable_geist-mono/package/files/geist-mono-latin-wght-normal.woff2", "100 900")
css += f'#d .dz.dk,#d [data-mode="dark"] .dz:not(.lt){{{themevars(D, DT)}}}\n#d .dz.lt,#d [data-mode="light"] .dz:not(.dk){{{themevars(L, LT)}}}\n'
for m, sel in (("dark", '#d .dz.dk{0},#d [data-mode="dark"] .dz:not(.lt){0}'), ("light", '#d .dz.lt{0},#d [data-mode="light"] .dz:not(.dk){0}')):
    o = STEPS[m]
    for key, parts in (("window", (":not(.pane):not(.raised) .tree", " .tbar", " .sbar")), ("pane", (".pane", " .pane-in"))):
        if key in o:
            css += ",".join(sel.format(p) for p in parts) + f'{{--hover:{o[key][0]};--selected:{o[key][1]}}}\n'
css += (HERE / "page.css").read_text()
(SRC / "css" / "dir-d.css").write_text(css)
html = f"<!-- status: {status} -->\n" + "\n".join(f() for f in (gp_1.s1, gp_1.s2, gp_1.s3, gp_1.s4, gp_1.s5, gp_2.s6, gp_2.s7, gp_2.s8, gp_2.s9, gp_2.s10))
(SRC / "parts" / "75-dir-d.html").write_text(html)
print("part", len(html) // 1024, "KB; css", len(css) // 1024, "KB; status", status)

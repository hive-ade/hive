#!/usr/bin/env python3
"""Writes parts/50-dir-a.html and css/dir-a.css."""
import sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gp_lib import *
import gp_1
mods = [gp_1]
for name in ("gp_2", "gp_3"):
    try: mods.append(__import__(name))
    except ModuleNotFoundError: pass
status = sys.argv[1] if len(sys.argv) > 1 else "wip"
parts = []
for m in mods:
    for fn in sorted(k for k in dir(m) if k[0] == "s" and k[1:].isdigit()):
        parts.append(f'<div id="a-{fn}">' + getattr(m, fn)() + "</div>")
order = sorted(range(len(parts)))
open(SRC + "/parts/50-dir-a.html", "w").write(f"<!-- status: {status} -->\n" + "\n".join(parts))
F = "@ROOT@/dl/fonts"
WT = "@WT@"
ff = lambda *a: subprocess.run([sys.executable, SRC + "/tools/fontface.py", "url", *a], capture_output=True, text=True, check=True).stdout
fonts = ff("Atkinson Hyperlegible Mono", F + "/_fontsource-variable_atkinson-hyperlegible-mono/package/files/atkinson-hyperlegible-mono-latin-wght-normal.woff2", "200 800")
fonts += ff("Hive Mono", WT + "/src/assets/fonts/HiveMono-Regular.woff2", "400") + ff("Hive Mono", WT + "/src/assets/fonts/HiveMono-Bold.woff2", "700")
vars_ = (f'#a .spec[data-mode="dark"],#a [data-mode="dark"] .spec:not([data-mode]){{{themevars(D, DT)}}}\n'
         f'#a .spec[data-mode="light"],#a [data-mode="light"] .spec:not([data-mode]){{{themevars(L, LT)}}}\n')
os.makedirs(SRC + "/css", exist_ok=True)
open(SRC + "/css/dir-a.css", "w").write(fonts + vars_ + open(HERE + "/page.css").read())
print("part", sum(len(p) for p in parts) // 1024, "KB;", len(parts), "blocks;", failing())

#!/usr/bin/env python3
"""The recommended direction ("R"), composed from layers so several people can work on it at once.

  make.py <out key> [layer ...]     e.g.  make.py r            (every layer: the final sheet)
                                          make.py r-k1 20-k1   (the base and one layer, for work in progress)

Layers live beside this file, applied in name order:
  theme.base.json + theme.<layer>.json   {"dark": {"vars": {...}}, "light": {...}} merged over the base
  fonts.css, 00-base.css, NN-<layer>.css  concatenated into <out>/style.css
  00-base.js, NN-<layer>.js               each a function body with `scene` and `appearance` in scope; every
                                          layer runs in its own function, so one failing does not stop the rest

The state family is the human's approved one (2026-12-20, 21:34): the redrawn cells in three colours, 10-states.* and
theme.states.json exactly as written. The alternative that was not chosen can still be built for the comparison:
  R_ICONS=cell (default)    the approved cells
  R_ICONS=favo              direction A's ("Favo's") state icons
  R_COLOURS=three (default) neutral, amber and red only: the approved rule
  R_COLOURS=seven           one colour per state: colours/seven.json and seven.css over the theme
"""
import json, os, re, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent
key = sys.argv[1] if len(sys.argv) > 1 else "r"
only = set(sys.argv[2:])
def want(p): return p.stem.startswith("00-") or not only or p.stem in only
out = HERE.parent / key; out.mkdir(exist_ok=True)
theme = json.loads((HERE / "theme.base.json").read_text())
for p in sorted(HERE.glob("theme.*.json")):
    if p.name == "theme.base.json" or (only and p.name.split(".")[1] not in {o.split("-", 1)[-1] for o in only} | only): continue
    for mode, d in json.loads(p.read_text()).items():
        for k, v in d.items():
            if isinstance(v, dict): theme[mode].setdefault(k, {}).update(v)
            else: theme[mode][k] = v
icons, colours = os.environ.get("R_ICONS", "cell"), os.environ.get("R_COLOURS", "three")
assert icons in ("favo", "cell") and colours in ("seven", "three"), (icons, colours)
if colours == "seven":
    for mode, d in json.loads((HERE / "colours" / "seven.json").read_text()).items():
        theme[mode].setdefault("vars", {}).update(d["vars"])
(out / "theme.json").write_text(json.dumps(theme, indent=1))
css = [(HERE / "fonts.css").read_text()] + [f"\n/* ── {p.name} ── */\n" + p.read_text() for p in sorted(HERE.glob("[0-9][0-9]-*.css")) if want(p)]
A = HERE.parent / "a"
if icons == "favo":   # direction A's drawings and their one motion (the lit stretch travelling round "working")
    css.append("\n/* ── direction A's state icons ── */\n" + "\n".join(l for l in (A / "skin.css").read_text().splitlines() if "a-dash" in l or "a-travel" in l) + "\n")
if colours == "seven" and (HERE / "colours" / "seven.css").exists(): css.append("\n/* ── colours/seven.css ── */\n" + (HERE / "colours" / "seven.css").read_text())
(out / "style.css").write_text("".join(css))
js = [f"/* {p.name} */\ntry {{ (function (scene, appearance) {{\n{p.read_text()}\n}})(scene, appearance); }} catch (e) {{ console.error('{p.name}', e); }}\n" for p in sorted(HERE.glob("[0-9][0-9]-*.js")) if want(p)]
if icons == "favo":
    ga = re.search(r"^const G = .*$", (A / "patch.js").read_text(), re.M).group(0)
    js = [re.sub(r"^const G = .*$", lambda m: ga, x, count=1, flags=re.M) if "-states.js */" in x.split("\n", 1)[0] else x for x in js]
# the states layer runs again last, so a state cell another layer inserted (a legend, a menu header) gets drawn too
js += [x for x in js if "-states.js */" in x.split("\n", 1)[0]]
(out / "patch.js").write_text("".join(js))
print("ok", key, icons, colours, [p.name for p in sorted(HERE.glob('[0-9][0-9]-*')) if want(p)])

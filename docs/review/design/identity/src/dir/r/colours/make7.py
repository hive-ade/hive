#!/usr/bin/env python3
"""The state-colour comparison (the human, 2026-12-20): the same R under two colour rules, for both icon families.

  python3 dir/r/colours/make7.py     writes colours/seven.json and colours/seven.css (rule a, read by make.py when
                                     R_COLOURS=seven), then composes four private keys from the same layers:
                                       dir/r7a  Favo's icons, one colour per state      dir/r7b  Favo's icons, amber and red only
                                       dir/r7c  the redrawn cells, one colour per state dir/r7d  the redrawn cells, amber and red only
                                     and prints the contrast of every state colour on R's six surfaces. dir/r is not written.

Rule (a) changes the colour of the agents' state icons and nothing else. The theme's --state-* values become the seven
colours (so tools/contrast.py checks them), and seven.css gives R's own values back to the whole page and the seven
only to a state icon and the state phrase beside it. So the pull request badge, the "changed" dot, the mark of a
command that ended well, an editor's "info" underline and a plugin's icon, which also read a state colour, stay as
in R; diff.mjs proves it on the pictures."""
import json, os, subprocess, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent
R, DIR, TOOLS = HERE.parent, HERE.parent.parent, HERE.parent.parent.parent / "tools"
sys.path.insert(0, str(TOOLS)); import ok
# R's amber (permission, plan, answer), red (error) and grey (ended) stay; the other four are new.
SEVEN = {
 "dark":  {"--state-idle": "#88cf8a", "--state-working": "#79b6f4", "--state-subagents": "#ca91e3", "--state-you": "#f18848"},
 "light": {"--state-idle": "#2e7c35", "--state-working": "#2769b7", "--state-subagents": "#8743a4", "--state-you": "#b44f00"},
}
YOU_FILL = {"dark": "#f18848", "light": "#f58028"}   # the redrawn cell of "waiting for you": light has a bright fill inside the darker edge
NAMES = ("idle", "working", "subagents", "you")
CSS = """/* Rule (a), written by colours/make7.py: the seven colours reach an agent's state icon and its state phrase only. */
body{%s}
.state-icon,.state-label{%s}
.state-icon[data-state="waiting_you"]:not([data-muted]){--r-fill:var(--rc-you-fill);--r-edge:var(--state-you)}
""" % (";".join(f"--state-{n}:var(--rc-r-{n})" for n in NAMES), ";".join(f"--state-{n}:var(--rc-a-{n})" for n in NAMES))
SURF = ("--bar", "--bg", "--panel", "--hover", "--selected", "--selected-hover")
STATES = ("idle", "working", "subagents", "you", "permission", "error", "ended")
def make(key, icons, colours):
    subprocess.run([sys.executable, str(R / "make.py"), key], check=True, env={**os.environ, "R_ICONS": icons, "R_COLOURS": colours})
    return json.loads((DIR / key / "theme.json").read_text())
def over(fg, bg, a):
    f, b = ok.rgb(fg), ok.rgb(bg)
    return "#%02x%02x%02x" % tuple(round(255 * (f[i] * a + b[i] * (1 - a))) for i in range(3))
def main():
    three = make("r7b", "favo", "three"); make("r7d", "cell", "three")
    layer = {}
    for mode in ("dark", "light"):
        v = dict(SEVEN[mode]); v["--rc-you-fill"] = YOU_FILL[mode]
        for n in NAMES: v[f"--rc-a-{n}"], v[f"--rc-r-{n}"] = SEVEN[mode][f"--state-{n}"], three[mode]["vars"][f"--state-{n}"]
        layer[mode] = {"vars": v}
    (HERE / "seven.json").write_text(json.dumps(layer, indent=1) + "\n"); (HERE / "seven.css").write_text(CSS)
    seven = make("r7a", "favo", "seven"); make("r7c", "cell", "seven")
    low = 99
    for rule, theme in (("a", seven), ("b", three)):
        for mode in ("dark", "light"):
            v = theme[mode]["vars"]
            for n in STATES:
                c = v[f"--state-{n}"]; r = min(ok.cr(c, v[s]) for s in SURF); low = min(low, r)
                print(f"rule {rule} {mode:5} {n:10} {c}  lowest {r:.2f}:1" + ("" if r >= 3 else "   BELOW 3:1"))
            # Favo's two translucent parts, for the record: the unlit track of "working" and the fill of "ended"
            t = min(ok.cr(over(v["--state-working"], v[s], .36), v[s]) for s in SURF)
            e = min(ok.cr(over(v["--state-ended"], v[s], .55), v[s]) for s in SURF)
            print(f"rule {rule} {mode:5} Favo: unlit track of working (.36) {t:.2f}:1, fill of ended (.55) {e:.2f}:1 (their full-colour strokes are the lines above)")
    print(f"ok r7a r7b r7c r7d; lowest state colour {low:.2f}:1")
if __name__ == "__main__": main()

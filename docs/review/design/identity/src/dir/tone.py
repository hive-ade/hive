#!/usr/bin/env python3
"""Direction A in other tonalities: the same theme pair with only its NEUTRALS re-tinted (surfaces, borders,
text inks, selections); accents, states, git, syntax and the bright terminal colours are untouched.
Writes dir/a-<key>/theme.json and copies A's style.css and patch.js beside it."""
import json, re, shutil, subprocess, sys
from pathlib import Path
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "tools"))
import ok

# per tonality: what happens to a green-tinted neutral (hue 115..175) and to a cream one (hue 75..115)
def _same(L, C, H, mode): return (L, C, H)
TONES = {
 "mata":     dict(green=_same, cream=_same),          # the first proposal, re-shot with the same style sheet as the others
 "musgo":    dict(green=lambda L, C, H, mode: (L, C * 0.35, H),  cream=_same),
 "propolis": dict(green=lambda L, C, H, mode: (L, C * 0.80, 62), cream=lambda L, C, H, mode: (L, C, 88)),
 "tinta":    dict(green=lambda L, C, H, mode: (L, C * 0.20, 85), cream=lambda L, C, H, mode: (L, C * 0.45, 90)),
 # the ink again with the dark surfaces one step lighter (the dark theme only), to test "is it the darkness?"
 "tinta-clara": dict(green=lambda L, C, H, mode: (L + (0.045 if mode == "dark" and L < 0.5 else 0), C * 0.20, 85),
                     cream=lambda L, C, H, mode: (L + (0.025 if mode == "dark" and 0.6 < L < 0.8 else 0), C * 0.45, 90)),
}
SKIP = re.compile(r"honey|close-hover|shadow")   # the honey family and pure blacks stay as they are
HEX = re.compile(r"^#([0-9a-fA-F]{6})([0-9a-fA-F]{2})?$")

def retint(value, tone, mode):
    m = HEX.match(value)
    if not m: return value
    L, C, H = ok.tolch("#" + m.group(1))
    if C >= 0.045 or C < 0.002: return value            # a colour with a job, or a pure grey
    kind = "green" if 115 <= H <= 175 else "cream" if 75 <= H < 115 else None
    if kind is None: return value
    L2, C2, H2 = TONES[tone][kind](L, C, H, mode)
    return ok.oklch(L2, C2, H2)[0] + (m.group(2) or "")

def build(tone):
    src = json.loads((HERE / "a" / "theme.json").read_text())
    out = {"name": f"Direction A · {tone}"}
    for mode in ("dark", "light"):
        out[mode] = {**{k: v for k, v in src[mode].items() if k not in ("vars", "terminal")},
                     "vars": {k: (v if SKIP.search(k) else retint(v, tone, mode)) for k, v in src[mode]["vars"].items()},
                     "terminal": {k: retint(v, tone, mode) for k, v in src[mode]["terminal"].items()}}
    d = HERE / f"a-{tone}"; d.mkdir(exist_ok=True)
    (d / "theme.json").write_text(json.dumps(out, indent=1))
    for f in ("style.css", "patch.js"): shutil.copyfile(HERE / "a" / f, d / f)
    r = subprocess.run([sys.executable, str(HERE.parent / "tools" / "contrast.py"), str(d / "theme.json")], capture_output=True, text=True)
    lines = [l for l in r.stdout.splitlines() if l.strip()]
    v = out["dark"]["vars"]; w = out["light"]["vars"]
    print(f"{tone:9s} dark bg {v['--bg']} panel {v['--panel']} bar {v['--bar']} text {v['--text']} | light bg {w['--bg']} text {w['--text']} | contrast: {lines[-1] if lines else 'no output'}")
    return lines

if __name__ == "__main__":
    for t in ([a for a in sys.argv[1:] if a != "-v"] or TONES):
        lines = build(t)
        if "-v" in sys.argv: print("\n".join(lines))

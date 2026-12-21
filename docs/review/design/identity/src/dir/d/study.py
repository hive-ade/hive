"""Reads the reference style sheets (untrusted data, only parsed as text) and prints the values that say how
each product builds its look: radii, shadows, easings and durations, type sizes and tracking, border colours."""
import re, sys, collections
from pathlib import Path
D = Path("@ROOT@/dl/refs/css")
who = sys.argv[1]
txt = "\n".join(p.read_text(errors="replace") for p in sorted(D.glob(who + "-*.css")))
def top(pattern, n=14, flags=0):
    c = collections.Counter(m.group(1).strip() for m in re.finditer(pattern, txt, flags))
    return ", ".join(f"{k} ×{v}" for k, v in c.most_common(n))
print("== custom props (radius/shadow/ease/duration/border/font)")
seen = set()
for m in re.finditer(r"(--[a-zA-Z0-9-]*(?:radius|shadow|ease|easing|duration|speed|border|font-size|font-weight|letter|tracking|line-height|bg|background|surface|text-|color-fg|color-bg|accent|focus)[a-zA-Z0-9-]*)\s*:\s*([^;}{]{1,140})", txt):
    k, v = m.group(1), m.group(2).strip()
    if k in seen: continue
    seen.add(k)
    if len(seen) > 150: break
    print(f"  {k}: {v}")
print("== border-radius:", top(r"border-radius\s*:\s*([^;}]{1,40})"))
print("== box-shadow:", top(r"box-shadow\s*:\s*([^;}]{1,160})", 8))
print("== transition:", top(r"transition(?:-duration|-timing-function)?\s*:\s*([^;}]{1,90})", 12))
print("== cubic-bezier:", top(r"(cubic-bezier\([^)]*\))", 8))
print("== font-size:", top(r"font-size\s*:\s*([^;}]{1,30})", 14))
print("== letter-spacing:", top(r"letter-spacing\s*:\s*([^;}]{1,30})", 10))
print("== font-weight:", top(r"font-weight\s*:\s*([^;}]{1,20})", 10))
print("== font-family:", top(r"font-family\s*:\s*([^;}]{1,80})", 6))
print("== backdrop-filter:", top(r"backdrop-filter\s*:\s*([^;}]{1,60})", 6))
print("== outline:", top(r"outline\s*:\s*([^;}]{1,70})", 6))

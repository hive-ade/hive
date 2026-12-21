#!/usr/bin/env python3
"""OKLCH -> sRGB hex, and contrast against surfaces.
  python3 ok.py L C H [L C H ...]                 -> hex of each
  python3 ok.py --on '#141a16,#1b211d' L C H ...   -> hex and its contrast on each surface
  python3 ok.py --hex '#f0b43c' ...                -> the OKLCH of a hex
  python3 ok.py --fit 4.5 '#141a16,#232a25' C H    -> the darkest/lightest L (both ends) reaching the ratio on every surface"""
import math, sys
def lin(c): return c/12.92 if c <= 0.04045 else ((c+0.055)/1.055)**2.4
def gam(x): return 12.92*x if x <= 0.0031308 else 1.055*x**(1/2.4) - 0.055
def oklch(L, C, H):
    a, b = C*math.cos(math.radians(H)), C*math.sin(math.radians(H))
    l = (L + 0.3963377774*a + 0.2158037573*b)**3; m = (L - 0.1055613458*a - 0.0638541728*b)**3; s = (L - 0.0894841775*a - 1.2914855480*b)**3
    r = 4.0767416621*l - 3.3077115913*m + 0.2309699292*s; g = -1.2684380046*l + 2.6097574011*m - 0.3413193965*s; bb = -0.0041960863*l - 0.7034186147*m + 1.7076147010*s
    clip = any(x < -0.0005 or x > 1.0005 for x in (r, g, bb))
    return "#%02x%02x%02x" % tuple(round(255*max(0, min(1, gam(max(0, x))))) for x in (r, g, bb)), clip
def rgb(h): h = h.lstrip("#"); return [int(h[i:i+2], 16)/255 for i in (0, 2, 4)]
def lum(h): r, g, b = (lin(x) for x in rgb(h)); return 0.2126*r + 0.7152*g + 0.0722*b
def cr(a, b): la, lb = lum(a), lum(b); return (max(la, lb)+0.05)/(min(la, lb)+0.05)
def tolch(h):
    r, g, b = (lin(x) for x in rgb(h))
    l = (0.4122214708*r + 0.5363325363*g + 0.0514459929*b)**(1/3); m = (0.2119034982*r + 0.6806995451*g + 0.1073969566*b)**(1/3); s = (0.0883024619*r + 0.2817188376*g + 0.6299787005*b)**(1/3)
    L = 0.2104542553*l + 0.7936177850*m - 0.0040720468*s; a = 1.9779984951*l - 2.4285922050*m + 0.4505937099*s; bb = 0.0259040371*l + 0.7827717662*m - 0.8086757660*s
    return L, math.hypot(a, bb), math.degrees(math.atan2(bb, a)) % 360
if __name__ == "__main__":
    a = sys.argv[1:]
    if a and a[0] == "--hex":
        for h in a[1:]: print(h, "L=%.3f C=%.3f H=%.1f" % tolch(h))
    elif a and a[0] == "--fit":
        ratio = float(a[1]); surf = a[2].split(","); C, H = float(a[3]), float(a[4])
        ok = [L/1000 for L in range(0, 1001, 5) if all(cr(oklch(L/1000, C, H)[0], s) >= ratio for s in surf)]
        lo = [L for L in ok if L < 0.5]; hi = [L for L in ok if L >= 0.5]
        if lo: print("dark end: L <= %.3f -> %s" % (max(lo), oklch(max(lo), C, H)[0]))
        if hi: print("light end: L >= %.3f -> %s" % (min(hi), oklch(min(hi), C, H)[0]))
    else:
        surf = []
        if a and a[0] == "--on": surf = a[1].split(","); a = a[2:]
        for i in range(0, len(a) - 2, 3):
            L, C, H = float(a[i]), float(a[i+1]), float(a[i+2]); h, clip = oklch(L, C, H)
            print(h, "(%.3f %.3f %.0f)%s" % (L, C, H, " out of gamut, clipped" if clip else ""), " ".join("%s=%.2f" % (s, cr(h, s)) for s in surf))

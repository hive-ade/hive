import sys, random, itertools, math
sys.path.insert(0, "@ROOT@/identity-src/tools")
from ok import oklch, cr
import contrast as K
random.seed(7)
def run(surfs, ended, light_text, wins, n=40000):
    names = list(wins)
    def ok(h): return all(cr(h, s) >= 4.55 for s in surfs)
    def score(cols):
        allc = cols + [ended]; worst = 1e9
        for kind in ("normal", "protanopia", "deuteranopia", "tritanopia"):
            for a, b in itertools.combinations(allc, 2):
                d = K.de(a, b, kind) * (0.6 if kind == "normal" else 1.0)
                worst = min(worst, d)
        return worst
    best = None
    for it in range(n):
        cols = []; spec = []
        for k in names:
            (l0, l1), (c0, c1), (h0, h1) = wins[k]
            for _ in range(30):
                Lv, Cv, Hv = random.uniform(l0, l1), random.uniform(c0, c1), random.uniform(h0, h1)
                h, clip = oklch(Lv, Cv, Hv)
                if not clip and ok(h): break
            else: h = None
            if h is None: break
            cols.append(h); spec.append((round(Lv, 3), round(Cv, 3), round(Hv)))
        else:
            s = score(cols)
            if best is None or s > best[0]: best = (s, cols, spec)
    return best
mode = sys.argv[1]
if mode == "dark":
    surfs = ["#0f1012", "#15171a", "#1b1d21", "#1e2024", "#272a2f"]; ended = "#8f9399"
    wins = {"permission": ((.80, .90), (.13, .17), (80, 95)), "you": ((.68, .80), (.14, .18), (40, 62)), "error": ((.66, .74), (.17, .22), (5, 28)),
            "working": ((.70, .86), (.09, .15), (225, 255)), "subagents": ((.62, .76), (.13, .19), (295, 325)), "idle": ((.66, .88), (.09, .15), (140, 172))}
else:
    surfs = ["#fdfdfc", "#f5f5f3", "#ececea", "#eeeeeb", "#e3e3e0"]; ended = "#62656a"
    wins = {"permission": ((.40, .56), (.09, .13), (70, 92)), "you": ((.36, .56), (.12, .17), (35, 58)), "error": ((.34, .52), (.15, .21), (8, 30)),
            "working": ((.34, .54), (.12, .20), (240, 265)), "subagents": ((.30, .52), (.14, .22), (295, 325)), "idle": ((.34, .54), (.09, .14), (140, 170))}
s, cols, spec = run(surfs, ended, mode == "dark", wins)
print(mode, "min dE %.1f" % s)
for k, h, sp in zip(wins, cols, spec): print(f"  {k:11s} {h}  c{sp}")

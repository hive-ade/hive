#!/usr/bin/env python3
"""zoom.py <png> <out.html> <factor> [x y w h]: a page that shows (a crop of) a 1x picture enlarged with hard pixels."""
import sys, base64
png, out, k = sys.argv[1], sys.argv[2], int(sys.argv[3])
x, y, w, h = (int(v) for v in sys.argv[4:8]) if len(sys.argv) > 7 else (0, 0, 0, 0)
b = base64.b64encode(open(png, "rb").read()).decode()
open(out, "w").write(f'''<!DOCTYPE html><body style="margin:0;background:#888"><div id="z" style="width:{w*k}px;height:{h*k}px;overflow:hidden;position:relative">
<img src="data:image/png;base64,{b}" style="image-rendering:pixelated;position:absolute;left:{-x*k}px;top:{-y*k}px" onload="this.width=this.naturalWidth*{k}"></div>''')

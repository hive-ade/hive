#!/usr/bin/env python3
"""@font-face rules with the font embedded (base64), for a prototype style sheet injected in the app,
or with a relative url for the page (identity/fonts/).
  python3 fontface.py data "Family Name" <file.woff2> "100 900" [normal|italic]   -> rule with a data: URL
  python3 fontface.py url  "Family Name" <file.woff2> "100 900" [normal|italic]   -> copies the file into identity/fonts/ and prints a rule with url(fonts/<name>)"""
import base64, shutil, sys
from pathlib import Path
mode, family, src, weight = sys.argv[1:5]
style = sys.argv[5] if len(sys.argv) > 5 else "normal"
p = Path(src)
if mode == "data":
    u = "data:font/woff2;base64," + base64.b64encode(p.read_bytes()).decode()
else:
    dst = Path("@ROOT@/identity/fonts") / p.name
    dst.parent.mkdir(parents=True, exist_ok=True); shutil.copyfile(p, dst); u = "fonts/" + p.name
print(f'@font-face{{font-family:"{family}";src:url("{u}") format("woff2");font-weight:{weight};font-style:{style};font-display:block}}')

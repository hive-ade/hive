#!/usr/bin/env python3
"""Builds direction B's style.css (the font embedded + app.css) and patch.js (state icons, the row of states, the tab's state line, the mark)."""
import base64, json, sys
from pathlib import Path
D = Path(__file__).parent
sys.path.insert(0, str(D))
import lamps as L
F = Path("@ROOT@/dl/fonts")
def face(family, path, weight, stretch):
    u = "data:font/woff2;base64," + base64.b64encode(Path(path).read_bytes()).decode()
    return f'@font-face{{font-family:"{family}";src:url("{u}") format("woff2");font-weight:{weight};font-stretch:{stretch};font-style:normal;font-display:block}}'
fonts = [face("Instrument Sans", F / "_fontsource-variable_instrument-sans/package/files/instrument-sans-latin-wdth-normal.woff2", "400 700", "90%")]
(D / "style.css").write_text("\n".join(fonts) + "\n" + (D / "app.css").read_text())
need = ["waiting_permission", "waiting_plan", "waiting_answer", "waiting_you", "error"]
js = "const LAMPS=" + json.dumps(L.LAMPS) + ";\nconst MARK=" + json.dumps(L.anel_small()) + ";\nconst NEED=" + json.dumps(need) + ";\n" + (D / "patch.src.js").read_text()
(D / "patch.js").write_text(js)
print("style.css", (D / "style.css").stat().st_size, "patch.js", len(js))

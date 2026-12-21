#!/usr/bin/env python3
"""fonts.json -> faces.css (@font-face rules with the fonts embedded) and faces.json (id -> css family and extra css)."""
import base64, json
from pathlib import Path
HERE = Path(__file__).resolve().parent
ROOTS = {"NM": "@WT@/node_modules",
         "WT": "@WT@",
         "DL": "@ROOT@/dl/fonts"}
spec = json.loads((HERE / "fonts.json").read_text()); css = []; out = {}
for kind in ("sans", "mono"):
    for f in spec[kind]:
        for weight, path in f["files"]:
            root, rest = path.split("/", 1); p = Path(ROOTS[root]) / rest
            assert p.exists(), p
            b = base64.b64encode(p.read_bytes()).decode()
            st = f';font-stretch:{f["stretch"]}' if f.get("stretch") else ""
            css.append(f'@font-face{{font-family:"{f["family"]}";src:url("data:font/woff2;base64,{b}") format("woff2");font-weight:{weight}{st};font-style:normal;font-display:block}}')
        out[f["id"]] = {"kind": kind, "name": f["name"], "family": f["family"], "css": f.get("css", ""), "note": f.get("note", "")}
(HERE / "faces.css").write_text("\n".join(css)); (HERE / "faces.json").write_text(json.dumps(out, indent=1))
print(len(css), "rules", (HERE / "faces.css").stat().st_size // 1024, "KB")

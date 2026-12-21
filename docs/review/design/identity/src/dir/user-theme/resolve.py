#!/usr/bin/env python3
"""A user theme file in the app's format (docs/spike/themes.md, crates/hive/src/theme/keys.rs) resolved the way the
service does it, for the pictures only: the file's keys over the built-in of its appearance, through the same table of
keys.  resolve.py <file.json>  -> theme.json beside it, in the capture spec's form {"dark"|"light": {"vars", "terminal"}}.
Only what the pictures need: colours, px sizes, font families, the terminal's colours and its two linked keys."""
import json, re, sys
from pathlib import Path
WT = Path("@WT@")
keys = (WT / "crates/hive/src/theme/keys.rs").read_text()
table = {}
for path, var in re.findall(r'(?:color|px)\(\s*"([a-z0-9.-]+)",\s*"(--[a-z0-9-]+)"', keys): table[path] = ("var", var)
for path, var in re.findall(r'key\(\s*"([a-z0-9.-]+)",\s*Kind::Family,\s*Out::Var\("(--[a-z0-9-]+)"\)', keys, re.S): table[path] = ("var", var)
for path, field in re.findall(r'(?:term|linked)\(\s*"(terminal\.[a-z0-9-]+)",\s*(?:Kind::\w+,\s*)?&\["(\w+)"', keys, re.S): table[path] = ("term", field)
src = Path(sys.argv[1]); file = json.loads(src.read_text()); mode = file["appearance"]
def flat(d, pre=""):
    for k, v in d.items():
        if isinstance(v, dict): yield from flat(v, pre + k + ".")
        else: yield pre + k, v
vars_, term, unknown = {}, {}, []
for path, v in flat({k: v for k, v in file.items() if k not in ("name", "appearance", "extends")}):
    kind, out = table.get(path, (None, None))
    if kind == "var": vars_[out] = f"{v}px" if isinstance(v, (int, float)) else v
    elif kind == "term": term[out] = v
    else: unknown.append(path)
# the two linked keys: unset, the terminal's background and foreground follow the interface's
if "colors.bg" in dict(flat(file)): term.setdefault("background", file["colors"]["bg"]); term.setdefault("cursorAccent", file["colors"]["bg"])
if "text" in file.get("colors", {}): term.setdefault("foreground", file["colors"]["text"])
out = {mode: {"vars": vars_, "terminal": term}}
(src.parent / "theme.json").write_text(json.dumps(out, indent=1))
print(len(vars_), "vars,", len(term), "terminal colours; keys not in the table:", unknown)

#!/usr/bin/env python3
"""How much of a Hive built-in theme is, value for value, Zed's One theme.

  zedmatch.py <hive theme.json> <zed one.json> [dark|light] [--list] [--json <out>]

<hive theme.json>  crates/hive/themes/one-dark.json or one-light.json of this repository.
<zed one.json>     Zed's own theme file, assets/themes/one/one.json of github.com/zed-industries/zed.
                   It is Zed's, so it is not kept here: fetch it and pass its path.
[dark|light]       which of Zed's two themes to compare with (default: the Hive file's "appearance").

A Hive value "matches" when the same colour appears anywhere in that Zed theme (Zed writes #rrggbbaa; an
opaque "ff" is dropped before comparing, a translucent value must match with its alpha).  A match says the
value is Zed's, not that it has the same job there.

Two counts are printed, because the page once used the second and a reviewer the first:
  file    every colour value of the theme file: interface, agent states, git, diff, the colour-blind
          diff set, syntax, presence and the terminal's colours.
  ui      only the values that become the interface's CSS colour variables (no terminal, no colour-blind
          set) and are opaque: what the app's chrome is painted with.

--list prints every value with the Zed keys that hold it; --json writes the same as data, with the few
values of Zed's theme that the page's redraw of Zed's window is painted with (the page's generator,
gen_diag.py, reads that file, so the page can be rebuilt without Zed's file).
"""
import json
import re
import sys

HEX = re.compile(r"^#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?$")
GROUPS = ["colors", "states", "git", "diff", "colorblind", "syntax", "presence", "terminal"]
UI_GROUPS = ["colors", "states", "git", "diff", "syntax", "presence"]


# what gen_diag.py paints its redraw of Zed's window with
REDRAW = """background title_bar.background status_bar.background tab_bar.background tab.active_background
tab.inactive_background panel.background border border.variant border.focused element.hover element.selected
element.background text text.muted text.placeholder text.accent text.disabled icon icon.muted icon.accent
editor.background editor.foreground editor.line_number editor.active_line_number editor.active_line.background
toolbar.background terminal.background terminal.foreground terminal.ansi.green terminal.ansi.red
terminal.ansi.blue terminal.ansi.magenta modified created deleted""".split()
SYNTAX = "keyword string function property type comment variable punctuation number operator constant".split()


def flat(node, path=""):
    """Every colour value below `node`, as (dotted key, lower-case value)."""
    if isinstance(node, dict):
        for key, value in node.items():
            yield from flat(value, f"{path}.{key}" if path else key)
    elif isinstance(node, list):
        for i, value in enumerate(node):
            yield from flat(value, f"{path}[{i}]")
    elif isinstance(node, str) and HEX.match(node):
        yield path, node.lower()


def opaque(value):
    return value[:7] if len(value) == 9 and value.endswith("ff") else value


def compare(hive, zed, mode):
    """Rows of (group, key, value, [zed keys with that value]) for every colour value of the Hive theme."""
    themes = [t for t in zed["themes"] if t.get("appearance") == mode]
    if not themes:
        sys.exit(f"no {mode} theme in the Zed file")
    where = {}
    for key, value in flat(themes[0]["style"]):
        where.setdefault(opaque(value), []).append(key)
    rows = []
    for group in GROUPS:
        for key, value in flat(hive.get(group, {})):
            rows.append((group, key, value, where.get(opaque(value), [])))
    style = themes[0]["style"]
    paint = {k: style.get(k) for k in REDRAW}
    paint.update({f"syntax.{k}": style["syntax"][k]["color"] for k in SYNTAX})
    return rows, themes[0]["name"], paint


def counts(rows):
    by = {g: [0, 0] for g in GROUPS}
    for group, _key, _value, keys in rows:
        by[group][0] += 1
        by[group][1] += bool(keys)
    ui = [(v, k) for g, _key, v, k in rows if g in UI_GROUPS and len(v) == 7]
    return {
        "file": [sum(n for n, _ in by.values()), sum(h for _, h in by.values())],
        "ui": [len(ui), sum(bool(k) for _, k in ui)],
        "groups": by,
    }


def main(argv):
    args = [a for a in argv if not a.startswith("--")]
    out = argv[argv.index("--json") + 1] if "--json" in argv else None
    if out in args:
        args.remove(out)
    if len(args) < 2:
        sys.exit(__doc__)
    hive = json.load(open(args[0]))
    zed = json.load(open(args[1]))
    mode = args[2] if len(args) > 2 else hive.get("appearance", "dark")
    rows, zed_name, paint = compare(hive, zed, mode)
    c = counts(rows)
    print(f"{hive.get('name', args[0])} against Zed's {zed_name}")
    print(f"  file  {c['file'][1]} of {c['file'][0]} colour values are exactly a value of Zed's theme")
    print(f"  ui    {c['ui'][1]} of {c['ui'][0]} opaque interface colour variables are")
    for group in GROUPS:
        n, h = c["groups"][group]
        print(f"        {group:<11}{h:>3} of {n}")
    if "--list" in argv:
        for group, key, value, keys in rows:
            print(f"  {group + '.' + key:<32}{value:<11}{', '.join(keys[:4]) or '-'}{' …' if len(keys) > 4 else ''}")
    if out:
        data = {}
        try:
            data = json.load(open(out))
        except (OSError, ValueError):
            pass
        data[mode] = {
            "hive": hive.get("name"),
            "zed": zed_name,
            "counts": c,
            "paint": paint,
            "rows": [{"group": g, "key": k, "value": v, "zed": z} for g, k, v, z in rows],
        }
        json.dump(data, open(out, "w"), indent=1)
        print(f"  wrote {out} ({mode})")


if __name__ == "__main__":
    main(sys.argv[1:])

#!/usr/bin/env python3
"""Builds motion/index.html (the 33.23 page) from page/index.src.html.

Inlines the page style of 33.2 (`../../identity/src/base.css` and `base.js`: the same paper, type and
switches), this page's specimens (`page/specimen.css`, `page/specimen.js`), the two looks' colours
(today: the mock's One Dark / One Light, `src/transport/mockThemes.json`; proposed: 33.2's R pair,
`r-look.json`, taken from the R sheet's `theme.json` that `identity/src/dir/r/make.py r` writes) and the
icons (`today-icons.json`, written by `e2e/motion-icons.inv.ts`; `cells.json`, the approved cells of
`identity/src/dir/r/10-states.js`). Run from anywhere: python3 build.py
"""
import json
import time
from pathlib import Path

SRC = Path(__file__).resolve().parent
OUT = SRC.parent / "index.html"
REPO = SRC.parents[4]
ID = SRC.parents[1] / "identity" / "src"

TODAY_KEYS = {
    "--bg": "--bg", "--panel": "--panel", "--frame": "--panel", "--text": "--text", "--text-2": "--text-2",
    "--text-3": "--text-3", "--border": "--border", "--hover": "--hover", "--selected": "--selected",
    "--accent": "--accent", "--working": "--state-working", "--subagents": "--state-subagents",
    "--idle": "--state-idle", "--ended": "--state-ended", "--permission": "--state-permission",
    "--you": "--state-you", "--error": "--state-error",
}
R_KEYS = {
    "--bg": "--bg", "--panel": "--panel", "--frame": "--bar", "--text": "--text", "--text-2": "--text-2",
    "--text-3": "--text-3", "--border": "--border", "--border-subtle": "--border-subtle", "--hover": "--hover",
    "--selected": "--selected", "--working": "--state-working", "--subagents": "--state-subagents",
    "--idle": "--state-idle", "--ended": "--state-ended", "--permission": "--state-permission",
    "--you": "--state-you", "--error": "--state-error", "--amber": "--amber", "--amber-edge": "--amber-edge",
    "--amber-ink": "--amber-ink", "--on-you": "--amber-ink",
}


def looks():
    mock = json.loads((REPO / "src/transport/mockThemes.json").read_text())
    r = json.loads((SRC / "r-look.json").read_text())
    out = []
    for page, today in (("dark", mock["dark"]["one-dark"]["vars"]), ("light", mock["light"]["one-light"]["vars"])):
        t = ";".join(f"{k}:{today[v]}" for k, v in TODAY_KEYS.items())
        out.append(f'html[data-page="{page}"] .win[data-look="today"]{{{t};--on-you:{today["--bg"]}}}')
        rr = ";".join(f"{k}:{r[page][v]}" for k, v in R_KEYS.items())
        out.append(f'html[data-page="{page}"] .win[data-look="r"]{{{rr}}}')
    return "\n".join(out)


AGENTS = [("a", "fix-login", "42s"), ("b", "feat-checkout", "3m"), ("c", "api", "1m"), ("d", "refactor-auth", "11m")]


def states_pane(look, label):
    """The tree, two agent tabs and the bell, in one look."""
    rows = "".join(
        f'<div class="row" data-agent="{a}"><span class="ic"></span><span class="t">{name}</span>'
        f'<span class="sl"></span><span class="tm">{tm}</span></div>'
        for a, name, tm in AGENTS
    )
    tabs = ('<span class="tab on" data-agent="a"><span class="ic"></span>fix-login</span>'
            '<span class="tab" data-agent="c"><span class="ic"></span>api</span><span class="tab">zsh</span>')
    return (f'<div class="pane"><p class="lbl">{label}</p><div class="win" data-look="{look}">'
            '<div class="w-title"><span>Hive</span><span class="bell">{{BELL}}<span class="count" hidden>0</span></span></div>'
            f'<div class="w-body"><div class="w-tree">{rows}</div><div class="w-main"><div class="w-tabs">{tabs}</div>'
            '<div class="w-pane">$ bun test src/auth</div></div></div></div></div>')


def open_pane(alt):
    """Tabs, a menu, the side panel and the tree, in the proposed look; `alt` fades what opens."""
    return (f'<div class="win ostage{" alt" if alt else ""}" data-look="r">'
            '<div class="otree"><div class="n" aria-expanded="true">shop</div><div class="kids"><div>main</div><div>fix-login</div></div>'
            '<div class="n" aria-expanded="false">api</div><div class="kids" hidden><div>main</div><div>refactor-auth</div></div></div>'
            '<div class="omain"><div class="otabs"><span class="tab on" draggable="true">fix-login <span class="tx">×</span></span>'
            '<span class="tab" draggable="true">zsh <span class="tx">×</span></span><span class="tab" draggable="true">README.md <span class="tx">×</span></span>'
            '<button class="add" type="button" aria-label="New tab">+</button></div>'
            '<div class="opane"><button class="wbtn" type="button" data-o="menu">Menu ▾</button> <button class="wbtn" type="button" data-o="side">Panel</button>'
            '<div class="omenu" hidden><div>New terminal</div><div>Split right</div><div>Copy path</div><div>Close tab</div></div></div></div>'
            '<div class="oside" hidden><b>Files</b>src/<br>README.md<br>package.json</div></div>')


def main():
    icons = {
        "today": json.loads((SRC / "today-icons.json").read_text()),
        "r": json.loads((SRC / "cells.json").read_text()),
    }
    html = (SRC / "page/index.src.html").read_text()
    parts = {
        "{{BASE_CSS}}": (ID / "base.css").read_text(),
        "{{SPEC_CSS}}": (SRC / "page/specimen.css").read_text() + "\n" + looks(),
        "{{BASE_JS}}": (ID / "base.js").read_text(),
        "{{JS}}": (SRC / "page/specimen.js").read_text(),
        "{{ICONS}}": json.dumps(icons, separators=(",", ":")).replace("</", "<\\/"),
        "{{BELL}}": icons["today"]["bell"],
        "{{BUILT}}": time.strftime("%d/%m/%Y, %H:%M"),
    }
    html = html.replace("TEMPLATE_STATES", states_pane("today", "<b>Hoje</b> One Dark / One Light") + states_pane("r", "<b>Proposto</b> Hive Dark / Hive Light"))
    html = html.replace("TEMPLATE_OPEN_R", open_pane(False)).replace("TEMPLATE_OPEN_ALT", open_pane(True))
    for k, v in parts.items():
        if k not in html:
            raise SystemExit(f"placeholder {k} missing")
        html = html.replace(k, v)
    OUT.write_text(html)
    print(f"wrote {OUT} ({len(html) // 1024} KB)")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""The size of the code the app loads at start, against a limit (TODO 38.26).

    bun run build && scripts/start_size.py [<dist>]

Start is what `index.html` names (its scripts, `modulepreload`s and stylesheets) and every module
these import with an `import … from`, however deep. A part loaded later (`src/parts.ts`) is not
there, so one imported by the first screen again shows here as the size going up. Nor is anything
else loaded with `import()`, even when the first screen itself asks for it: the files' icons
(`@react-symbols/icons/utils`, 647 kB, once the Files view shows a tree) are not counted.

The limit is the size it had, with some room: raise it only for code the first screen shows; for
anything else see `src/parts.ts`. The first paint grows with it: `docs/review/performance.md` §8.

Bytes as the app has them on disk: it reads them from itself, so nothing is compressed on the way.
"""

from __future__ import annotations

import posixpath
import re
import sys
from html.parser import HTMLParser
from pathlib import Path

LIMIT_KB = 2100

# `import"./a.js"`, `import{b as c}from"./a.js"` and `export … from"./a.js"`; not `import("./a.js")`.
IMPORT = re.compile(r"""\b(?:from|import)\s*(["'`])(\.{1,2}/[^"'`]+\.js)\1""")


class Start(HTMLParser):
    """The files `index.html` loads, and how many of them are its own scripts."""

    def __init__(self) -> None:
        super().__init__()
        self.files: list[str] = []
        self.scripts = 0

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        a = dict(attrs)
        if tag == "script" and a.get("src"):
            self.scripts += 1
            self.files.append(a["src"] or "")
        elif tag == "link" and a.get("rel") in ("modulepreload", "stylesheet") and a.get("href"):
            self.files.append(a["href"] or "")


def measure(dist: Path) -> list[tuple[str, int]]:
    """Each file loaded at start and its bytes, the largest first."""
    start = Start()
    start.feed((dist / "index.html").read_text(encoding="utf-8"))
    if not start.scripts:
        raise ValueError(f"{dist}/index.html loads no script")
    left = [name.lstrip("/") for name in start.files]
    found: dict[str, int] = {}
    while left:
        name = left.pop()
        if name in found:
            continue
        content = (dist / name).read_bytes()
        found[name] = len(content)
        if name.endswith(".js"):
            here = posixpath.dirname(name)
            imports = IMPORT.findall(content.decode("utf-8"))
            left += [posixpath.normpath(posixpath.join(here, path)) for _, path in imports]
    sizes = [(f"/{name}", size) for name, size in found.items()]
    return sorted(sizes, key=lambda each: -each[1])


def main(args: list[str], limit_kb: int = LIMIT_KB) -> int:
    if len(args) > 1:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        sizes = measure(Path(args[0] if args else "dist"))
    except (OSError, ValueError) as error:
        print(f"start size: {error} (is it built? `bun run build`)", file=sys.stderr)
        return 1
    for name, size in sizes:
        print(f"{size / 1000:9.1f} kB  {name}")
    total = sum(size for _, size in sizes)
    print(f"{total / 1000:9.1f} kB  at start, of {limit_kb} kB")
    if total > limit_kb * 1000:
        print(
            "start size: over the limit. What the first screen does not show belongs in a part of "
            "src/parts.ts, loaded after the first paint.",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

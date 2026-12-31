#!/usr/bin/env python3
"""Checks the window of a mounted .dmg against bundle.macOS.dmg of Tauri's configuration (TODO 39.3):

    dmg_layout.py <mounted volume> <tauri.release.macos.conf.json>

The volume has Hive.app, the link to /Applications and the background image, and its `.DS_Store`,
which Finder wrote on the machine that made the .dmg, holds the window's size, the two icons'
positions and the image. Prints what differs, and exits 1. Not how it looks: only a Mac's Finder
shows that.

The `.DS_Store`'s records are found by their bytes (a UTF-16 name, a code, a type, a length and the
value), without following the file's tree: enough to check one Finder has just written.
"""

from __future__ import annotations

import json
import os
import plistlib
import re
import struct
import sys

# More than any macOS' title bar is high, in points.
TITLE_BAR = 60


def value(store: bytes, name: str, code: bytes) -> bytes | None:
    """The blob of `name`'s record `code`, or None."""
    head = struct.pack(">I", len(name)) + name.encode("utf-16-be") + code + b"blob"
    at = store.find(head)
    if at < 0:
        return None
    at += len(head)
    size = int.from_bytes(store[at : at + 4], "big")
    return store[at + 4 : at + 4 + size]


def settings(store: bytes, code: bytes) -> dict:
    """The window's property list `code`; empty when there is none that reads."""
    try:
        read = plistlib.loads(value(store, ".", code) or b"")
    except (plistlib.InvalidFileException, ValueError, IndexError, struct.error):
        return {}
    return read if isinstance(read, dict) else {}


def problems(volume: str, dmg: dict) -> list[str]:
    found = []
    background = os.path.basename(dmg["background"])
    if not os.path.isdir(os.path.join(volume, "Hive.app")):
        found.append("no Hive.app")
    link = os.path.join(volume, "Applications")
    if not os.path.islink(link) or os.readlink(link) != "/Applications":
        found.append("no link to /Applications")
    if not os.path.isfile(os.path.join(volume, ".background", background)):
        found.append(f"no .background/{background}")
    try:
        with open(os.path.join(volume, ".DS_Store"), "rb") as file:
            store = file.read()
    except OSError:
        return [*found, "no .DS_Store: Finder did not lay the window out"]
    for name, key in (("Hive.app", "appPosition"), ("Applications", "applicationFolderPosition")):
        place = value(store, name, b"Iloc") or b""
        at = struct.unpack(">II", place[:8]) if len(place) >= 8 else None
        if at != (dmg[key]["x"], dmg[key]["y"]):
            found.append(f"{name} is at {at}, not {key}")
    bounds = str(settings(store, b"bwsp").get("WindowBounds", ""))
    size = [float(n) for n in re.findall(r"-?[\d.]+", bounds)][2:]
    wide, high = dmg["windowSize"]["width"], dmg["windowSize"]["height"]
    # The height is given with the title bar, and Finder may write it without.
    if len(size) != 2 or size[0] != wide or not high - TITLE_BAR <= size[1] <= high:
        found.append(f"the window's bounds are '{bounds}', not windowSize")
    icons = settings(store, b"icvp")
    alias = icons.get("backgroundImageAlias")
    named = isinstance(alias, bytes) and background.encode() in alias
    if icons.get("backgroundType") != 2 or not named:
        found.append(f"the background is not {background}")
    return found


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: dmg_layout.py <mounted volume> <tauri configuration>", file=sys.stderr)
        return 2
    with open(sys.argv[2], encoding="utf-8") as file:
        dmg = json.load(file)["bundle"]["macOS"]["dmg"]
    found = problems(sys.argv[1], dmg)
    for problem in found:
        print(f"dmg_layout: {problem}", file=sys.stderr)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())

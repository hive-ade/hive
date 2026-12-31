#!/usr/bin/env python3
"""Tests start_size.py (run by scripts/test-scripts.sh) on small builds in a temporary folder: what
counts as loaded at start, the limit, and a build that cannot be measured, which must not pass."""

from __future__ import annotations

import contextlib
import io
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import start_size  # noqa: E402

INDEX = """<!doctype html><html><head>
<link rel="icon" href="/icon.svg">
<script type="module" crossorigin src="/assets/index.js"></script>
<link rel="modulepreload" crossorigin href="/assets/store.js">
<link rel="stylesheet" crossorigin href="/assets/index.css">
</head><body><div id="root"></div></body></html>"""


class StartSize(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dist = Path(folder.name)
        (self.dist / "assets").mkdir()
        self.write("index.html", INDEX)
        self.write("assets/index.js", "x" * 6000)
        self.write("assets/store.js", "x" * 3000)
        self.write("assets/index.css", "x" * 1000)
        # Loaded later: not named by index.html.
        self.write("assets/editorPart.js", "x" * 90_000)

    def write(self, name: str, text: str) -> None:
        (self.dist / name).write_text(text, encoding="utf-8")

    def run_main(self, limit_kb: int) -> tuple[int, str, str]:
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = start_size.main([str(self.dist)], limit_kb)
        return code, out.getvalue(), err.getvalue()

    def test_counts_the_scripts_their_modules_and_the_styles(self) -> None:
        self.assertEqual(
            start_size.measure(self.dist),
            [("/assets/index.js", 6000), ("/assets/store.js", 3000), ("/assets/index.css", 1000)],
        )

    def test_a_file_named_twice_counts_once(self) -> None:
        twice = '<link rel="modulepreload" href="/assets/index.js"></head>'
        self.write("index.html", INDEX.replace("</head>", twice))
        self.assertEqual(sum(size for _, size in start_size.measure(self.dist)), 10_000)

    def test_counts_what_they_import_however_deep_and_not_what_they_load_later(self) -> None:
        # Not named by index.html, whatever the build says there; a circle ends.
        self.write("assets/index.js", 'import{a as b}from"./one.js";import"./two.js";c')
        self.write("assets/one.js", 'export{d}from"./deep/three.js";import("./editorPart.js")')
        self.write("assets/two.js", 'import{e}from"./index.js";const f=()=>import(`./editorPart.js`)')
        (self.dist / "assets/deep").mkdir()
        self.write("assets/deep/three.js", "import g from '../store.js'")
        self.assertEqual(
            sorted(name for name, _ in start_size.measure(self.dist)),
            [
                "/assets/deep/three.js",
                "/assets/index.css",
                "/assets/index.js",
                "/assets/one.js",
                "/assets/store.js",
                "/assets/two.js",
            ],
        )

    def test_at_the_limit_passes_and_one_byte_over_fails(self) -> None:
        code, out, err = self.run_main(10)
        self.assertEqual((code, err), (0, ""))
        self.assertIn("10.0 kB  at start, of 10 kB", out)
        self.write("assets/index.css", "x" * 1001)
        code, out, err = self.run_main(10)
        self.assertEqual(code, 1)
        self.assertIn("/assets/index.js", out)
        self.assertIn("over the limit", err)
        self.assertIn("src/parts.ts", err)

    def test_a_build_it_cannot_measure_fails(self) -> None:
        for change, why in (
            (lambda: self.write("assets/store.js", 'import"./gone.js"'), "gone.js"),
            (lambda: (self.dist / "assets/store.js").unlink(), "store.js"),
            (lambda: self.write("index.html", "<!doctype html>"), "loads no script"),
            (lambda: (self.dist / "index.html").unlink(), "index.html"),
        ):
            change()
            code, _, err = self.run_main(10)
            self.assertEqual(code, 1)
            self.assertIn(why, err)
            self.assertIn("bun run build", err)

    def test_the_command_line(self) -> None:
        script = Path(start_size.__file__)

        def run(*args: str) -> int:
            command = [sys.executable, str(script), *args]
            return subprocess.run(command, capture_output=True, cwd=self.dist).returncode

        self.assertEqual(run("."), 0)
        # `dist` of the folder it runs in when none is given: there is none here.
        self.assertEqual(run(), 1)
        self.assertEqual(run("a", "b"), 2)


if __name__ == "__main__":
    unittest.main()

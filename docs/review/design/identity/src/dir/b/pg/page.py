#!/usr/bin/env python3
"""Direction B's section: python3 page.py [ok]  -> parts/60-dir-b.html + css/dir-b.css, then build.py"""
import sys, subprocess, importlib
from common import *
import css as C
parts = []
status = "ok" if "ok" in sys.argv else "wip"
def use(mod, fn, title):
    try:
        m = importlib.import_module(mod); parts.append(getattr(m, fn)())
    except ModuleNotFoundError:
        parts.append(f'<h3>{title}</h3><div class="pending">em preparação…</div>')
use("s1", "header", ""); use("s1", "telas", "Telas"); use("s1", "tema", "Tema"); use("s2", "tipografia", "Tipografia")
use("s3", "forma", "Forma e ícones"); use("s3", "estados", "Estados dos agentes"); use("s3", "movimento", "Movimento")
use("s4", "componentes", "Componentes"); use("s4", "zed", "O que fica do Zed, o que sai"); use("s4", "custo", "Custo e riscos")
(ROOT / "parts" / "60-dir-b.html").write_text(f"<!-- status: {status} -->\n" + "\n\n".join(parts) + "\n")
(ROOT / "css" / "dir-b.css").write_text(C.css())
print(subprocess.run([sys.executable, str(ROOT / "build.py")], capture_output=True, text=True).stdout.strip()[-300:])

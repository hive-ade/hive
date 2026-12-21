#!/usr/bin/env python3
"""Checks the page, copies it into the repository, and keeps its sources there too.

  publish.py check                      every local file the page names exists, nothing external loads by itself
  publish.py copy <worktree>            the checks, then the page goes to <worktree>/docs/review/design/identity/
                                        (without third-party reference pictures or files the page never names)
  publish.py src <worktree> [--parts]   the text sources go to <worktree>/docs/review/design/identity/src/
                                        (run it after `copy`, which empties the folder first)
  publish.py unpack <src> <root> <worktree>
                                        the opposite of `src`: a working tree again, in <root>/identity-src,
                                        with the capture specs back in <worktree>/e2e/inventory/

The working tree is <root>/identity (the page and its pictures) and <root>/identity-src (this file is
<root>/identity-src/tools/publish.py).  IDENTITY_ROOT overrides <root>; HIVE_WT names the repository checkout
when no <worktree> argument is given.

`src` keeps text only, and not the parts of the page that a kept script writes (parts/10-diagnosis.html is
gen_diag.py's): their text is in the page itself, index.html, and `unpack` cuts them out of it again.
`src --parts` keeps every part.  Two things are rewritten on the way, and `unpack` undoes both:
  - a font embedded in a style sheet as a data: URI becomes a URL with the marker /*@embed*/: the page's own
    copy (../fonts/), the repository's file (repo:), or the npm package it came from (fontsource:);
  - the two absolute folders the scripts were written against become @ROOT@ and @WT@.
"""
import base64
import hashlib
import os
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(os.environ.get("IDENTITY_ROOT", Path(__file__).resolve().parents[2]))
PAGE = ROOT / "identity"
SRC = ROOT / "identity-src"
FONTS = ROOT / "dl" / "fonts"
REPO_PAGE = Path("docs") / "review" / "design" / "identity"


def worktree(arg=None):
    wt = arg or os.environ.get("HIVE_WT")
    return Path(wt).resolve() if wt else None


# ── the page ──
def check():
    html = (PAGE / "index.html").read_text()
    bad = []
    # resources that load by themselves (links the reader clicks are fine)
    for m in re.finditer(r'''(?<![-\w])(?:src|srcset|poster)\s*=\s*["']([^"']+)["']|url\(\s*["']?([^"')]+)["']?\s*\)|<link[^>]+href\s*=\s*["']([^"']+)["']|data-src-(?:dark|light)\s*=\s*["']([^"']+)["']''', html):
        u = next(g for g in m.groups() if g)
        if u.startswith(("data:", "#")): continue
        if re.match(r"^(https?:)?//", u): bad.append(("external", u)); continue
        if "${" in u or "{" in u or u.startswith("'"): continue
        p = PAGE / u.split("#")[0].split("?")[0]
        if not p.exists() and not u.startswith("img/ref/"): bad.append(("missing", u))
    for kind, u in sorted(set(bad)): print(kind, u)
    return not bad


def licences(wt):
    """Every bundled font file comes from the repository or from a fontsource package under dl/fonts:
    copy its licence beside it."""
    repo_fonts = wt / "src" / "assets" / "fonts" if wt else None
    out = []
    for f in sorted((PAGE / "fonts").glob("*.woff2")):
        own = {"HiveMono": ("LICENSE-IBM-Plex-Mono.txt", "LICENSE-Fira-Code.txt"), "SymbolsNerdFont": ("LICENSE-Symbols-Nerd-Font.txt",)}
        kind = next((k for k in own if f.name.startswith(k)), None)
        if kind:   # the repository's own fonts (Hive Mono is IBM Plex Mono + Fira Code's ligatures, both OFL)
            for n in own[kind]:
                if repo_fonts and (repo_fonts / n).exists(): shutil.copyfile(repo_fonts / n, PAGE / "fonts" / n)
            out.append((f.name, "repo" if all((PAGE / "fonts" / n).exists() for n in own[kind]) else None)); continue
        hit = next((p for p in FONTS.glob("*/package/files/" + f.name)), None)
        if hit is None: out.append((f.name, None)); continue
        pkg = hit.parents[1]
        lic = next((pkg / n for n in ("LICENSE", "LICENSE.md", "OFL.txt") if (pkg / n).exists()), None)
        name = hit.parents[2].name.replace("_fontsource-variable_", "").replace("_fontsource_", "")
        if lic: shutil.copyfile(lic, PAGE / "fonts" / f"LICENSE-{name}.txt")
        out.append((f.name, name if lic else None))
    return out


def copy(wt):
    dst = wt / REPO_PAGE
    if dst.exists(): shutil.rmtree(dst)
    html = (PAGE / "index.html").read_text()
    def skip(folder, names):   # Zed's pictures stay out; so does any picture or font the page never names
        rel = Path(folder).relative_to(PAGE)
        return [n for n in names if n in ("ref", ".DS_Store") or n.endswith(".tmp")
                or ((Path(folder) / n).is_file() and n != "index.html" and not n.startswith("LICENSE") and str(rel / n) not in html)]
    shutil.copytree(PAGE, dst, ignore=skip)
    size = sum(p.stat().st_size for p in dst.rglob("*") if p.is_file())
    print(f"copied to {dst}: {size/1e6:.1f} MB, {sum(1 for p in dst.rglob('*') if p.is_file())} files")


# ── the sources ──
TEXT = {".py", ".mjs", ".js", ".ts", ".css", ".json", ".md", ".sh"}
TOP = ["build.py", "base.css", "base.js", "ROUND2.md", "FORK-GUIDE.md", "end.json", "end_data.py", "end_data_r2.py"]
SKIP_KEYS = {"c", "mix"}          # the discarded direction and the first, assembled mix
GENERATED = {"style.css", "patch.js", "theme.json"}   # in dir/r: what make.py writes from the layers
LIMIT = 300_000                   # a text file larger than this after the rewrites is left out, and said
MARK = "/*@" + "embed*/"          # in pieces: this file is rewritten like any other
LEAK = re.compile("/pri" + "vate/tmp|/Us" + "ers/(?!you/)|" + re.escape(Path.home().name))
DATA_FONT = re.compile(r'url\(\s*["\']?data:(?:font|application)/[^;,]*;base64,([A-Za-z0-9+/=]+)["\']?\s*\)')
EMBED = re.compile(r'url\("([^"]+)"\)' + re.escape(MARK))


def npm_name(folder):   # dl/fonts/_fontsource-variable_inter -> @fontsource-variable/inter
    return re.sub(r"^_(fontsource(?:-variable)?)_", r"@\1/", folder)


def font_index(wt):
    """sha256 of every font file we can name -> where a reader finds it."""
    idx = {}
    def add(files, label):
        for f in files:
            idx.setdefault(hashlib.sha256(f.read_bytes()).hexdigest(), label(f))
    add(sorted((PAGE / "fonts").glob("*.woff2")), lambda f: ("page", f.name))
    add(sorted(FONTS.glob("*/package/files/*.woff2")), lambda f: ("fontsource", f"{npm_name(f.parents[2].name)}/files/{f.name}"))
    if wt:
        add(sorted((wt / "src" / "assets" / "fonts").glob("*.woff2")), lambda f: ("repo", str(f.relative_to(wt))))
        add(sorted((wt / "node_modules" / "@fontsource").glob("*/files/*.woff2")), lambda f: ("repo", str(f.relative_to(wt))))
    return idx


def rewrite(text, dst, page_dst, idx, wt, notes):
    def font(m):
        kind, name = idx.get(hashlib.sha256(base64.b64decode(m.group(1))).hexdigest(), ("unknown", "font"))
        if kind == "page": url = os.path.relpath(page_dst / "fonts" / name, dst.parent)
        elif kind == "unknown": url = "unknown:font"; notes.append(f"unidentified embedded font in {dst.name}")
        else: url = f"{kind}:{name}"
        return 'url("' + url + '")' + MARK
    text = DATA_FONT.sub(font, text)
    for folder in sorted({str(wt), written_against()} - {""}, key=len, reverse=True):
        text = text.replace(folder, "@WT@")
    return text.replace(str(ROOT), "@ROOT@")


def written_against():
    """The checkout the scripts name (tools/shot.mjs loads Playwright from it): it may not be <worktree>."""
    m = re.search(r'createRequire\("(.+?)/package\.json"\)', (SRC / "tools" / "shot.mjs").read_text())
    return m.group(1) if m else ""


def sources(wt, all_parts=False):
    """(path in src/, file) for everything `src` keeps."""
    html = (PAGE / "index.html").read_text()
    out = [(n, SRC / n) for n in TOP if (SRC / n).exists()]
    out += [(p.name, p) for p in sorted(SRC.glob("gen_*.py"))]
    for folder in ("css", "logo", "tools"):
        for p in sorted((SRC / folder).rglob("*")):
            if p.is_file() and p.suffix in TEXT and "__pycache__" not in p.parts and not p.name.endswith(".inv.ts"):
                out.append((str(p.relative_to(SRC)), p))
    for d in sorted(p for p in (SRC / "dir").iterdir()):
        if d.is_file():
            if d.suffix in TEXT: out.append((str(d.relative_to(SRC)), d))
            continue
        key = d.name
        if key in SKIP_KEYS or key.startswith("r-"): continue
        if key in ("rc", "rtb", "rov", "rtry") or re.fullmatch(r"r7[a-d]", key): continue   # what dir/r/make.py and colours/make7.py write
        if key.startswith("ad") and f"img/{key}/" not in html: continue   # the first mix, once the page stops showing it
        for p in sorted(d.rglob("*")):
            if not p.is_file() or p.suffix not in TEXT or "__pycache__" in p.parts: continue
            if key == "r" and p.parent == d and p.name in GENERATED: continue
            if ".before-" in p.name: continue   # somebody's backup of a file that is kept
            out.append((str(p.relative_to(SRC)), p))
    # a part of the page: kept when it was written by hand, or sits in a section made of several files;
    # one that a kept script names is that script's output, and the page holds its text
    scripts = "".join(p.read_text() for r, p in out if r != "build.py" and p.suffix in (".py", ".sh", ".mjs"))
    for p in sorted((SRC / "parts").rglob("*.html")):
        if all_parts or p.parent != SRC / "parts" or p.name not in scripts:
            out.append((str(p.relative_to(SRC)), p))
    specs = sorted((wt / "e2e" / "inventory").glob("identity*.inv.ts"))
    if not specs:   # already removed from the checkout: the copies kept beside the tools, if any
        specs = sorted((SRC / "tools").glob("identity*.inv.ts"))
        print("note: no capture spec in the checkout's e2e/inventory/;", f"took {len(specs)} from tools/" if specs else "NONE KEPT")
    for p in specs:
        out.append((f"e2e/{p.name}{SPEC_SUFFIX}", p))
    if (SRC / "src-README.md").exists(): out.append(("README.md", SRC / "src-README.md"))
    return out


# A TypeScript file under docs/ is outside the repository's lint (biome.json: src, test, e2e and the root's own
# files) and outside tsconfig.json's "include", so the specs keep their name.  Checked with `bun run lint` and
# `bun run typecheck`; if that ever changes, set this to ".txt" (unpack drops it again).
SPEC_SUFFIX = ""


def src(wt, all_parts=False):
    page_dst = wt / REPO_PAGE
    dst = page_dst / "src"
    if dst.exists(): shutil.rmtree(dst)
    idx, notes, total, n = font_index(wt), [], 0, 0
    kept = sources(wt, all_parts)
    for rel, p in kept:
        try: text = p.read_text()
        except UnicodeDecodeError: notes.append(f"not text, left out: {rel}"); continue
        out = dst / rel
        text = rewrite(text, out, page_dst, idx, wt, notes)
        if len(text.encode()) > LIMIT: notes.append(f"over {LIMIT // 1000} KB, left out: {rel}"); continue
        out.parent.mkdir(parents=True, exist_ok=True); out.write_text(text)
        total += len(text.encode()); n += 1
    leaks = []
    for p in dst.rglob("*"):
        if p.is_file() and LEAK.search(p.read_text()):
            leaks.append(str(p.relative_to(dst)))
    for note in notes: print("note:", note)
    for leak in leaks: print("LOCAL PATH LEFT IN", leak)
    keys = sorted({Path(r).parts[1] for r, _ in kept if r.startswith("dir/") and len(Path(r).parts) > 2})
    parts = sorted(r[6:] for r, _ in kept if r.startswith("parts/"))
    print(f"sources in {dst}: {total/1e6:.2f} MB, {n} files")
    print("  directions:", " ".join(keys))
    print("  parts kept:", " ".join(parts), "(the others are in index.html)" if not all_parts else "")
    return not leaks


def cut_parts(html, work):
    """Writes each one-file section of the page that has no part file, from the page's own text."""
    build = (work / "build.py").read_text()
    spec = re.search(r"^SECTIONS = \[.*?^\]", build, re.S | re.M)
    sections = eval(spec.group(0).split("=", 1)[1]) if spec else []   # our own file: a list of tuples
    spec = re.search(r"^FIXES = \{.*?^\}", build, re.S | re.M)
    fixes = eval(spec.group(0).split("=", 1)[1]) if spec else {}      # build.py applies these again: undo them
    starts = [(m.start(), m.end(), m.group(1)) for m in re.finditer(r'<section class="block" id="([\w-]+)"><div class="\w+">', html)]
    end = html.find("</main>")
    made = 0
    for i, (_a, b, sid) in enumerate(starts):
        name = next((s[2] for s in sections if s[0] == sid), None)
        if not name or not name.endswith(".html") or (work / "parts" / name).exists(): continue
        body = html[b:(starts[i + 1][0] if i + 1 < len(starts) else end)].rstrip()
        body = body.removesuffix("</section>").rstrip().removesuffix("</div>")
        for before, after in fixes.get(name, []):
            body = body.replace(after, before)
        (work / "parts").mkdir(exist_ok=True); (work / "parts" / name).write_text(body); made += 1
    return made


def unpack(src_dir, root, wt):
    src_dir, root, wt = Path(src_dir).resolve(), Path(root).resolve(), Path(wt).resolve()
    work = root / "identity-src"
    def data_uri(url, at):
        if url.startswith("repo:"): f = wt / url[5:]
        elif url.startswith("fontsource:"):
            scope, name, _files, file = url[11:].split("/")
            f = root / "dl" / "fonts" / f"_{scope[1:]}_{name}" / "package" / "files" / file
        else: f = (at.parent / url).resolve()
        if not f.exists(): print("font not found, left as a URL:", url); return None
        return "data:font/woff2;base64," + base64.b64encode(f.read_bytes()).decode()
    n = 0
    for p in sorted(src_dir.rglob("*")):
        if not p.is_file(): continue
        rel = p.relative_to(src_dir)
        if rel.parts[0] == "e2e":
            out = wt / "e2e" / "inventory" / rel.name.removesuffix(".txt")
        elif str(rel) == "README.md": out = work / "src-README.md"
        else: out = work / rel
        text = p.read_text().replace("@WT@", str(wt)).replace("@ROOT@", str(root))
        text = EMBED.sub(lambda m: (lambda d: f'url("{d}")' if d else m.group(0))(data_uri(m.group(1), p)), text)
        out.parent.mkdir(parents=True, exist_ok=True); out.write_text(text); n += 1
    page = src_dir.parent
    if (page / "index.html").exists() and not (root / "identity").exists():
        shutil.copytree(page, root / "identity", ignore=lambda folder, names: ["src"] if Path(folder) == page else [])
    if (page / "index.html").exists():
        n += cut_parts((page / "index.html").read_text(), work)
    print(f"unpacked {n} files into {work}; specs in {wt / 'e2e' / 'inventory'}; the page in {root / 'identity'}")


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    if cmd == "unpack":
        if len(sys.argv) != 5: sys.exit(__doc__)
        unpack(*sys.argv[2:5]); sys.exit(0)
    if cmd not in ("check", "copy", "src"): sys.exit(__doc__)
    args = [a for a in sys.argv[2:] if not a.startswith("--")]
    wt = worktree(args[0] if args else None)
    if cmd in ("copy", "src") and wt is None: sys.exit(f"publish.py {cmd} needs the repository checkout: an argument or HIVE_WT")
    if cmd == "src":
        sys.exit(0 if src(wt, "--parts" in sys.argv) else "the sources still name a local folder; not fit to commit")
    ok = check()
    for f, n in licences(wt): print("font", f, "->", n or "NO LICENCE FOUND")
    if cmd == "copy":
        if not ok: sys.exit("page has problems; not copied")
        copy(wt)
    print("ok" if ok else "PROBLEMS")

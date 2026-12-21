#!/usr/bin/env python3
"""style.css = embedded fonts + skin.css; patch.js = the state glyphs and the mark. Usage: build_css.py ["Mono family"]"""
import json, subprocess, sys, urllib.parse
from pathlib import Path
HERE = Path(__file__).resolve().parent; TOOLS = HERE.parent.parent / "tools"
FONTS = Path("@ROOT@/dl/fonts")
MONO = sys.argv[1] if len(sys.argv) > 1 else "Geist Mono"
files = {"Geist Mono": ("_fontsource-variable_geist-mono/package/files/geist-mono-latin-wght-normal.woff2", "100 900"),
         "JetBrains Mono": ("_fontsource-variable_jetbrains-mono/package/files/jetbrains-mono-latin-wght-normal.woff2", "100 800")}
def face(family, rel, w): return subprocess.run([sys.executable, str(TOOLS / "fontface.py"), "data", family, str(FONTS / rel), w], capture_output=True, text=True, check=True).stdout
css = face("Inter", "_fontsource-variable_inter/package/files/inter-latin-wght-normal.woff2", "100 900") + face(MONO, *files[MONO])
g = json.loads((HERE / "glyphs.json").read_text())
def mask(body):
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none">{body}</svg>'
    return 'url("data:image/svg+xml,' + urllib.parse.quote(svg, safe="") + '")'
CHECK = '<path d="M3.6,8.4l2.9,2.9 5.9-6.6" stroke="black" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>'
css += f':root{{--d-check:{mask(CHECK)}}}\n'
(HERE / "style.css").write_text(css + (HERE / "skin.css").read_text() + (HERE / "surfaces.css").read_text())
patch = """
const G = %s;
const MARK = %s;
document.querySelectorAll('svg.state-icon[data-state]').forEach((svg) => {
  const st = svg.dataset.state;
  if (svg.dataset.d === st || !G[st]) return;
  svg.setAttribute('viewBox', '1 1 14 14'); svg.setAttribute('fill', 'none');
  svg.innerHTML = G[st]; svg.dataset.d = st;
});
// the time in the state and the activity are one text in the app: the time gets its own element, so it stays whole (P5)
document.querySelectorAll('.state-line > .state-meta').forEach((m) => {
  if (m.dataset.d === m.textContent) return;
  const t = m.textContent, i = t.indexOf(' \u00b7 ');
  let time = m.previousElementSibling;
  if (!time || !time.classList.contains('d-time')) { time = document.createElement('span'); time.className = 'd-time'; m.before(time); }
  time.textContent = i < 0 ? t : t.slice(0, i);
  m.textContent = '';
  if (i >= 0) { const act = document.createElement('span'); act.className = 'd-act'; act.textContent = t.slice(i + 1); m.append(act); }
  m.dataset.d = m.textContent;
});
document.querySelectorAll('.titlebar-brand svg, .empty-state-content > svg').forEach((svg) => {
  if (svg.dataset.d) return;
  svg.setAttribute('viewBox', '0 0 96 96'); svg.setAttribute('fill', 'none');
  svg.innerHTML = MARK; svg.dataset.d = '1';
});
""" % (json.dumps(g["states"]), json.dumps(g["mark_small"]))
(HERE / "patch.js").write_text(patch)
print("style.css", len((HERE / "style.css").read_text()) // 1024, "KB; patch.js ok; mono:", MONO)

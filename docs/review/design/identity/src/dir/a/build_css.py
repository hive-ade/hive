#!/usr/bin/env python3
"""style.css = fonts + masks from the glyphs + skin; patch.js = the glyphs and the mark."""
import json, urllib.parse
here = __file__.rsplit("/", 1)[0]
g = json.load(open(here + "/glyphs.json")); marks = json.load(open(here + "/../../logo/marks.json"))
def mask(body):
    svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none">{body}</svg>'.replace("currentColor", "black")
    return 'url("data:image/svg+xml,' + urllib.parse.quote(svg, safe="") + '")'
masks = ""
open(here + "/style.css", "w").write(open(here + "/fonts.css").read() + masks + open(here + "/skin.css").read())
patch = """
const G = %s;
const MARK = %s;
document.querySelectorAll('svg.state-icon[data-state]').forEach((svg) => {
  const st = svg.dataset.state;
  if (svg.dataset.a === st || !G[st]) return;
  svg.setAttribute('viewBox', '0 0 16 16'); svg.setAttribute('fill', 'none');
  svg.innerHTML = G[st]; svg.dataset.a = st;
});
document.querySelectorAll('.titlebar-brand svg').forEach((svg) => {
  if (svg.dataset.a) return;
  svg.setAttribute('viewBox', '0 0 96 96'); svg.setAttribute('fill', 'currentColor');
  svg.innerHTML = MARK; svg.dataset.a = '1';
});
document.querySelectorAll('.state-meta').forEach((m) => {
  if (m.querySelector('.a-time')) return;
  const t = m.textContent, i = t.indexOf(' \u00b7 ');
  const time = document.createElement('span'); time.className = 'a-time'; time.textContent = i < 0 ? t : t.slice(0, i);
  m.textContent = ''; m.append(time);
  if (i >= 0) { const act = document.createElement('span'), s = document.createElement('span'); act.className = 'a-act'; s.textContent = '\u00b7 ' + t.slice(i + 3); act.append(s); m.append(act); }
});
""" % (json.dumps(g["states"]), json.dumps(marks["anel"]["svg"]))
open(here + "/patch.js", "w").write(patch)
print("style.css", len(open(here + "/style.css").read()) // 1024, "KB; patch.js ok")

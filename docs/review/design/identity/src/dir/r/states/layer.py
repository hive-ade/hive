#!/usr/bin/env python3
"""Writes ../10-states.js from glyphs.json (the drawings stay in glyphs.py)."""
import json
from pathlib import Path
HERE = Path(__file__).resolve().parent
G = json.loads((HERE / "glyphs.json").read_text())
JS = '''// R's state family (drawings: states/glyphs.py). Idempotent: a cell is drawn once per state.
const G = %s;
document.querySelectorAll('svg.state-icon[data-state]').forEach((svg) => {
  const st = svg.dataset.state;
  if (svg.dataset.r === st || !G[st]) return;
  svg.setAttribute('viewBox', '0 0 16 16'); svg.setAttribute('fill', 'none');
  svg.innerHTML = G[st]; svg.dataset.r = st;
});
// The agent row: the time leaves "3m · activity" for the right end of the state's line; the context used goes up
// to the title's line. React's own nodes stay where they are (hidden by the sheet); these are copies beside them.
document.querySelectorAll('.tree-row.agent .state-line').forEach((line) => {
  const meta = line.querySelector(':scope > .state-meta'), ctx = line.querySelector(':scope > .state-ctx'), lines = line.parentElement;
  const text = meta ? meta.textContent : '', cut = text.indexOf(' \\u00b7 ');
  const time = cut < 0 ? text : text.slice(0, cut), act = cut < 0 ? '' : text.slice(cut + 3);
  const piece = (parent, cls) => {
    let el = parent.querySelector(':scope > .' + cls);
    if (!el) { el = document.createElement('span'); el.className = cls; parent.appendChild(el); }
    return el;
  };
  const a = piece(line, 'r-act'), t = piece(line, 'r-time');
  if (a.textContent !== act) a.textContent = act;
  if (t.textContent !== time) t.textContent = time;
  const c = lines.querySelector(':scope > .r-ctx');
  if (ctx) { const el = c || piece(lines, 'r-ctx'); if (el.textContent !== ctx.textContent) el.textContent = ctx.textContent; el.title = ctx.title; }
  else if (c) c.remove();
});
'''
(HERE.parent / "10-states.js").write_text(JS % json.dumps(G))
print("wrote 10-states.js")

// R, layer K1 (tab bar, dialog, buttons, select, Settings, tooltip). Idempotent: runs before every picture.
// It never moves a node React owns: it adds its own nodes (class rk1-* or data-rk1) and CSS hides what they replace.
const el = (tag, cls, html) => { const n = document.createElement(tag); if (cls) n.className = cls; if (html != null) n.innerHTML = html; n.dataset.rk1 = '1'; return n; };
const esc = (s) => String(s).replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' }[c]));
const key = (button, label) => { if (button && !button.querySelector('.r-key')) button.append(el('kbd', 'r-key', label)); };

// where the window's own surfaces are (Settings takes them)
const box = (s) => document.querySelector(s)?.getBoundingClientRect();
const tb = box('header.titlebar'), sb = box('footer.statusbar'), side = box('.sidebar');
const root = document.documentElement.style;
if (tb) root.setProperty('--titlebar-h', `${Math.round(tb.bottom)}px`);
if (sb) root.setProperty('--statusbar-h', `${Math.round(window.innerHeight - sb.top)}px`);
if (side) root.setProperty('--sidebar-w', `${Math.round(side.right)}px`);

// the side panel's view is a pane
document.querySelectorAll('.right-panel > :not(.bar):not(.panel-rail):not(.resize-handle)').forEach((n) => n.classList.add('rk1-view'));

document.querySelectorAll('dialog.dialog[open]').forEach((dialog) => {
  const foot = dialog.querySelector('footer');
  // every action shows its key: Esc leaves, Return does the default
  key(dialog.querySelector('footer [data-cancel]'), 'esc');
  // a destructive default has no key of its own: the dialog opens with the way out focused, so Return leaves too
  key(dialog.querySelector('footer .primary[type="submit"]:not(.danger)'), '↩');
  if (dialog.classList.contains('settings')) return;
  // the title names its subject
  const project = dialog.querySelector('[aria-labelledby="new-worktree-project"] .select-value');
  const h2 = dialog.querySelector('h2');
  if (project && h2) {
    let s = h2.querySelector('.rk1-subject') ?? h2.appendChild(el('span', 'rk1-subject'));
    s.textContent = project.textContent;
  }
  // the plain line: what will exist on disk, in the app's own words, at the foot
  const plan = dialog.querySelector('.dialog-body > .plan');
  if (plan && foot) {
    const fact = foot.querySelector('.r-fact') ?? foot.insertBefore(el('div', 'r-fact'), foot.firstChild);
    fact.innerHTML = [...plan.children].map((line) => {
      const label = line.querySelector('.plan-label');
      const name = (label?.textContent ?? '').replace(/:\s*$/, '').trim().toLowerCase();
      let rest = '';
      line.childNodes.forEach((n) => { if (n !== label) rest += n.nodeType === 3 ? esc(n.textContent) : `<i>${esc(n.textContent)}</i>`; });
      return `<span>${esc(name)}</span><b>${rest}</b>`;
    }).join('');
    fact.title = plan.textContent;
  }
});

// Settings: the section's name, each row's real key in ~/.hive/settings.json, short fixed choices all on show
const KEYS = {
  'Font family': 'terminal.font_family', 'Font size': 'terminal.font_size', 'Scrollback lines': 'terminal.scrollback',
  'Cursor style': 'terminal.cursor_style', 'Blinking cursor': 'terminal.cursor_blink', 'Copy on select': 'terminal.copy_on_select',
  'Option as Meta': 'terminal.option_as_meta', 'Screen reader': 'terminal.screen_reader',
  'Theme': 'appearance.theme', 'Diff colors': 'appearance.diff_colors',
  'Silence before waiting for you (seconds)': 'agents.silence_secs', 'Confirm closing Hive with agents running': 'agents.confirm_close',
  'Keep the Mac awake while agents work': 'agents.keep_awake',
};
const SHORT = { 'Cursor style': ['Block', 'Bar', 'Underline'], 'Option as Meta': ['Off', 'Left Option', 'Right Option', 'Both'], 'Diff colors': ['Standard', 'Color-blind (blue and orange)'] };
const settings = document.querySelector('dialog.dialog.settings[open]');
if (settings) {
  const body = settings.querySelector('.settings-body');
  const current = settings.querySelector('.settings-section[aria-current="page"]')?.textContent ?? '';
  const head = body.querySelector(':scope > .rk1-sec') ?? body.insertBefore(el('h3', 'rk1-sec'), body.firstChild);
  head.textContent = current;
  body.querySelectorAll(':scope > .field').forEach((field) => {
    const label = field.querySelector(':scope > label');
    const name = label?.textContent.trim();
    if (!label || !KEYS[name]) return;
    if (!field.querySelector(':scope > .r-fact')) label.after(el('span', 'r-fact', esc(KEYS[name])));
    if (SHORT[name] && !field.querySelector(':scope > .rk1-seg')) {
      const value = field.querySelector('.select-value')?.textContent.trim();
      const seg = el('fieldset', 'segmented rk1-seg', SHORT[name].map((o) => `<button type="button" aria-pressed="${o === value}">${esc(o)}</button>`).join(''));
      seg.setAttribute('aria-label', name);
      field.classList.add('rk1-short'); field.append(seg);
    }
  });
  const foot = settings.querySelector('footer');
  if (foot && !foot.querySelector('.r-fact')) foot.insertBefore(el('div', 'r-fact', '<b>~/.hive/settings.json</b>'), foot.firstChild);
}

// Tooltip (the prototype inserts it: today the app shows the system's own tip from `title`). A name and its key;
// on a tab, the agent's state in words and the plain line with the folder the tab already carries in its title.
document.querySelectorAll('.rk1-tip').forEach((n) => n.remove());
const tip = (target, name, keys, fact, cell) => {
  if (!target) return;
  const r = target.getBoundingClientRect();
  const t = el('div', 'rk1-tip', `<span class="rk1-tip-name">${esc(name)}</span><span>${(keys ?? []).map((k) => `<kbd class="r-key">${esc(k)}</kbd>`).join(' ')}</span>${fact ? `<span class="r-fact">${esc(fact)}</span>` : ''}`);
  if (cell) t.querySelector('.rk1-tip-name').prepend(cell.cloneNode(true));
  document.body.append(t);
  const w = t.getBoundingClientRect().width;
  t.style.left = `${Math.max(8, Math.min(window.innerWidth - w - 8, Math.round(r.left)))}px`;
  t.style.top = `${Math.round(r.bottom + 6)}px`;
};
const titled = (target) => { const m = /^(.*?)\s*\(([^)]+)\)\s*$/.exec(target?.title ?? ''); return m ? [m[1], [m[2]]] : [target?.title ?? '', []]; };
if (scene.includes('tip-key')) {
  const b = document.querySelector('.sidebar [title^="Add project"], .sidebar > .bar button[title*="("]') ?? document.querySelector('.tabs > .ghost');
  const [name, keys] = titled(b); tip(b, name, keys);
}
if (scene.includes('tip-tab')) {
  const tab = document.querySelector('.tab[data-active="false"]');
  const [name, folder] = (tab?.title ?? '').split('\n');
  // the state in the app's own words: the tree's line for the same agent
  const row = [...document.querySelectorAll('.tree-row.agent')].find((r) => r.querySelector('.label')?.textContent === name);
  tip(tab, row?.querySelector('.state-label')?.textContent ?? name, [], folder, tab?.querySelector('.state-icon'));
}

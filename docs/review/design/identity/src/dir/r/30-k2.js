// K2: what CSS alone cannot show. Idempotent; reads only what the app already knows (the DOM and its store).
const el = (tag, cls, html) => { const e = document.createElement(tag); if (cls) e.className = cls; if (html != null) e.innerHTML = html; return e; };
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
// a state cell for the states layer to draw (it runs again last); `data-d` keeps the base's glyphs out of it
const cell = (state) => `<svg class="state-icon" data-state="${state}" data-d="${state}" width="14" height="14" viewBox="0 0 16 16" fill="none" role="img" aria-label="${state}"></svg>`;
const store = () => import('/src/store.ts').then((m) => ({ m, s: m.useHive.getState() }));
// the modifier the app itself shows on this machine (⇧⌘ on a Mac, Ctrl+Shift+ elsewhere), read from a real title
const MOD = ((document.querySelector('.sidebar-actions [title^="Add project ("]') || {}).title || '').replace(/^.*\((.*)O\)$/, '$1');

// 1 · a context menu names what was clicked, in the tree row's grammar
document.querySelectorAll('.context-menu:not(.inbox):not(.submenu)').forEach((menu) => {
  if (menu.dataset.k2) return; menu.dataset.k2 = '1';
  const x = parseFloat(menu.style.left), y = parseFloat(menu.style.top);
  const row = [[x + 2, y + 2], [x - 2, y - 2], [x + 2, y - 6]].flatMap(([a, b]) => document.elementsFromPoint(a, b))
    .map((e) => e.closest && e.closest('.tree-row.worktree, .tree-row.project, .tab')).find(Boolean);
  if (row) {
    const tab = row.classList.contains('tab');
    const icon = tab ? row.querySelector('.state-icon[data-state]') : null;
    const named = /^Worktree (.+)$/.exec(menu.getAttribute('aria-label') || '');
    const name = named ? named[1] : (row.querySelector('.tab-name, .label') || row).textContent.trim();
    const kind = tab ? (icon ? 'agent' : 'terminal') : row.classList.contains('project') ? 'project' : 'worktree';
    const head = el('div', 'k2-subject r-strip', (icon ? cell(icon.dataset.state) : '') +
      `<span class="k2-name" data-kind="${kind}">${esc(name)}</span>` + (row.title ? `<span class="r-fact">&lrm;${esc(row.title)}</span>` : ''));
    menu.insertBefore(head, menu.firstChild);
  }
  menu.querySelectorAll('[role="menuitem"]').forEach((b) => {
    // "Run: dev": the script's name is a literal, so it is set as one
    const texts = [...b.childNodes].filter((n) => n.nodeType === 3);
    const said = texts.map((n) => n.textContent).join('');
    if (!/^Run: ./.test(said)) return;
    texts.forEach((n) => { n.textContent = ''; });
    b.appendChild(el('span', 'k2-run', `<span class="k2-verb">Run</span><code class="k2-lit">${esc(said.slice(5))}</code>`));
  });
  // the menu was placed before it grew: keep it inside the window
  const box = menu.getBoundingClientRect();
  if (box.bottom > innerHeight) menu.style.top = `${Math.max(0, innerHeight - box.height)}px`;
});

// 2 · the bell's list: how many are pending and the key that goes to the next one; since when, as the tree says it
document.querySelectorAll('.context-menu.inbox').forEach((menu) => {
  if (menu.dataset.k2) return; menu.dataset.k2 = '1';
  const key = (/\(([^:()]+): next pending\)/.exec((document.querySelector('.pending-bell') || {}).title || '') || [])[1];
  const items = [...menu.children];
  const cut = items.findIndex((n) => n.tagName === 'HR');
  const first = (cut < 0 ? items : items.slice(0, cut)).filter((n) => n.matches('[role="menuitem"]'));
  const pending = first.filter((n) => n.querySelector('.state-icon') && !/ ago$/.test((n.querySelector('.inbox-meta') || {}).textContent || ''));
  const agents = [...document.querySelectorAll('.sidebar .tree-row.agent')];
  pending.forEach((n) => {
    n.dataset.k2 = 'pending';
    const title = n.querySelector('.label').textContent;
    const at = agents.findIndex((a) => a.querySelector('.label').textContent === title);
    const since = at < 0 ? null : agents.splice(at, 1)[0].querySelector('.state-meta');
    if (since) n.appendChild(el('span', 'k2-since', esc(since.textContent)));
  });
  items.filter((n) => n.matches('[role="menuitem"]') && !n.dataset.k2 && n.querySelector('.inbox-meta')).forEach((n) => { n.dataset.k2 = 'log'; });
  const head = el('div', 'k2-subject r-strip', `<span class="k2-name">${pending.length ? `${pending.length} pending` : 'Nothing pending'}</span>` +
    (key ? `<span class="k2-next">next pending <kbd class="r-key">${esc(key)}</kbd></span>` : ''));
  menu.insertBefore(head, menu.firstChild);
});

// 3 · a toast: the message, then the literal on its own line. Today a notice is one string (`Notice.text`); in the
// product the caller that has the two parts hands them apart (showFailure's "what" and the error). Here they are
// cut from the text: "<what>: <the rest>" for an error, "Copied <path>" for a confirmation. The rest is set as a
// literal (mono) when the system wrote it (showFailure's "Cannot ...", a git command that failed), else as words.
const lit = (s) => esc(s).replace(/\//g, '/<wbr>');   // a path breaks after a slash, not inside a name
document.querySelectorAll('.toasts .toast').forEach((toast) => {
  if (toast.dataset.ov) return; toast.dataset.ov = '1';
  const text = toast.querySelector('.toast-text');
  if (!text) return;
  const whole = text.textContent;
  const copied = /^(Copied) (\/\S+)$/.exec(whole);
  // a confirmation stays one paragraph (two levels are an error's): its literal is set inline
  if (copied) { text.innerHTML = `${esc(copied[1])} <span class="ov-lit">${lit(copied[2])}</span>`; return; }
  if (toast.dataset.kind !== 'error') return;
  const cut = /^([^:]{3,64}): ([\s\S]+)$/.exec(whole);
  if (!cut) { text.innerHTML = `<span class="ov-msg">${esc(whole)}</span>`; return; }
  const literal = /^(Cannot |git )|failed$/.test(cut[1]);
  text.innerHTML = `<span class="ov-msg">${esc(cut[1])}</span><span class="${literal ? 'ov-lit' : 'ov-more'}">${literal ? lit(cut[2]) : esc(cut[2])}</span>`;
});

// 4a · no project: no mark; after the action, the nine states (the app's own names)
const STATES = [
  ['waiting_permission', 'waiting for permission', 'asks before it uses a tool', 0],
  ['waiting_plan', 'waiting for plan approval', 'has a plan for you to approve', 0],
  ['waiting_answer', 'waiting for your answer', 'asked you a question', 0],
  ['waiting_you', 'waiting for you', 'finished its turn', 0],
  ['error', 'error', 'stopped on a failure', 1],
  ['working', 'working', 'in the middle of a turn', 1],
  ['with_subagents', 'running subagents', 'its subagents are at work', 0],
  ['idle', 'idle', 'session open, nothing asked yet', 1],
  ['ended', 'ended', 'session closed', 1],
];
const none = document.querySelector('.empty-state-content:not(.centered)');
if (none && !none.dataset.k2) {
  none.dataset.k2 = '1';
  none.appendChild(el('div', 'k2-legend', '<h3>Agent states</h3><ul>' + STATES.map(([s, name, what, gap]) =>
    `<li${gap ? ' class="k2-gap"' : ''}>${cell(s)}<span>${name}</span><small>${what}</small></li>`).join('') + '</ul>'));
}

// 4b · a worktree with no terminal: what the app knows about it, in rows, and the action with its key
const bare = document.querySelector('.empty-state-content.centered');
if (bare && !bare.dataset.k2) {
  bare.dataset.k2 = '1';
  const said = bare.querySelector('p');
  if (said) said.className = 'k2-title';
  const button = bare.querySelector('.primary');
  if (button && MOD && !button.querySelector('kbd')) button.appendChild(el('kbd', '', `${esc(MOD)}T`));
  const path = (document.querySelector('.tree-row.worktree[data-selected="true"]') || {}).title;
  store().then(({ s }) => {
    const projects = Object.values(s.projects || {});
    const project = projects.find((p) => p.worktrees.some((w) => w.path === path));
    const w = project && project.worktrees.find((x) => x.path === path);
    if (!w) return;
    const main = project.worktrees.find((x) => x.main);
    const st = w.status;
    const rows = [['Folder', `<dd class="r-fact">${esc(w.path)}</dd>`]];
    if (w.branch) rows.push(['Branch', `<dd class="r-fact">${esc(w.branch)}</dd>`]);
    if (st && st.ahead != null && main && main.branch) rows.push([`Against ${esc(main.branch)}`, `<dd>${st.ahead} ahead, ${st.behind || 0} behind${st.merged ? ' <small>· merged</small>' : ''}</dd>`]);
    if (st) rows.push(['Uncommitted', st.changes ? `<dd>${st.changes} ${st.changes === 1 ? 'file' : 'files'} <small>·</small> <span class="k2-add">+${st.added}</span> <span class="k2-del">−${st.removed}</span></dd>` : '<dd>nothing</dd>']);
    rows.push(['Agents', '<dd>none <small>· Hive follows the ones started in its terminals</small></dd>']);
    const dl = el('dl', 'k2-rows', rows.map(([k, v]) => `<dt>${k}</dt>${v}`).join(''));
    (said || bare.firstChild).after(dl);
  });
}

// 5 · the lost service: the reason is the plain line beside the action; facts in rows; the action shows its key
const lost = document.querySelector('.connection-block [role="alertdialog"]');
if (lost && !lost.dataset.k2 && document.querySelector('.connection[data-status="disconnected"]')) {
  lost.dataset.k2 = '1';
  const reason = lost.querySelector('pre'), actions = lost.querySelector('.actions'), button = lost.querySelector('.primary');
  const now = new Date(), two = (n) => String(n).padStart(2, '0');
  const place = (document.querySelector('.connection > span:not(.connection-dot):not(.connection-state)') || {}).textContent || '';
  const dl = el('dl', 'k2-rows',
    `<dt>Service</dt><dd>${esc(place)} <small>· not answering</small></dd>` +
    `<dt>Since</dt><dd class="r-fact">${two(now.getHours())}:${two(now.getMinutes())}:${two(now.getSeconds())}</dd>` +
    '<dt>Terminals</dt><dd>ended with the service</dd>' +
    '<dt>Conversations</dt><dd>kept by Claude Code <small>·</small> <code>claude --resume</code></dd>');
  lost.querySelector('h2').after(dl);
  if (reason && actions) { actions.insertBefore(el('span', 'r-fact', esc(reason.textContent)), actions.firstChild); reason.remove(); }
  if (button && !button.querySelector('kbd')) button.appendChild(el('kbd', '', '⏎'));
}

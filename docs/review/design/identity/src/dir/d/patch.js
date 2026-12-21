
const G = {"working": "<path class=\"d-seg\" d=\"M9.34,2.92A5.25,5.25 0 0 1 11.73,4.30\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M13.07,6.62A5.25,5.25 0 0 1 13.07,9.38\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M11.73,11.70A5.25,5.25 0 0 1 9.34,13.08\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M6.66,13.08A5.25,5.25 0 0 1 4.27,11.70\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M2.93,9.38A5.25,5.25 0 0 1 2.93,6.62\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M4.27,4.30A5.25,5.25 0 0 1 6.66,2.92\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/>", "with_subagents": "<path class=\"d-seg\" d=\"M9.34,2.92A5.25,5.25 0 0 1 11.73,4.30\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M13.07,6.62A5.25,5.25 0 0 1 13.07,9.38\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M11.73,11.70A5.25,5.25 0 0 1 9.34,13.08\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M6.66,13.08A5.25,5.25 0 0 1 4.27,11.70\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M2.93,9.38A5.25,5.25 0 0 1 2.93,6.62\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><path class=\"d-seg\" d=\"M4.27,4.30A5.25,5.25 0 0 1 6.66,2.92\" stroke=\"var(--g-base)\" stroke-width=\"1.5\" stroke-linecap=\"round\"/><circle cx=\"8\" cy=\"8\" r=\"1.75\" stroke=\"var(--g-lit)\" stroke-width=\"1.5\"/>", "idle": "<circle cx=\"8\" cy=\"8\" r=\"5.25\" stroke=\"currentColor\" stroke-width=\"1.5\"/>", "ended": "<path d=\"M5,8H11\" stroke=\"currentColor\" stroke-width=\"1.5\" stroke-linecap=\"round\"/>", "waiting_permission": "<circle cx=\"8\" cy=\"8\" r=\"5.5\" fill=\"var(--g-fill)\" stroke=\"var(--g-edge)\" stroke-width=\"1\"/>", "waiting_plan": "<circle cx=\"8\" cy=\"8\" r=\"5.5\" fill=\"var(--g-fill)\" stroke=\"var(--g-edge)\" stroke-width=\"1\"/>", "waiting_answer": "<circle cx=\"8\" cy=\"8\" r=\"5.5\" fill=\"var(--g-fill)\" stroke=\"var(--g-edge)\" stroke-width=\"1\"/>", "waiting_you": "<circle cx=\"8\" cy=\"8\" r=\"5.25\" stroke=\"var(--g-edge)\" stroke-width=\"1.5\"/><circle cx=\"8\" cy=\"8\" r=\"2.25\" fill=\"var(--g-edge)\"/>", "error": "<circle cx=\"8\" cy=\"8\" r=\"5.5\" fill=\"var(--g-fill)\" stroke=\"var(--g-edge)\" stroke-width=\"1\"/><path d=\"M5.9,5.9L10.1,10.1M10.1,5.9L5.9,10.1\" stroke=\"var(--g-ink)\" stroke-width=\"1.6\" stroke-linecap=\"round\"/>"};
const MARK = "<path d=\"M55.07,16.58L71.67,26.17\" stroke=\"var(--hl,currentColor)\" stroke-width=\"13.5\" stroke-linecap=\"round\" fill=\"none\"/><path d=\"M78.74,38.41L78.74,57.58\" stroke=\"currentColor\" stroke-width=\"13.5\" stroke-linecap=\"round\" fill=\"none\"/><path d=\"M71.67,69.83L55.07,79.42\" stroke=\"currentColor\" stroke-width=\"13.5\" stroke-linecap=\"round\" fill=\"none\"/><path d=\"M40.93,79.42L24.33,69.83\" stroke=\"currentColor\" stroke-width=\"13.5\" stroke-linecap=\"round\" fill=\"none\"/><path d=\"M17.26,57.59L17.26,38.42\" stroke=\"currentColor\" stroke-width=\"13.5\" stroke-linecap=\"round\" fill=\"none\"/><path d=\"M24.33,26.17L40.93,16.58\" stroke=\"currentColor\" stroke-width=\"13.5\" stroke-linecap=\"round\" fill=\"none\"/>";
document.querySelectorAll('svg.state-icon[data-state]').forEach((svg) => {
  const st = svg.dataset.state;
  if (svg.dataset.d === st || !G[st]) return;
  svg.setAttribute('viewBox', '1 1 14 14'); svg.setAttribute('fill', 'none');
  svg.innerHTML = G[st]; svg.dataset.d = st;
});
// the time in the state and the activity are one text in the app: the time gets its own element, so it stays whole (P5)
document.querySelectorAll('.state-line > .state-meta').forEach((m) => {
  if (m.dataset.d === m.textContent) return;
  const t = m.textContent, i = t.indexOf(' · ');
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

const ORDER = ["waiting_permission", "waiting_plan", "waiting_answer", "error", "waiting_you", "working", "with_subagents", "idle", "ended"];
const NS = "http://www.w3.org/2000/svg";
function lamp(svg, state) {
  if (svg.dataset.lamp === state) return;
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.innerHTML = LAMPS[state] || LAMPS.idle;
  svg.dataset.lamp = state;
}
// 1. every state icon becomes the direction's own
document.querySelectorAll("svg.state-icon[data-state]").forEach((s) => lamp(s, s.dataset.state));
// 2. every agent tab carries the state line
document.querySelectorAll(".tab").forEach((t) => {
  const s = t.querySelector("svg.state-icon[data-state]");
  if (s) t.dataset.rule = s.dataset.state; else delete t.dataset.rule;
});
// 3. the mark in the title bar
const brand = document.querySelector(".titlebar-brand > svg");
if (brand && !brand.dataset.mark) { brand.setAttribute("viewBox", "0 0 16 16"); brand.setAttribute("width", "16"); brand.setAttribute("height", "16"); brand.setAttribute("fill", "none"); brand.innerHTML = MARK; brand.dataset.mark = "1"; }
// 4. the row of agent states in the title bar's empty centre
const space = document.querySelector("header.titlebar .titlebar-space");
if (space) {
  const agents = [...document.querySelectorAll(".sidebar-tree .tree-row.agent")].map((r) => {
    const s = r.querySelector("svg.state-icon[data-state]"); const l = r.querySelector(".label");
    return s ? { state: s.dataset.state, name: l ? l.textContent : "" } : null;
  }).filter(Boolean).sort((a, b) => ORDER.indexOf(a.state) - ORDER.indexOf(b.state));
  const key = agents.map((a) => a.state).join(",");
  if (space.dataset.pulse !== key) {
    space.dataset.pulse = key; space.innerHTML = "";
    if (agents.length) {
      const strip = document.createElement("div"); strip.className = "pulse"; strip.setAttribute("role", "group"); strip.setAttribute("aria-label", "Agents, most urgent first");
      const need = agents.filter((a) => NEED.includes(a.state)).length;
      agents.forEach((a, i) => {
        if (need && i === need && i < agents.length) { const d = document.createElement("span"); d.className = "pulse-sep"; strip.appendChild(d); }
        const c = document.createElement("button"); c.className = "pulse-cell"; c.title = a.name;
        const s = document.createElementNS(NS, "svg"); s.setAttribute("class", "state-icon"); s.dataset.state = a.state; s.setAttribute("width", "12"); s.setAttribute("height", "12");
        lamp(s, a.state); c.appendChild(s); strip.appendChild(c);
      });
      space.appendChild(strip);
      // the count is the bell's, once: here it is read aloud only
      if (need) strip.setAttribute("aria-label", "Agents, most urgent first; " + need + (need === 1 ? " needs you" : " need you"));
    }
  }
}

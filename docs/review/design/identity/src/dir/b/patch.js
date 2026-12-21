const LAMPS={"working": "<circle cx=\"8\" cy=\"8\" r=\"5.75\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\" opacity=\".38\"/><path class=\"lamp-arc\" d=\"M8 2.25A5.75 5.75 0 0 1 13.75 8\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2.2\"/>", "with_subagents": "<circle cx=\"8\" cy=\"8\" r=\"6.25\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\"/><circle cx=\"8\" cy=\"5.2\" r=\"1.35\" fill=\"currentColor\"/><circle cx=\"5.45\" cy=\"9.6\" r=\"1.35\" fill=\"currentColor\"/><circle cx=\"10.55\" cy=\"9.6\" r=\"1.35\" fill=\"currentColor\"/>", "waiting_permission": "<mask id=\"lm-perm\" maskUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"16\" height=\"16\"><rect width=\"16\" height=\"16\" fill=\"#000\"/><path d=\"M8 .8 15.2 8 8 15.2 .8 8Z\" fill=\"#fff\"/><g fill=\"none\" stroke=\"#000\" stroke-width=\"1.5\" stroke-linecap=\"butt\" stroke-linejoin=\"miter\"><circle cx=\"8\" cy=\"6.7\" r=\"1.15\" fill=\"#000\" stroke=\"none\"/><path d=\"M8 7.2V10.9\" stroke-width=\"1.7\"/></g></mask><rect width=\"16\" height=\"16\" fill=\"currentColor\" mask=\"url(#lm-perm)\"/>", "waiting_plan": "<mask id=\"lm-plan\" maskUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"16\" height=\"16\"><rect width=\"16\" height=\"16\" fill=\"#000\"/><path d=\"M8 .8 15.2 8 8 15.2 .8 8Z\" fill=\"#fff\"/><g fill=\"none\" stroke=\"#000\" stroke-width=\"1.5\" stroke-linecap=\"butt\" stroke-linejoin=\"miter\"><path d=\"M5.6 5.9H10.4M4.6 8H11.4M5.6 10.1H10.4\" stroke-width=\"1.25\"/></g></mask><rect width=\"16\" height=\"16\" fill=\"currentColor\" mask=\"url(#lm-plan)\"/>", "waiting_answer": "<mask id=\"lm-ans\" maskUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"16\" height=\"16\"><rect width=\"16\" height=\"16\" fill=\"#000\"/><path d=\"M8 .8 15.2 8 8 15.2 .8 8Z\" fill=\"#fff\"/><g fill=\"none\" stroke=\"#000\" stroke-width=\"1.5\" stroke-linecap=\"butt\" stroke-linejoin=\"miter\"><path d=\"M6.3 6.4C6.3 5.2 7.1 4.6 8.05 4.6 9.1 4.6 9.8 5.3 9.8 6.2 9.8 7.5 8 7.4 8 9.1\" stroke-width=\"1.4\"/><rect x=\"7.25\" y=\"10.3\" width=\"1.5\" height=\"1.5\" fill=\"#000\" stroke=\"none\"/></g></mask><rect width=\"16\" height=\"16\" fill=\"currentColor\" mask=\"url(#lm-ans)\"/>", "waiting_you": "<circle cx=\"8\" cy=\"8\" r=\"6.25\" fill=\"currentColor\"/>", "error": "<mask id=\"lm-err\" maskUnits=\"userSpaceOnUse\" x=\"0\" y=\"0\" width=\"16\" height=\"16\"><rect width=\"16\" height=\"16\" fill=\"#000\"/><rect x=\"2\" y=\"2\" width=\"12\" height=\"12\" fill=\"#fff\"/><g fill=\"none\" stroke=\"#000\" stroke-width=\"1.5\" stroke-linecap=\"butt\" stroke-linejoin=\"miter\"><path d=\"M5.4 5.4 10.6 10.6M10.6 5.4 5.4 10.6\" stroke-width=\"1.7\"/></g></mask><rect width=\"16\" height=\"16\" fill=\"currentColor\" mask=\"url(#lm-err)\"/>", "idle": "<circle cx=\"8\" cy=\"8\" r=\"3.25\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.5\"/>", "ended": "<rect x=\"3.25\" y=\"7.1\" width=\"9.5\" height=\"1.8\" fill=\"currentColor\"/>"};
const MARK="<path d=\"M9.18 1.88L12.71 3.92M13.89 5.96L13.89 10.04M12.71 12.08L9.18 14.12M6.82 14.12L3.29 12.08M2.11 10.04L2.11 5.96M3.29 3.92L6.82 1.88\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.3\" stroke-linecap=\"round\"/>";
const NEED=["waiting_permission", "waiting_plan", "waiting_answer", "waiting_you", "error"];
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

// 33.23 — the motion language's JavaScript half, as a prototype run in the app's page (the recordings).
// Not product code. A function body: (opts) => void, opts = { m, patch, scene, appearance }.
//   m      slows every duration down (1 = real time)
//   patch  the 33.2 R sheet's DOM patch (a function body), run again whenever the app re-renders, so the
//          approved cells follow the state live
// What it shows: the call (a state that asks for you arrives once, 140 ms, then holds still), the bell's
// count arriving the same way, the older toasts moving up in 120 ms when one arrives, and a toast that
// leaves: a ghost fades in 120 ms while the toasts left close the gap in 120 ms. Everything else changes
// at once.
const M = opts.m || 1;
const reduce = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const EASE = "cubic-bezier(.2,0,0,1)";
const URGENT = /^(waiting_|error)/;
const run = opts.patch ? new Function("scene", "appearance", opts.patch) : null;

const arrive = (el) => {
  const frames = reduce()
    ? [{ opacity: 0 }, { opacity: 1 }]
    : [{ opacity: 0, transform: "scale(.6)" }, { opacity: 1, transform: "scale(1)" }];
  el.animate(frames, { duration: 140 * M, easing: EASE });
};

// The cell: remembered per row, since React may redraw the <svg> or only change its data-state.
const holder = (svg) => svg.closest(".tree-row, .tab, .subagent-line, [role=menuitem]") || svg.parentElement;
const seen = new WeakMap();
const cells = () => {
  for (const svg of document.querySelectorAll("svg.state-icon[data-state]")) {
    const row = holder(svg);
    const was = seen.get(row);
    const now = svg.dataset.state;
    seen.set(row, now);
    // A stand-in for the service's `alert`, which this prototype cannot read from the DOM: every change
    // into a state that asks for you arrives. The product tests `alert`, never a state name (#37).
    if (was !== undefined && was !== now && URGENT.test(now)) arrive(svg);
  }
};

// The bell's count: arrives when it goes from none to some; a number that changes just changes.
let bellWas = document.querySelector(".pending-count") !== null;
const bell = () => {
  const count = document.querySelector(".pending-count");
  if (count && !bellWas) arrive(count);
  bellWas = count !== null;
};

// Toasts: where each one was, so the one that leaves fades in place and the others move from there.
let boxes = new Map();
const keep = () => {
  boxes = new Map([...document.querySelectorAll(".toasts .toast")].map((t) => [t, t.getBoundingClientRect()]));
};
const toasts = (records) => {
  for (const r of records) {
    for (const node of r.removedNodes) {
      if (!(node instanceof HTMLElement) || !node.classList.contains("toast")) continue;
      const box = boxes.get(node);
      if (!box) continue;
      const ghost = node.cloneNode(true);
      ghost.classList.add("m-ghost");
      Object.assign(ghost.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, animation: "none" });
      document.body.appendChild(ghost);
      ghost.animate([{ opacity: getComputedStyle(node).opacity || 1 }, { opacity: 0 }], {
        duration: 120 * M, easing: EASE, fill: "forwards",
      }).finished.then(() => ghost.remove());
    }
  }
  if (!reduce()) {
    for (const t of document.querySelectorAll(".toasts .toast")) {
      const before = boxes.get(t);
      if (!before) continue;
      const dy = before.top - t.getBoundingClientRect().top;
      if (Math.abs(dy) > 0.5) t.animate([{ transform: `translateY(${dy}px)` }, { transform: "none" }], { duration: 120 * M, easing: EASE });
    }
  }
  keep();
};

let busy = false;
const observer = new MutationObserver((records) => {
  if (busy) return;
  busy = true;
  observer.disconnect();
  try {
    if (run) run(opts.scene || "motion", opts.appearance || "dark");
    toasts(records);
    cells();
    bell();
  } finally {
    observer.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-state"] });
    busy = false;
  }
});
if (run) run(opts.scene || "motion", opts.appearance || "dark");
cells();
keep();
observer.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-state"] });
document.documentElement.style.setProperty("--m", String(M));

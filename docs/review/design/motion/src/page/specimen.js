// 33.23 — the page's live specimens. Each control acts on today's piece and the proposed one at once;
// the switches in the top bar set <html data-rm|data-slow|data-blur>. Durations in JavaScript follow
// the same slow factor as the style sheet's --s. A toast's life (4 s) and the tooltip's delay are
// times, not motion, and are not slowed.
(() => {
  const root = document.documentElement;
  const ICONS = JSON.parse(document.getElementById("icons").textContent);
  const S = () => (root.dataset.slow === "1" ? 5 : 1);
  const RM = () => root.dataset.rm === "1";
  const EASE = "cubic-bezier(.2,0,0,1)";
  const URGENT = /^(waiting_|error)/;
  const $$ = (sel, el = document) => [...el.querySelectorAll(sel)];

  // ── the switches
  const sw = (id, key, on) => {
    const box = document.getElementById(id);
    box.checked = on;
    root.dataset[key] = on ? "1" : "0";
    box.addEventListener("change", () => {
      root.dataset[key] = box.checked ? "1" : "0";
      if (key === "rm") videos();
    });
  };
  sw("sw-rm", "rm", matchMedia("(prefers-reduced-motion: reduce)").matches);
  sw("sw-slow", "slow", false);
  sw("sw-blur", "blur", false);
  // The recordings loop on their own, except under reduced motion (then they wait for play).
  const videos = () => $$("video").forEach((v) => (RM() ? v.pause() : v.play().catch(() => {})));

  // ── the state icon: today's Phosphor icon, or the approved cell with its core(s) in boxes of their own
  const svg = (inner) => `<svg viewBox="0 0 16 16" width="14" height="14" fill="none" aria-hidden="true">${inner}</svg>`;
  const draw = (look, st) => {
    if (look === "today") return ICONS.today[st] || "";
    const g = ICONS.r[st];
    if (!g) return "";
    const cores = [];
    const cell = g.replace(/<path class="r-core"([^>]*)\/>/g, (_, rest) => {
      cores.push(`<path${rest}/>`);
      return "";
    });
    return svg(cell) + cores.map((c, i) => `<span class="core c${i + 1}">${svg(c)}</span>`).join("");
  };
  const arrive = (el) =>
    el.animate(
      RM() ? [{ opacity: 0 }, { opacity: 1 }] : [{ opacity: 0, transform: "scale(.6)" }, { opacity: 1, transform: "scale(1)" }],
      { duration: 140 * S(), easing: EASE },
    );
  const setIcon = (ic, st) => {
    const look = ic.closest(".win").dataset.look;
    const was = ic.dataset.st;
    if (was === st && ic.innerHTML) return;
    ic.dataset.st = st;
    ic.innerHTML = draw(look, st);
    ic.setAttribute("role", "img");
    ic.setAttribute("aria-label", LABEL[st]);
    // A stand-in for the service's `alert` (the page has no service): every change into a state that
    // asks for you, from calm or from another such state, arrives. The app tests `alert`, never a name.
    if (look === "r" && was && URGENT.test(st)) arrive(ic);
  };
  const LABEL = {
    working: "working",
    with_subagents: "running subagents",
    idle: "idle",
    ended: "ended",
    waiting_permission: "waiting for permission",
    waiting_plan: "waiting for plan approval",
    waiting_answer: "waiting for your answer",
    waiting_you: "waiting for you",
    error: "error",
  };

  // ── A. states: four agents in the tree, two of them in tabs, and the bell
  const START = { a: "working", b: "with_subagents", c: "working", d: "idle" };
  let states = { ...START };
  const render = () => {
    for (const win of $$(".spec-states .win")) {
      for (const [id, st] of Object.entries(states)) {
        $$(`[data-agent="${id}"] .ic, .ic[data-agent="${id}"]`, win).forEach((ic) => setIcon(ic, st));
        $$(`.row[data-agent="${id}"]`, win).forEach((row) => {
          row.querySelector(".sl").textContent = LABEL[st];
          row.dataset.urgent = URGENT.test(st) ? "1" : "0";
        });
      }
      const n = Object.values(states).filter((st) => URGENT.test(st)).length;
      const count = win.querySelector(".bell .count");
      const had = !count.hidden;
      count.hidden = n === 0;
      count.textContent = String(n);
      if (win.dataset.look === "r" && n > 0 && !had) arrive(count);
    }
  };
  let timers = [];
  const clear = () => {
    timers.forEach(clearTimeout);
    timers = [];
  };
  document.addEventListener("click", (e) => {
    const b = e.target.closest(".spec-states [data-set]");
    if (!b) return;
    if (b.dataset.set === "reset") {
      clear();
      states = { ...START };
      $$(".spec-states .ic").forEach((ic) => delete ic.dataset.st);
      render();
      return;
    }
    if (b.dataset.set === "play") {
      clear();
      states = { ...START };
      render();
      const k = S();
      const steps = [
        [700, "a", "waiting_permission"],
        [1700, "c", "error"],
        [2900, "a", "working"],
        [3700, "d", "ended"],
        [4600, "b", "waiting_you"],
      ];
      for (const [t, id, st] of steps) timers.push(setTimeout(() => ((states[id] = st), render()), t * (k > 1 ? 2 : 1)));
      return;
    }
    const [id, st] = b.dataset.set.split(":");
    states[id] = st;
    render();
  });
  render();

  // ── B. toasts
  const TOASTS = {
    error1: ["error", "Could not remove shop", "close its terminals first."],
    info: ["info", "", "Copied the path."],
    error2: ["error", "git push failed", "the remote has commits you do not have."],
  };
  const boxes = (stack) => new Map($$(".toast", stack).map((t) => [t, t.getBoundingClientRect()]));
  const leave = (toast) => {
    if (!toast.isConnected) return;
    const win = toast.closest(".win");
    const stack = toast.parentElement;
    if (win.dataset.look === "today") return void toast.remove();
    const before = boxes(stack);
    const box = before.get(toast);
    const base = win.getBoundingClientRect();
    const ghost = toast.cloneNode(true);
    ghost.classList.add("ghost");
    ghost.setAttribute("aria-hidden", "true");
    const opacity = getComputedStyle(toast).opacity;
    Object.assign(ghost.style, {
      left: `${box.left - base.left}px`,
      top: `${box.top - base.top}px`,
      width: `${box.width}px`,
      animation: "none",
      transition: "none",
      opacity,
    });
    toast.remove();
    win.appendChild(ghost);
    ghost.animate([{ opacity }, { opacity: 0 }], { duration: 120 * S(), easing: EASE, fill: "forwards" }).finished.then(() => ghost.remove());
    if (RM()) return;
    for (const t of $$(".toast", stack)) {
      const dy = before.get(t).top - t.getBoundingClientRect().top;
      if (Math.abs(dy) > 0.5) t.animate([{ transform: `translateY(${dy}px)` }, { transform: "none" }], { duration: 120 * S(), easing: EASE });
    }
  };
  const add = (key) => {
    const [kind, title, reason] = TOASTS[key];
    for (const stack of $$(".spec-toasts .tstack")) {
      const t = document.createElement("div");
      t.className = "toast";
      t.dataset.kind = kind;
      t.innerHTML = `<span class="tx">${title ? `<b>${title}</b><i>${reason}</i>` : reason}</span><button class="x" type="button" aria-label="Dismiss">×</button>`;
      const before = boxes(stack);
      stack.appendChild(t);
      // The older toasts move up to their new place in 120 ms (proposed only; at once under reduced motion).
      if (stack.closest(".win").dataset.look === "r" && !RM())
        for (const [o, box] of before) {
          const dy = box.top - o.getBoundingClientRect().top;
          if (Math.abs(dy) > 0.5) o.animate([{ transform: `translateY(${dy}px)` }, { transform: "none" }], { duration: 120 * S(), easing: EASE });
        }
      const all = $$(".toast", stack);
      if (all.length > 3) leave(all[0]);
      if (kind === "info") setTimeout(() => leave(t), 4000);
    }
  };
  document.addEventListener("click", (e) => {
    const x = e.target.closest(".spec-toasts .toast .x");
    if (x) return void leave(x.closest(".toast"));
    const b = e.target.closest(".spec-toasts [data-toast]");
    if (!b) return;
    if (b.dataset.toast === "close") {
      for (const stack of $$(".spec-toasts .tstack")) {
        const last = $$(".toast", stack).pop();
        if (last) leave(last);
      }
    } else add(b.dataset.toast);
  });

  // ── C. progress
  let p = 0.3;
  const progress = (busy) => {
    for (const bar of $$(".spec-progress .pbar")) {
      bar.dataset.busy = busy ? "1" : "0";
      bar.style.setProperty("--p", `${Math.round(p * 100)}%`);
      bar.style.setProperty("--f", String(p));
    }
    $$(".spec-progress .pv").forEach((v) => (v.textContent = busy ? "busy" : `${Math.round(p * 100)}%`));
  };
  document.addEventListener("click", (e) => {
    const b = e.target.closest(".spec-progress [data-p]");
    if (!b) return;
    const v = b.dataset.p;
    if (v === "busy") return void progress(true);
    p = v === "+" ? Math.min(1, p + 0.17) : v === "-" ? Math.max(0, p - 0.25) : Number(v);
    progress(false);
  });
  progress(false);

  // ── D. a dialog that grows while open: it only ever moves up (23.9), by its tallest height
  const place = (dlg) => {
    const tallest = Math.max(Number(dlg.dataset.tallest || 0), dlg.offsetHeight);
    dlg.dataset.tallest = String(tallest);
    dlg.style.setProperty("--off", `${-tallest / 2}px`);
  };
  document.addEventListener("click", (e) => {
    const b = e.target.closest(".spec-dialog [data-d]");
    if (!b) return;
    for (const dlg of $$(".spec-dialog .dlg")) {
      const what = b.dataset.d;
      if (what === "open") {
        dlg.hidden = false;
        delete dlg.dataset.placed;
        delete dlg.dataset.tallest;
        dlg.querySelector(".rows").innerHTML = "<div>Branch · fix-login-2</div><div>Folder · .claude/worktrees/fix-login-2</div>";
        place(dlg);
        requestAnimationFrame(() => (dlg.dataset.placed = ""));
      } else if (what === "grow" && !dlg.hidden) {
        const row = document.createElement("div");
        row.textContent = ["Base · main", "Setup · bun install", "Copy · .env.local", "Account · Default"][dlg.querySelectorAll(".rows div").length % 4];
        dlg.querySelector(".rows").appendChild(row);
        place(dlg);
      } else if (what === "close") dlg.hidden = true;
    }
  });

  // ── F. what you open: tabs (open, close, drag), a menu, the side panel, the tree
  let tabN = 3;
  document.addEventListener("click", (e) => {
    const win = e.target.closest(".spec-open .win");
    if (!win) return;
    const t = e.target;
    if (t.closest(".add")) {
      const tab = document.createElement("span");
      tab.className = "tab new";
      tab.draggable = true;
      tab.innerHTML = `terminal ${tabN} <span class="tx">×</span>`;
      if (win === $$(".spec-open .win").pop()) tabN += 1;
      $$(".tab", win).forEach((x) => x.classList.remove("on"));
      tab.classList.add("on");
      t.closest(".otabs").insertBefore(tab, t.closest(".add"));
      return;
    }
    if (t.closest(".tab .tx")) return void t.closest(".tab").remove();
    if (t.closest(".tab")) {
      $$(".tab", win).forEach((x) => x.classList.toggle("on", x === t.closest(".tab")));
      return;
    }
    const menu = win.querySelector(".omenu");
    if (t.closest("[data-o=menu]")) return void (menu.hidden = !menu.hidden);
    if (t.closest(".omenu div")) return void (menu.hidden = true);
    if (t.closest("[data-o=side]")) {
      const side = win.querySelector(".oside");
      side.hidden = !side.hidden;
      return;
    }
    const n = t.closest(".otree .n");
    if (n) {
      const open = n.getAttribute("aria-expanded") !== "true";
      n.setAttribute("aria-expanded", String(open));
      n.nextElementSibling.hidden = !open;
    }
    if (!t.closest(".omenu")) menu.hidden = true;
  });
  let dragged = null;
  document.addEventListener("dragstart", (e) => {
    const tab = e.target.closest?.(".spec-open .tab");
    if (!tab) return;
    dragged = tab;
    e.dataTransfer.effectAllowed = "move";
  });
  document.addEventListener("dragover", (e) => {
    const tab = e.target.closest?.(".spec-open .tab");
    $$(".spec-open .tab[data-drop]").forEach((x) => x !== tab && delete x.dataset.drop);
    if (!tab || !dragged || tab === dragged || tab.parentElement !== dragged.parentElement) return;
    e.preventDefault();
    const r = tab.getBoundingClientRect();
    tab.dataset.drop = e.clientX < r.left + r.width / 2 ? "before" : "after";
  });
  document.addEventListener("drop", (e) => {
    const tab = e.target.closest?.(".spec-open .tab");
    if (!tab || !dragged) return;
    e.preventDefault();
    tab.parentElement.insertBefore(dragged, tab.dataset.drop === "before" ? tab : tab.nextSibling);
    delete tab.dataset.drop;
  });
  document.addEventListener("dragend", () => {
    dragged = null;
    $$(".spec-open .tab[data-drop]").forEach((x) => delete x.dataset.drop);
  });

  // ── G. the tooltip: after 500 ms of rest; at once while "warm" (300 ms after one hid); hides at once
  let warmUntil = 0;
  let wait = 0;
  for (const stage of $$(".spec-tip .tstage[data-tips]")) {
    const tip = stage.querySelector(".tip");
    const show = (el) => {
      tip.innerHTML = `${el.dataset.tip}${el.dataset.key ? `<kbd>${el.dataset.key}</kbd>` : ""}`;
      tip.hidden = false;
      const s = stage.getBoundingClientRect();
      const r = el.getBoundingClientRect();
      tip.style.left = `${r.left - s.left}px`;
      tip.style.top = `${r.bottom - s.top + 6}px`;
    };
    stage.addEventListener("pointerover", (e) => {
      const el = e.target.closest("[data-tip]");
      if (!el) return;
      clearTimeout(wait);
      if (Date.now() < warmUntil || !tip.hidden) show(el);
      else wait = setTimeout(() => show(el), 500);
    });
    stage.addEventListener("pointerout", (e) => {
      const el = e.target.closest("[data-tip]");
      if (!el || el.contains(e.relatedTarget)) return;
      clearTimeout(wait);
      if (!tip.hidden) warmUntil = Date.now() + 300;
      tip.hidden = true;
    });
  }

  videos();
})();

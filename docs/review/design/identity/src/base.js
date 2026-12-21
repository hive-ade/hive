(() => {
  const root = document.documentElement;
  // page theme
  const saved = localStorage.getItem("hive-identity-page");
  const sys = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  root.dataset.page = saved || sys;
  document.addEventListener("click", (e) => {
    const pg = e.target.closest("button.pg");
    if (pg) {
      root.dataset.page = root.dataset.page === "dark" ? "light" : "dark";
      localStorage.setItem("hive-identity-page", root.dataset.page);
      return;
    }
    // segmented switches: <div class="seg" data-target="#id" data-attr="mode"><button data-value="dark">
    const sb = e.target.closest(".seg button");
    if (sb) {
      const seg = sb.closest(".seg");
      seg.querySelectorAll("button").forEach((b) => b.setAttribute("aria-pressed", String(b === sb)));
      const attr = seg.dataset.attr || "mode";
      document.querySelectorAll(seg.dataset.target).forEach((t) => {
        t.dataset[attr] = sb.dataset.value;
        // images with per-value sources: <img data-src-dark data-src-light>
        t.querySelectorAll("img").forEach((img) => {
          const v = img.dataset["src" + sb.dataset.value[0].toUpperCase() + sb.dataset.value.slice(1)];
          if (v) img.src = v;
        });
      });
      return;
    }
    // zoom
    const lb = document.querySelector(".lightbox");
    if (e.target.closest(".lightbox")) { lb.classList.remove("on"); return; }
    const img = e.target.closest("figure.shot img, img[data-zoom]");
    if (img) {
      lb.querySelector("img").src = img.currentSrc || img.src;
      const cap = img.closest("figure")?.querySelector("figcaption")?.textContent || img.alt || "";
      lb.querySelector(".cap").textContent = cap + "  ·  clique ou Esc para fechar";
      lb.classList.toggle("fit", img.naturalWidth > innerWidth * 1.6 === false ? false : true);
      lb.classList.add("on");
      lb.scrollTop = 0;
    }
    const z = e.target.closest("a[data-zoom-href]");
    if (z) { e.preventDefault(); lb.querySelector("img").src = z.dataset.zoomHref; lb.querySelector(".cap").textContent = z.dataset.cap || ""; lb.classList.remove("fit"); lb.classList.add("on"); }
  });
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") document.querySelector(".lightbox")?.classList.remove("on"); });
  // before/after
  const wire = (ba) => {
    const r = ba.querySelector("input[type=range]");
    if (!r || r.dataset.wired) return; r.dataset.wired = "1";
    const set = () => ba.style.setProperty("--p", r.value + "%");
    r.addEventListener("input", set); set();
  };
  const all = () => document.querySelectorAll(".ba").forEach(wire);
  all(); new MutationObserver(all).observe(document.body, { childList: true, subtree: true });
  // nav highlight
  const links = [...document.querySelectorAll(".top nav a")];
  const secs = links.map((a) => document.querySelector(a.getAttribute("href"))).filter(Boolean);
  const io = new IntersectionObserver((es) => {
    es.forEach((en) => { if (en.isIntersecting) links.forEach((a) => a.setAttribute("aria-current", String(a.getAttribute("href") === "#" + en.target.id))); });
  }, { rootMargin: "-20% 0px -70% 0px" });
  secs.forEach((s) => io.observe(s));
  // missing reference images (not kept in the repository): show the source link instead
  document.querySelectorAll("img[data-ref-src]").forEach((img) => {
    img.addEventListener("error", () => {
      const p = document.createElement("p"); p.className = "pending";
      p.innerHTML = 'Imagem de referência não incluída nesta cópia. Fonte: <a href="' + img.dataset.refSrc + '">' + img.dataset.refSrc + "</a>";
      (img.closest("figure") || img).replaceWith(p);
    });
  });
})();

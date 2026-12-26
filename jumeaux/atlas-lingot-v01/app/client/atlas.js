// Comportements APG des composants de l'atlas ; sans ce module, tout marche
// par liens et formulaires (amélioration progressive).
export default function () {
  const d = document;
  const $$ = (s, r = d) => Array.from(r.querySelectorAll(s));
  d.documentElement.classList.add("js");
  const FOCUSABLE = 'a[href],button:not([disabled]),input:not([type=hidden]):not([disabled]),select,textarea,[tabindex]:not([tabindex="-1"])';
  const focusables = (el) => $$(FOCUSABLE, el).filter((x) => x.getClientRects().length > 0);

  // Dialogues modaux (retrait, tiroir) : focus dedans, Tab bouclé, Échap ferme, focus rendu.
  let opener = null;
  const openDialog = (dlg, from) => {
    opener = from;
    dlg.showModal();
    if (from && from.hasAttribute("aria-expanded")) from.setAttribute("aria-expanded", "true");
    const f = focusables(dlg);
    if (f.length) f[0].focus();
  };
  $$("dialog").forEach((dlg) => {
    dlg.addEventListener("keydown", (e) => {
      if (e.key !== "Tab") return;
      const f = focusables(dlg);
      if (!f.length) return;
      const first = f[0], last = f[f.length - 1];
      if (e.shiftKey && (d.activeElement === first || !dlg.contains(d.activeElement))) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && (d.activeElement === last || !dlg.contains(d.activeElement))) { e.preventDefault(); first.focus(); }
    });
    dlg.addEventListener("close", () => {
      if (!opener) return;
      if (opener.hasAttribute("aria-expanded")) opener.setAttribute("aria-expanded", "false");
      opener.focus();
      opener = null;
    });
    dlg.addEventListener("click", (e) => { if (e.target === dlg) dlg.close(); });
    $$("[data-close]", dlg).forEach((b) => b.addEventListener("click", () => dlg.close()));
  });

  const toggle = d.querySelector("[data-testid=nav-toggle]");
  const drawer = d.getElementById("nav-drawer");
  if (toggle && drawer) {
    toggle.addEventListener("click", () => openDialog(drawer, toggle));
    matchMedia("(min-width: 768px)").addEventListener("change", (m) => { if (m.matches && drawer.open) drawer.close(); });
  }

  const wd = d.getElementById("withdraw-dialog");
  if (wd) {
    $$("[data-testid=withdraw]").forEach((b) => b.addEventListener("click", (e) => {
      e.preventDefault();
      wd.querySelector("[data-cid]").value = b.dataset.cid;
      openDialog(wd, b);
    }));
    $$("[data-testid=withdraw]").forEach((b) => b.addEventListener("keydown", (e) => {
      if (e.key === " ") { e.preventDefault(); b.click(); }
    }));
  }

  // Onglets : flèches qui bouclent, Début, Fin ; activation automatique.
  const tl = d.querySelector("[role=tablist]");
  if (tl) {
    const tabs = $$("[role=tab]", tl);
    const act = (t) => {
      tabs.forEach((x) => {
        const on = x === t;
        x.setAttribute("aria-selected", on ? "true" : "false");
        x.tabIndex = on ? 0 : -1;
        d.getElementById(x.getAttribute("aria-controls")).hidden = !on;
      });
      t.focus();
      history.replaceState(null, "", t.getAttribute("href"));
    };
    tl.addEventListener("keydown", (e) => {
      const i = tabs.indexOf(d.activeElement), n = tabs.length;
      if (i < 0) return;
      const j = { ArrowRight: (i + 1) % n, ArrowLeft: (i - 1 + n) % n, Home: 0, End: n - 1 }[e.key];
      if (j === undefined) return;
      e.preventDefault();
      act(tabs[j]);
    });
    tabs.forEach((t) => t.addEventListener("click", (e) => { e.preventDefault(); act(t); }));
  }

  // Bouton de menu (export).
  $$("[data-menu]").forEach((w) => {
    const b = w.querySelector("button"), m = w.querySelector("[role=menu]");
    const items = $$("[role=menuitem]", m), n = items.length;
    m.hidden = true;
    items.forEach((i) => { i.tabIndex = -1; });
    const open = (k) => { m.hidden = false; b.setAttribute("aria-expanded", "true"); items[k].focus(); };
    const close = (back) => { m.hidden = true; b.setAttribute("aria-expanded", "false"); if (back) b.focus(); };
    b.addEventListener("click", (e) => { if (e.detail === 0) return; if (m.hidden) open(0); else close(false); });
    b.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown" || e.key === "Enter" || e.key === " ") { e.preventDefault(); open(0); }
      else if (e.key === "ArrowUp") { e.preventDefault(); open(n - 1); }
      else if (e.key === "Escape") close(true);
    });
    m.addEventListener("keydown", (e) => {
      const i = items.indexOf(d.activeElement);
      const j = { ArrowDown: (i + 1) % n, ArrowUp: (i - 1 + n) % n, Home: 0, End: n - 1 }[e.key];
      if (j !== undefined) { e.preventDefault(); items[j].focus(); }
      else if (e.key === "Escape") { e.preventDefault(); close(true); }
      else if (e.key === "Tab") close(false);
    });
    d.addEventListener("click", (e) => { if (!w.contains(e.target) && !m.hidden) close(false); });
  });

  // Infobulles des chiffres abrégés : Échap les masque.
  const tips = $$(".abbr");
  d.addEventListener("keydown", (e) => { if (e.key === "Escape") tips.forEach((t) => t.classList.add("tip-off")); });
  tips.forEach((t) => {
    const on = () => t.classList.remove("tip-off");
    t.addEventListener("mouseenter", on);
    t.addEventListener("focus", on);
    t.addEventListener("blur", on);
  });

  // Notification.
  $$("[data-testid=toast-close]").forEach((b) => b.addEventListener("click", () => { b.closest("[role=status]").hidden = true; }));

  // Thème : appliqué au changement.
  const ts = d.getElementById("theme-select");
  if (ts) ts.addEventListener("change", () => { d.documentElement.dataset.theme = ts.value; ts.form.requestSubmit(); });

  // Aller à : liste de suggestions (combobox APG).
  const inp = d.getElementById("goto-input"), lb = d.getElementById("goto-listbox");
  if (inp && lb) {
    let opts = [], cur = -1, timer = 0, seq = 0;
    const close = () => {
      lb.hidden = true; inp.setAttribute("aria-expanded", "false");
      inp.removeAttribute("aria-activedescendant"); cur = -1;
    };
    const mark = (i) => {
      cur = i;
      opts.forEach((o, k) => o.setAttribute("aria-selected", k === i ? "true" : "false"));
      if (i < 0) { inp.removeAttribute("aria-activedescendant"); return; }
      inp.setAttribute("aria-activedescendant", opts[i].id);
      opts[i].scrollIntoView({ block: "nearest" });
    };
    const go = (id) => { location.href = "/cities/" + id; };
    const load = async (q) => {
      const my = ++seq;
      let rows = [];
      try {
        const r = await fetch("/api/cities/suggest?q=" + encodeURIComponent(q));
        if (r.ok) rows = (await r.json()).rows;
      } catch (_) { rows = []; }
      if (my !== seq) return;
      lb.textContent = "";
      opts = rows.map((c, k) => {
        const li = d.createElement("li");
        li.id = "goto-opt-" + k;
        li.setAttribute("role", "option");
        li.setAttribute("aria-selected", "false");
        li.dataset.testid = "goto-option";
        li.dataset.cityId = c.id;
        li.textContent = c.name + " (" + c.country + ")";
        li.addEventListener("mousedown", (e) => e.preventDefault());
        li.addEventListener("click", () => go(c.id));
        lb.append(li);
        return li;
      });
      cur = -1;
      if (opts.length) { lb.hidden = false; inp.setAttribute("aria-expanded", "true"); } else close();
    };
    inp.addEventListener("input", () => {
      clearTimeout(timer);
      const q = inp.value.trim();
      if (q.length < 2) { seq++; close(); return; }
      timer = setTimeout(() => load(q), 100);
    });
    inp.addEventListener("keydown", (e) => {
      const n = opts.length, shown = !lb.hidden && n > 0;
      if (e.key === "ArrowDown" && shown) { e.preventDefault(); mark((cur + 1) % n); }
      else if (e.key === "ArrowUp" && shown) { e.preventDefault(); mark((cur - 1 + n) % n); }
      else if (e.key === "Enter" && shown && cur >= 0) { e.preventDefault(); go(opts[cur].dataset.cityId); }
      else if (e.key === "Escape" && !lb.hidden) { e.preventDefault(); close(); }
    });
    inp.addEventListener("blur", () => setTimeout(close, 150));
  }
}

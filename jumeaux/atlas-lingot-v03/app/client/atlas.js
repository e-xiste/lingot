// Amélioration progressive des composants d'Atlas (motifs APG). Sans ce module,
// chaque fonction marche par liens et formulaires rendus par le serveur.
export default function (host) {
  const doc = document;
  doc.documentElement.classList.add("js");
  const $ = (s, r) => (r || host).querySelector(s);
  const $$ = (s, r) => Array.from((r || host).querySelectorAll(s));
  const FOCUSABLE = 'a[href],button:not([disabled]),input:not([disabled]):not([type="hidden"]),select,textarea,[tabindex]:not([tabindex="-1"])';

  // Dialogue modal : focus dedans, Tab et Maj+Tab bouclent, Échap ferme et rend le focus.
  function modal(dlg, onClose) {
    let opener = null;
    dlg.addEventListener("keydown", (e) => {
      if (e.key !== "Tab") return;
      const f = $$(FOCUSABLE, dlg).filter((el) => el.offsetParent !== null || el === doc.activeElement);
      if (!f.length) return;
      const first = f[0], last = f[f.length - 1];
      if (e.shiftKey && (doc.activeElement === first || !dlg.contains(doc.activeElement))) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && (doc.activeElement === last || !dlg.contains(doc.activeElement))) { e.preventDefault(); first.focus(); }
    });
    dlg.addEventListener("close", () => { if (onClose) onClose(); if (opener) opener.focus(); opener = null; });
    dlg.addEventListener("click", (e) => { if (e.target === dlg) dlg.close(); });
    return {
      open(from, focusEl) {
        opener = from;
        dlg.showModal();
        (focusEl || $$(FOCUSABLE, dlg)[0] || dlg).focus();
      },
    };
  }

  // Tiroir de navigation (sous 768 px).
  const toggle = $(".nav-toggle"), drawer = $("#nav-drawer");
  if (toggle && drawer) {
    toggle.hidden = false;
    const m = modal(drawer, () => toggle.setAttribute("aria-expanded", "false"));
    toggle.addEventListener("click", () => { toggle.setAttribute("aria-expanded", "true"); m.open(toggle); });
    $(".drawer-close", drawer).addEventListener("click", () => drawer.close());
    window.matchMedia("(min-width: 768px)").addEventListener("change", (e) => { if (e.matches && drawer.open) drawer.close(); });
  }

  // Thème : appliqué tout de suite, puis retenu par le formulaire.
  const theme = $("#theme-select");
  if (theme) {
    const btn = $(".theme-submit");
    if (btn) btn.hidden = true;
    theme.addEventListener("change", () => {
      doc.documentElement.setAttribute("data-theme", theme.value);
      theme.form.requestSubmit();
    });
  }

  // « Aller à » : combobox à liste (suggestions de l'API dès 2 caractères).
  const input = $("#goto-input"), list = $("#goto-listbox");
  if (input && list) {
    let timer = 0, seq = 0, active = -1;
    const opts = () => $$('[role="option"]', list);
    const close = () => { list.hidden = true; input.setAttribute("aria-expanded", "false"); input.removeAttribute("aria-activedescendant"); active = -1; };
    const mark = (i) => {
      const o = opts();
      o.forEach((el, k) => el.setAttribute("aria-selected", k === i ? "true" : "false"));
      active = i;
      if (i >= 0) { input.setAttribute("aria-activedescendant", o[i].id); o[i].scrollIntoView({ block: "nearest" }); }
      else input.removeAttribute("aria-activedescendant");
    };
    const go = (el) => { window.location.href = "/cities/" + el.dataset.cityId; };
    const show = (rows) => {
      list.textContent = "";
      rows.forEach((r) => {
        const li = doc.createElement("li");
        li.id = "goto-opt-" + r.id;
        li.setAttribute("role", "option");
        li.setAttribute("aria-selected", "false");
        li.dataset.testid = "goto-option";
        li.dataset.cityId = r.id;
        li.textContent = r.name + " ";
        const s = doc.createElement("span");
        s.className = "muted";
        s.textContent = r.country;
        li.appendChild(s);
        li.addEventListener("mousedown", (e) => { e.preventDefault(); go(li); });
        list.appendChild(li);
      });
      if (rows.length) { list.hidden = false; input.setAttribute("aria-expanded", "true"); active = -1; input.removeAttribute("aria-activedescendant"); }
      else close();
    };
    input.addEventListener("input", () => {
      clearTimeout(timer);
      const q = input.value.trim();
      if ([...q].length < 2) { seq++; close(); return; }
      timer = setTimeout(async () => {
        const n = ++seq;
        try {
          const r = await fetch("/api/cities/suggest?q=" + encodeURIComponent(q), { headers: { Accept: "application/json" } });
          if (!r.ok) return;
          const d = await r.json();
          if (n === seq) show(d.rows || []);
        } catch (e) { /* réseau : la recherche par formulaire reste */ }
      }, 120);
    });
    input.addEventListener("keydown", (e) => {
      const o = opts();
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        if (list.hidden || !o.length) return;
        e.preventDefault();
        const d = e.key === "ArrowDown" ? 1 : -1;
        mark(active < 0 ? (d > 0 ? 0 : o.length - 1) : (active + d + o.length) % o.length);
      } else if (e.key === "Enter") {
        if (!list.hidden && active >= 0 && o[active]) { e.preventDefault(); go(o[active]); }
      } else if (e.key === "Escape") {
        if (!list.hidden) { e.preventDefault(); close(); }
      }
    });
    input.addEventListener("blur", () => setTimeout(close, 150));
  }

  // Chiffre abrégé : Échap masque l'infobulle.
  doc.addEventListener("keydown", (e) => {
    if (e.key === "Escape") $$(".abbr").forEach((a) => a.classList.add("tip-off"));
  });
  $$(".abbr").forEach((a) => {
    const on = () => a.classList.remove("tip-off");
    a.addEventListener("mouseenter", on);
    a.addEventListener("focus", on);
  });

  // Menu d'export (Menu Button).
  const mb = $("#export-button"), menu = $("#export-menu");
  if (mb && menu) {
    menu.setAttribute("role", "menu");
    $$("li", menu).forEach((li) => li.setAttribute("role", "none"));
    const items = $$("a", menu);
    items.forEach((a) => { a.setAttribute("role", "menuitem"); a.tabIndex = -1; });
    menu.hidden = true;
    const open = (i) => { menu.hidden = false; mb.setAttribute("aria-expanded", "true"); items[i].focus(); };
    const shut = (back) => { menu.hidden = true; mb.setAttribute("aria-expanded", "false"); if (back) mb.focus(); };
    mb.addEventListener("click", () => { if (menu.hidden) open(0); else shut(false); });
    mb.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown") { e.preventDefault(); open(0); }
      else if (e.key === "ArrowUp") { e.preventDefault(); open(items.length - 1); }
      else if (e.key === "Escape" && !menu.hidden) { e.preventDefault(); shut(true); }
    });
    menu.addEventListener("keydown", (e) => {
      const i = items.indexOf(doc.activeElement);
      if (e.key === "ArrowDown") { e.preventDefault(); items[(i + 1) % items.length].focus(); }
      else if (e.key === "ArrowUp") { e.preventDefault(); items[(i - 1 + items.length) % items.length].focus(); }
      else if (e.key === "Home") { e.preventDefault(); items[0].focus(); }
      else if (e.key === "End") { e.preventDefault(); items[items.length - 1].focus(); }
      else if (e.key === "Escape") { e.preventDefault(); shut(true); }
      else if (e.key === "Tab") { shut(false); }
      else if (e.key === " ") { e.preventDefault(); doc.activeElement.click(); }
    });
    items.forEach((a) => a.addEventListener("click", () => setTimeout(() => shut(true), 0)));
    doc.addEventListener("click", (e) => { if (!menu.hidden && !menu.contains(e.target) && e.target !== mb) shut(false); });
  }

  // Onglets de la ville (activation automatique, flèches qui bouclent, Début, Fin).
  const tablist = $('[role="tablist"]');
  if (tablist) {
    const tabs = $$('[role="tab"]', tablist);
    const select = (t, focus) => {
      tabs.forEach((x) => {
        const on = x === t;
        x.setAttribute("aria-selected", on ? "true" : "false");
        x.tabIndex = on ? 0 : -1;
        const p = doc.getElementById(x.getAttribute("aria-controls"));
        if (p) p.hidden = !on;
      });
      if (focus) t.focus();
      history.replaceState(null, "", t.getAttribute("href"));
    };
    tabs.forEach((t) => {
      t.tabIndex = t.getAttribute("aria-selected") === "true" ? 0 : -1;
      t.addEventListener("click", (e) => { e.preventDefault(); select(t, true); });
    });
    tablist.addEventListener("keydown", (e) => {
      const i = tabs.indexOf(doc.activeElement);
      if (i < 0) return;
      let j = -1;
      if (e.key === "ArrowRight") j = (i + 1) % tabs.length;
      else if (e.key === "ArrowLeft") j = (i - 1 + tabs.length) % tabs.length;
      else if (e.key === "Home") j = 0;
      else if (e.key === "End") j = tabs.length - 1;
      else if (e.key === " ") j = i;
      if (j >= 0) { e.preventDefault(); select(tabs[j], true); }
    });
  }

  // Retrait d'une proposition : dialogue de confirmation.
  const wd = $("#withdraw-dialog");
  if (wd) {
    const m = modal(wd);
    const field = $('input[name="id"]', wd);
    $$("[data-withdraw]").forEach((a) => {
      a.setAttribute("role", "button");
      a.setAttribute("aria-haspopup", "dialog");
      const openIt = (e) => { e.preventDefault(); field.value = a.dataset.withdraw; m.open(a, $('[data-testid="withdraw-cancel"]', wd)); };
      a.addEventListener("click", openIt);
      a.addEventListener("keydown", (e) => { if (e.key === " ") openIt(e); });
    });
    $('[data-testid="withdraw-cancel"]', wd).addEventListener("click", () => wd.close());
  }

  // Notification : le bouton la ferme sans recharger.
  const toast = $('[data-testid="toast"]');
  if (toast) {
    $('[data-testid="toast-close"]', toast).addEventListener("click", (e) => { e.preventDefault(); toast.hidden = true; });
  }
}

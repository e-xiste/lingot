// Amélioration progressive des composants (motifs APG) : sans ce module,
// chaque fonction marche par liens et formulaires.
export default function (host, data, lingot) {
  const d = document;
  const $ = (s, r = d) => r.querySelector(s);
  const $$ = (s, r = d) => Array.from(r.querySelectorAll(s));
  const tid = (t, r) => $(`[data-testid="${t}"]`, r);
  d.documentElement.classList.add("js");

  // Page 400 de Lingot (page < 1 avec la pagination numérotée) : le dire comme un filtre refusé.
  const bad = $('h1[data-lingot-status="400"]');
  if (bad && location.pathname === "/cities") {
    const p = d.createElement("p");
    p.className = "error";
    p.dataset.testid = "form-error";
    p.setAttribute("role", "alert");
    p.textContent = "Filtre invalide : la page est un entier à partir de 1.";
    bad.after(p);
  }
  const FOCUSABLE = 'a[href],button:not([disabled]),input:not([disabled]):not([type=hidden]),select,textarea,[tabindex]:not([tabindex="-1"])';

  // Dialogue modal : focus dedans, Tab piégé, Échap ferme et rend le focus.
  function modal(dlg, onClose) {
    let opener = null;
    dlg.addEventListener("keydown", (e) => {
      if (e.key !== "Tab") return;
      const f = $$(FOCUSABLE, dlg).filter((x) => x.offsetParent !== null || x === d.activeElement);
      if (!f.length) return;
      const first = f[0], last = f[f.length - 1];
      if (e.shiftKey && (d.activeElement === first || !dlg.contains(d.activeElement))) { e.preventDefault(); last.focus(); }
      else if (!e.shiftKey && (d.activeElement === last || !dlg.contains(d.activeElement))) { e.preventDefault(); first.focus(); }
    });
    dlg.addEventListener("cancel", (e) => { e.preventDefault(); close(); });
    function open(from) {
      opener = from || d.activeElement;
      dlg.showModal();
      const f = $$(FOCUSABLE, dlg)[0];
      if (f) f.focus();
    }
    function close() {
      if (dlg.open) dlg.close();
      if (onClose) onClose();
      if (opener) opener.focus();
    }
    return { open, close };
  }

  // Tiroir de navigation.
  const toggle = tid("nav-toggle"), drawer = tid("nav-drawer");
  if (toggle && drawer) {
    const m = modal(drawer, () => toggle.setAttribute("aria-expanded", "false"));
    toggle.addEventListener("click", () => { toggle.setAttribute("aria-expanded", "true"); m.open(toggle); });
    $(".drawer-close", drawer).addEventListener("click", () => m.close());
  }

  // Thème : appliqué tout de suite, retenu par l'action.
  const theme = tid("theme-select");
  if (theme) {
    theme.addEventListener("change", () => {
      d.documentElement.dataset.theme = theme.value;
      lingot.act("set_theme", { theme: theme.value }).catch(() => theme.form.submit());
    });
  }

  // Onglets : flèches qui bouclent, Début, Fin ; activation automatique.
  const tablist = $('[role="tablist"]');
  if (tablist) {
    const tabs = $$('[role="tab"]', tablist);
    const select = (t, focus) => {
      tabs.forEach((x) => {
        const on = x === t;
        x.setAttribute("aria-selected", on ? "true" : "false");
        x.tabIndex = on ? 0 : -1;
        d.getElementById(x.getAttribute("aria-controls")).hidden = !on;
      });
      if (focus) t.focus();
      history.replaceState(null, "", t.getAttribute("href"));
    };
    tabs.forEach((t, i) => {
      t.addEventListener("click", (e) => { e.preventDefault(); select(t, true); });
      t.addEventListener("keydown", (e) => {
        const n = tabs.length;
        const k = { ArrowRight: (i + 1) % n, ArrowLeft: (i - 1 + n) % n, Home: 0, End: n - 1 }[e.key];
        if (k === undefined) return;
        e.preventDefault();
        select(tabs[k], true);
      });
    });
  }

  // Menu d'export (Menu Button).
  const mb = tid("export-button"), menu = tid("export-menu");
  if (mb && menu) {
    const items = $$('[role="menuitem"]', menu);
    const open = (idx) => {
      menu.classList.add("open");
      mb.setAttribute("aria-expanded", "true");
      items[(idx + items.length) % items.length].focus();
    };
    const close = (focus) => {
      menu.classList.remove("open");
      mb.setAttribute("aria-expanded", "false");
      if (focus) mb.focus();
    };
    mb.addEventListener("click", () => (menu.classList.contains("open") ? close(true) : open(0)));
    mb.addEventListener("keydown", (e) => {
      if (e.key === "ArrowDown") { e.preventDefault(); open(0); }
      else if (e.key === "ArrowUp") { e.preventDefault(); open(-1); }
    });
    menu.addEventListener("keydown", (e) => {
      const i = items.indexOf(d.activeElement);
      if (e.key === "ArrowDown") { e.preventDefault(); items[(i + 1) % items.length].focus(); }
      else if (e.key === "ArrowUp") { e.preventDefault(); items[(i - 1 + items.length) % items.length].focus(); }
      else if (e.key === "Home") { e.preventDefault(); items[0].focus(); }
      else if (e.key === "End") { e.preventDefault(); items[items.length - 1].focus(); }
      else if (e.key === "Escape") { e.preventDefault(); close(true); }
      else if (e.key === "Tab") close(false);
      else if (e.key === " ") { e.preventDefault(); d.activeElement.click(); }
    });
    items.forEach((a) => a.addEventListener("click", () => close(false)));
    d.addEventListener("click", (e) => { if (!menu.contains(e.target) && e.target !== mb) close(false); });
  }

  // Infobulles : Échap masque.
  $$('[data-testid="abbr-number"]').forEach((a) => {
    a.addEventListener("keydown", (e) => { if (e.key === "Escape") a.classList.add("tip-off"); });
    const on = () => a.classList.remove("tip-off");
    a.addEventListener("mouseenter", on);
    a.addEventListener("focus", on);
  });
  d.addEventListener("keydown", (e) => {
    if (e.key === "Escape") $$('[data-testid="abbr-number"]').forEach((a) => a.matches(":hover") && a.classList.add("tip-off"));
  });

  // Notification : fermeture sur place.
  const toast = tid("toast");
  if (toast) {
    tid("toast-close", toast).addEventListener("click", (e) => { e.preventDefault(); toast.remove(); });
  }

  // Retrait : dialogue de confirmation.
  const wd = tid("withdraw-dialog");
  if (wd) {
    const m = modal(wd);
    $$('[data-testid="withdraw"]').forEach((b) => {
      b.setAttribute("role", "button");
      b.setAttribute("aria-haspopup", "dialog");
      b.addEventListener("click", (e) => { e.preventDefault(); $("#wd-cid").value = b.dataset.cid; m.open(b); });
      b.addEventListener("keydown", (e) => { if (e.key === " ") { e.preventDefault(); b.click(); } });
    });
    tid("withdraw-cancel", wd).addEventListener("click", () => m.close());
  }

  // Aller à (Combobox avec liste) : suggestions dès 2 caractères.
  const input = tid("goto-input"), list = tid("goto-listbox");
  if (input && list) {
    let active = -1, seq = 0, timer = 0;
    const opts = () => $$('[role="option"]', list);
    const show = (on) => { list.hidden = !on; input.setAttribute("aria-expanded", on ? "true" : "false"); if (!on) { active = -1; input.removeAttribute("aria-activedescendant"); } };
    const mark = (i) => {
      const o = opts();
      active = i;
      o.forEach((x, j) => x.setAttribute("aria-selected", j === i ? "true" : "false"));
      if (o[i]) { input.setAttribute("aria-activedescendant", o[i].id); o[i].scrollIntoView({ block: "nearest" }); }
    };
    const go = (o) => { location.href = "/cities/" + o.dataset.cityId; };
    const load = async () => {
      const q = input.value.trim();
      const mine = ++seq;
      if ([...q].length < 2) { show(false); list.textContent = ""; return; }
      try {
        const r = await fetch("/api/cities/suggest?q=" + encodeURIComponent(q), { headers: { Accept: "application/json" } });
        const j = await r.json();
        if (mine !== seq) return;
        list.textContent = "";
        (j.rows || []).forEach((c, i) => {
          const li = d.createElement("li");
          li.id = "goto-opt-" + i;
          li.setAttribute("role", "option");
          li.setAttribute("aria-selected", "false");
          li.dataset.testid = "goto-option";
          li.dataset.cityId = c.id;
          li.textContent = c.name + " (" + c.country + ")";
          li.addEventListener("mousedown", (e) => e.preventDefault());
          li.addEventListener("click", () => go(li));
          list.appendChild(li);
        });
        active = -1;
        show(list.children.length > 0);
      } catch (e) { show(false); }
    };
    input.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(load, 120); });
    input.addEventListener("keydown", (e) => {
      const o = opts();
      if (e.key === "ArrowDown") {
        e.preventDefault();
        if (list.hidden) { if (o.length) { show(true); mark(0); } else load(); }
        else mark((active + 1) % o.length);
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        if (!list.hidden && o.length) mark(active <= 0 ? o.length - 1 : active - 1);
      } else if (e.key === "Enter") {
        if (!list.hidden && o[active]) { e.preventDefault(); go(o[active]); }
      } else if (e.key === "Escape") {
        if (!list.hidden) { e.preventDefault(); show(false); }
      }
    });
    input.addEventListener("blur", () => setTimeout(() => show(false), 150));
  }
}

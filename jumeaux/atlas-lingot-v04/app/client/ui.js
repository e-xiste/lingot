// Comportements des composants (motifs APG). Le serveur rend l'état initial ;
// sans ce module, chaque commande reste un lien ou un formulaire.
export default function (host, data, lingot) {
  const $ = (s, r = document) => r.querySelector(s);
  const all = (s, r = document) => [...r.querySelectorAll(s)];

  // Dialogues modaux : le focus boucle dedans, Échap (natif) ferme, l'ouvreur reprend le focus.
  function open(dialog, opener, first) {
    if (dialog.open) return;
    dialog.showModal();
    (first || $("a, button", dialog)).focus();
    dialog.addEventListener("close", () => opener.focus(), { once: true });
  }
  for (const d of all("dialog")) {
    d.addEventListener("keydown", (e) => {
      if (e.key !== "Tab") return;
      const f = all("a[href], button, input:not([type=hidden])", d);
      const edge = e.shiftKey ? f[0] : f[f.length - 1];
      if (document.activeElement === edge || !d.contains(document.activeElement)) {
        e.preventDefault();
        (e.shiftKey ? f[f.length - 1] : f[0]).focus();
      }
    });
    d.addEventListener("click", (e) => {
      if (e.target === d || e.target.closest("[data-close]")) d.close();
    });
  }

  const drawer = $("#nav-drawer");
  const toggle = $(".nav-toggle");
  toggle.addEventListener("click", () => open(drawer, toggle));
  matchMedia("(min-width: 768px)").addEventListener("change", (e) => e.matches && drawer.close());

  const withdraw = $("#withdraw-dialog");
  if (withdraw) {
    document.addEventListener("click", (e) => {
      const b = e.target.closest("[data-withdraw]");
      if (!b) return;
      e.preventDefault();
      $("[name=correction_id]", withdraw).value = b.dataset.withdraw;
      open(withdraw, b, $("[data-close]", withdraw));
    });
  }

  // Onglets : activation automatique ; l'adresse suit, pour recharger ou partager.
  const tabs = all("[role=tab]");
  function select(tab, focus) {
    for (const t of tabs) {
      const on = t === tab;
      t.setAttribute("aria-selected", on);
      t.tabIndex = on ? 0 : -1;
      document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
    }
    if (focus) {
      tab.focus();
      history.replaceState(null, "", tab.href);
    }
  }
  if (tabs.length) {
    select(tabs.find((t) => t.getAttribute("aria-selected") === "true"));
    tabs.forEach((tab, i) => {
      tab.addEventListener("click", (e) => {
        if (e.ctrlKey || e.metaKey || e.shiftKey) return;
        e.preventDefault();
        select(tab, true);
      });
      tab.addEventListener("keydown", (e) => {
        const n = tabs.length;
        const to = { ArrowRight: (i + 1) % n, ArrowLeft: (i + n - 1) % n, Home: 0, End: n - 1 }[e.key];
        if (to !== undefined) select(tabs[to], true);
        else if (e.key === " ") select(tab, true);
        else return;
        e.preventDefault();
      });
    });
  }

  // Menu d'export.
  const button = $("#export-button");
  if (button) {
    const menu = $("#export-menu");
    const items = all("[role=menuitem]", menu);
    for (const it of items) it.tabIndex = -1;
    const show = (on, index) => {
      menu.hidden = !on;
      button.setAttribute("aria-expanded", on);
      if (on) items[index].focus();
    };
    button.addEventListener("click", () => show(menu.hidden, 0));
    button.addEventListener("keydown", (e) => {
      if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
      e.preventDefault();
      show(true, e.key === "ArrowUp" ? items.length - 1 : 0);
    });
    menu.addEventListener("keydown", (e) => {
      const i = items.indexOf(document.activeElement);
      const n = items.length;
      const to = { ArrowDown: (i + 1) % n, ArrowUp: (i + n - 1) % n, Home: 0, End: n - 1 }[e.key];
      if (to !== undefined) items[to].focus();
      else if (e.key === " ") items[i].click();
      else if (e.key === "Escape") { show(false); button.focus(); }
      else if (e.key === "Tab") return show(false);
      else if (e.key.length === 1) {
        const c = e.key.toLowerCase();
        const m = items.find((it) => it.textContent.trim().split(" ").pop().toLowerCase().startsWith(c));
        if (m) m.focus();
      } else return;
      e.preventDefault();
    });
    menu.addEventListener("click", () => { show(false); button.focus(); });
    document.addEventListener("click", (e) => {
      if (!e.target.closest("[data-menu]")) show(false);
    });
  }

  // Infobulle : Échap la masque jusqu'au prochain survol ou focus.
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") for (const t of all(".tip")) t.classList.add("off");
  });
  for (const t of all(".tip")) {
    for (const ev of ["mouseenter", "focusin"]) t.addEventListener(ev, () => t.classList.remove("off"));
  }

  const toast = $(".toast");
  if (toast) $("button", toast).addEventListener("click", () => { toast.remove(); $("#main").focus(); });

  // « Aller à » : suggestions dès 2 caractères, la plus récente demande l'emporte.
  const input = $("#goto-input");
  const list = $("#goto-listbox");
  const number = new Intl.NumberFormat("fr");
  let active = -1, timer = 0, request = null;
  const close = () => {
    clearTimeout(timer);
    request?.abort();
    list.hidden = true;
    list.replaceChildren();
    active = -1;
    input.setAttribute("aria-expanded", "false");
    input.removeAttribute("aria-activedescendant");
  };
  const go = (o) => { location.href = "/cities/" + o.dataset.cityId; };
  const mark = (i) => {
    const o = list.children;
    active = (i + o.length) % o.length;
    [...o].forEach((x, k) => x.setAttribute("aria-selected", k === active));
    input.setAttribute("aria-activedescendant", o[active].id);
    o[active].scrollIntoView({ block: "nearest" });
  };
  async function suggest() {
    request?.abort();
    request = new AbortController();
    try {
      const r = await fetch("/api/cities/suggest?q=" + encodeURIComponent(input.value.trim()), { signal: request.signal });
      if (!r.ok) return close();
      const { rows } = await r.json();
      if (!rows.length) return close();
      active = -1;
      input.removeAttribute("aria-activedescendant");
      list.replaceChildren(...rows.map((c, i) => {
        const o = document.createElement("li");
        o.id = "goto-" + i;
        o.role = "option";
        o.dataset.testid = "goto-option";
        o.dataset.cityId = c.id;
        o.setAttribute("aria-selected", "false");
        o.textContent = `${c.name}, ${c.country} (${number.format(c.population)})`;
        return o;
      }));
      list.hidden = false;
      input.setAttribute("aria-expanded", "true");
    } catch (e) {
      if (e.name !== "AbortError") close();
    }
  }
  input.addEventListener("input", () => {
    clearTimeout(timer);
    if ([...input.value.trim()].length < 2) return close();
    timer = setTimeout(suggest, 80);
  });
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape") { if (list.hidden) input.value = ""; close(); }
    else if (list.hidden) {
      if (e.key !== "ArrowDown" || [...input.value.trim()].length < 2) return;
      suggest();
    }
    else if (e.key === "ArrowDown") mark(active + 1);
    else if (e.key === "ArrowUp") mark(active < 0 ? -1 : active - 1);
    else if (e.key === "Enter" && active >= 0) go(list.children[active]);
    else return;
    e.preventDefault();
  });
  input.addEventListener("blur", close);
  list.addEventListener("mousedown", (e) => e.preventDefault());
  list.addEventListener("click", (e) => { const o = e.target.closest("li"); if (o) go(o); });

  const theme = $("#theme-select");
  theme.addEventListener("change", async () => {
    try {
      await lingot.act("set_theme", { theme: theme.value });
      document.documentElement.dataset.theme = theme.value;
    } catch {
      theme.form.requestSubmit();
    }
  });
}

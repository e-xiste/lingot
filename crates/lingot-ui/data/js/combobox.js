// Lingot, liste filtrée (`<select ui="select filter">`), 9 décembre 2026.
// D'après l'AutoComplete d'ExhaustiveUI (MIT : e-xiste, OpenNG, PrimeTek) et
// le motif « combobox » de l'APG du W3C (liste à complétion, sélection
// automatique : Tab et la sortie du champ acceptent l'option surlignée).
// Amélioration progressive : le <select> reste dans le formulaire, caché, et
// porte la valeur envoyée ; sans ce module, il marche seul.
let n = 0;
// Options rendues au plus : au-delà, une ligne dit combien restent.
const LIMIT = 100;
const fold = (s) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase().trim();
const el = (tag, cls) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  return e;
};
// Un `id` libre : jamais celui d'un élément de la page.
const free = (want) => {
  let id = want;
  while (document.getElementById(id)) id = "lingot-cb-" + ++n;
  return id;
};
// Le message du navigateur, dans sa langue, pour un choix hors de la liste.
const probe = el("select");
probe.required = true;
const PICK = probe.validationMessage || "Select an item in the list.";
const fire = (sel) => {
  sel.dispatchEvent(new Event("input", { bubbles: true }));
  sel.dispatchEvent(new Event("change", { bubbles: true }));
};
function enhance(sel) {
  if (sel.dataset.lingotFilter || sel.multiple || sel.size > 1) return;
  sel.dataset.lingotFilter = "1";
  const id = free("lingot-cb-" + ++n);
  const box = el("div", "ui-combobox");
  const input = el("input", "ui-inputtext ui-combobox-input");
  const list = el("ul", "ui-combobox-list");
  // Taille, variante et état du <select> passent au champ ; ses utilitaires
  // (largeur, marges) à la boîte.
  for (const c of sel.classList) {
    if (c === "ui-invalid" || c === "ui-variant-filled") input.classList.add(c);
    else if (c.startsWith("ui-select-") && c !== "ui-select-filter") input.classList.add(c.replace("ui-select-", "ui-inputtext-"));
    else if (!c.startsWith("ui-")) box.classList.add(c);
  }
  if (sel.classList.contains("ui-select-fluid")) box.classList.add("ui-combobox-fluid");
  input.type = "text";
  input.id = free(sel.id ? sel.id + "-filter" : id + "-input");
  input.autocomplete = "off";
  input.spellcheck = false;
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-autocomplete", "list");
  input.setAttribute("aria-expanded", "false");
  input.setAttribute("aria-controls", id);
  for (const a of ["aria-label", "aria-labelledby", "aria-describedby", "aria-invalid", "disabled"]) {
    if (sel.hasAttribute(a)) input.setAttribute(a, sel.getAttribute(a));
  }
  // `required` passe au champ visible ; un texte qui ne nomme aucune
  // option le rend invalide (`setCustomValidity`).
  input.required = sel.required;
  sel.required = false;
  // Nom : un <label> qui entoure le <select> entourerait aussi la liste, et
  // son texte changerait à chaque frappe ; le champ prend son texte d'avant.
  let name = sel.getAttribute("aria-label") || "";
  const label = sel.labels && sel.labels[0];
  if (label) {
    if (label.htmlFor) label.htmlFor = input.id;
    let text = label.textContent;
    if (label.contains(sel)) {
      const c = label.cloneNode(true);
      for (const x of c.querySelectorAll("select")) x.remove();
      text = c.textContent;
    }
    name = name || text.replace(/\s+/g, " ").trim();
    if (label.contains(sel) && name && !input.hasAttribute("aria-label") && !input.hasAttribute("aria-labelledby")) {
      input.setAttribute("aria-label", name);
    }
  }
  list.id = id;
  list.setAttribute("role", "listbox");
  if (sel.hasAttribute("aria-labelledby")) list.setAttribute("aria-labelledby", sel.getAttribute("aria-labelledby"));
  else if (name) list.setAttribute("aria-label", name);
  list.hidden = true;
  const empty = [...sel.options].find((o) => o.value === "");
  if (empty && empty.text) input.placeholder = empty.text;
  const items = [];
  for (const o of sel.options) {
    if (o.value === "") continue;
    const g = o.parentElement.tagName === "OPTGROUP" ? o.parentElement : null;
    items.push({ o, g, li: null, k: items.length, name: fold(o.text), key: fold(o.text + " " + (g ? g.label : "")) });
  }
  // Les nœuds naissent au premier affichage : une liste de 5 000 options
  // n'en crée que ce qu'elle montre.
  const node = (it) => {
    if (!it.li) {
      it.li = el("li", "ui-combobox-option");
      it.li.id = id + "-" + it.k;
      it.li.setAttribute("role", "option");
      it.li.textContent = it.o.text;
      if (it.o.disabled) it.li.setAttribute("aria-disabled", "true");
    }
    return it.li;
  };
  const groups = new Map();
  const group = (g) => {
    if (!groups.has(g)) {
      const li = el("li");
      const head = el("div", "ui-combobox-group");
      const ul = el("ul");
      li.setAttribute("role", "group");
      // Le titre est en capitales à l'écran ; le groupe garde son nom écrit.
      head.setAttribute("aria-hidden", "true");
      head.textContent = g.label;
      li.setAttribute("aria-label", g.label);
      ul.setAttribute("role", "none");
      li.append(head, ul);
      groups.set(g, { li, ul });
    }
    return groups.get(g);
  };
  const more = el("li", "ui-combobox-option ui-combobox-more");
  more.setAttribute("role", "option");
  more.setAttribute("aria-disabled", "true");
  let shown = [];
  let active = -1;
  // L'option surlignée l'a été par les flèches (et non par la frappe).
  let moved = false;
  const show = (open) => {
    list.hidden = !open;
    input.setAttribute("aria-expanded", String(open));
    if (!open) setActive(-1);
  };
  const usable = (i) => shown[i] && !shown[i].o.disabled;
  // De `from`, `far` options utilisables dans le sens `dir` (ou la dernière).
  const step = (from, dir, far) => {
    let best = from;
    for (let i = from + dir, k = 0; i >= 0 && i < shown.length; i += dir) {
      if (usable(i)) {
        best = i;
        if (++k >= far) break;
      }
    }
    return best;
  };
  const setActive = (i) => {
    if (active >= 0 && shown[active]) shown[active].li.removeAttribute("aria-selected");
    active = usable(i) ? i : -1;
    if (active < 0) return input.removeAttribute("aria-activedescendant");
    const li = shown[active].li;
    li.setAttribute("aria-selected", "true");
    input.setAttribute("aria-activedescendant", li.id);
    // Dans la liste seulement : la page ne défile pas.
    const top = li.offsetTop;
    if (top < list.scrollTop) list.scrollTop = top;
    else if (top + li.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = top + li.offsetHeight - list.clientHeight;
  };
  const render = (q) => {
    const f = fold(q);
    list.textContent = "";
    for (const g of groups.values()) g.ul.textContent = "";
    shown = [];
    active = -1;
    input.removeAttribute("aria-activedescendant");
    let total = 0;
    let cur;
    let into = list;
    for (const it of items) {
      if (f && !it.key.includes(f)) continue;
      if (++total > LIMIT) continue;
      if (it.g !== cur) {
        cur = it.g;
        into = cur ? group(cur).ul : list;
        if (cur) list.append(group(cur).li);
      }
      const li = node(it);
      li.removeAttribute("aria-selected");
      li.classList.toggle("ui-combobox-chosen", it.o.selected);
      into.append(li);
      shown.push(it);
    }
    if (total > shown.length) {
      more.textContent = "+" + (total - shown.length) + " …";
      list.append(more);
    }
    return shown.length;
  };
  const current = () => {
    const o = sel.options[sel.selectedIndex];
    return o && o.value !== "" ? o.text : "";
  };
  // L'option que nomme exactement le texte (casse et accents ignorés) ; le
  // choix courant d'abord, s'il porte ce nom (même nom dans deux groupes).
  const exact = (t) => {
    t = fold(t);
    if (!t) return null;
    const o = sel.options[sel.selectedIndex];
    return (o && o.value !== "" && fold(o.text) === t && items.find((it) => it.o === o)) || items.find((it) => !it.o.disabled && it.name === t) || null;
  };
  // Ce que valide Entrée, Tab ou la sortie du champ : l'option surlignée
  // aux flèches, sinon celle que le texte nomme, sinon la surlignée.
  const pick = () => {
    const a = !list.hidden && active >= 0 ? shown[active] : null;
    return (moved && a) || exact(input.value) || a;
  };
  const check = () => {
    const t = input.value;
    input.setCustomValidity(!t.trim() || t === current() || exact(t) ? "" : PICK);
  };
  const choose = (it) => {
    if (!it || it.o.disabled) return;
    const changed = !it.o.selected;
    it.o.selected = true;
    input.value = it.o.text;
    if (changed) fire(sel);
    show(false);
    check();
  };
  // Sortie du champ : un texte vide efface le choix (s'il y a une option
  // vide), un texte qui ne nomme rien reprend celui du choix.
  const settle = () => {
    const it = pick();
    if (it) return choose(it);
    show(false);
    if (!input.value.trim() && empty) {
      input.value = "";
      if (sel.value !== "") {
        empty.selected = true;
        fire(sel);
      }
    } else input.value = current();
    check();
  };
  const open = (to) => {
    if (render(input.value === current() ? "" : input.value) === 0) return show(false);
    show(true);
    moved = false;
    const chosen = shown.findIndex((it) => it.o.selected);
    if (to === "first") setActive(step(-1, 1, 1));
    else if (to === "last") setActive(step(shown.length, -1, 1));
    else if (to === "chosen") setActive(chosen >= 0 ? chosen : step(-1, 1, 1));
  };
  const sync = () => {
    input.value = current();
    check();
  };
  sync();
  input.addEventListener("input", () => {
    moved = false;
    check();
    if (render(input.value) === 0) return show(false);
    show(true);
    const e = exact(input.value);
    setActive(e && shown.includes(e) ? shown.indexOf(e) : step(-1, 1, 1));
  });
  input.addEventListener("keydown", (e) => {
    // Pendant une composition (IME), les touches sont à l'IME.
    if (e.isComposing || e.keyCode === 229) return;
    const isOpen = !list.hidden;
    const go = (i) => {
      e.preventDefault();
      moved = true;
      setActive(i);
    };
    switch (e.key) {
      case "ArrowDown":
        if (!isOpen) {
          e.preventDefault();
          open(e.altKey ? "" : "chosen");
        } else if (!e.altKey) go(step(active, 1, 1));
        break;
      case "ArrowUp":
        if (!isOpen) {
          e.preventDefault();
          open("last");
        } else if (e.altKey) {
          e.preventDefault();
          settle();
        } else go(active < 0 ? step(shown.length, -1, 1) : step(active, -1, 1));
        break;
      case "PageDown":
      case "PageUp":
        if (isOpen) go(e.key === "PageDown" ? step(active, 1, 10) : step(active < 0 ? shown.length : active, -1, 10));
        break;
      case "Enter":
        if (isOpen && active >= 0) {
          e.preventDefault();
          choose(pick());
        }
        break;
      case "Escape":
        if (isOpen) {
          e.preventDefault();
          show(false);
        } else if (input.value) {
          e.preventDefault();
          input.value = "";
          check();
        }
        break;
      case "Tab":
        settle();
        break;
    }
  });
  // Un clic du pointeur sur le champ ouvre ou ferme la liste ; pas celui
  // qu'un <label> transmet au champ.
  let pressed = false;
  input.addEventListener("pointerdown", () => (pressed = true));
  input.addEventListener("click", () => {
    if (!pressed) return;
    pressed = false;
    if (list.hidden) open("chosen");
    else show(false);
  });
  input.addEventListener("blur", () => {
    pressed = false;
    if (!list.hidden || input.value !== current()) settle();
  });
  list.addEventListener("mousedown", (e) => e.preventDefault());
  list.addEventListener("click", (e) => {
    // Le <label> qui entoure la liste ne transmet pas ce clic au champ.
    e.preventDefault();
    const li = e.target.closest("[role=option]");
    const it = li && shown.find((x) => x.li === li);
    if (it) choose(it);
  });
  // Le navigateur restaure le <select> au retour arrière (sans bfcache) :
  // le champ le suit, comme après `reset` ou un changement venu d'ailleurs.
  addEventListener("pageshow", sync);
  sel.addEventListener("change", sync);
  if (sel.form) {
    sel.form.addEventListener("reset", () => setTimeout(sync));
    sel.form.addEventListener("submit", () => {
      if (input.value === current()) return;
      const it = exact(input.value);
      if (it) choose(it);
      else if (empty && !input.value.trim()) empty.selected = true;
    });
  }
  box.append(input, list);
  sel.before(box);
  sel.hidden = true;
  sel.tabIndex = -1;
}
const all = (root) => root.querySelectorAll("select.ui-select-filter").forEach(enhance);
all(document);
// Un formulaire `ui="form"` rendu de nouveau par le serveur.
document.addEventListener("lingot:swap", (e) => all(e.target));

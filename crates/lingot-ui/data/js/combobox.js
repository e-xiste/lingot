// Lingot, liste filtrée (`<select ui="select filter">`), 9 décembre 2026.
// D'après l'AutoComplete d'ExhaustiveUI (MIT : e-xiste, OpenNG, PrimeTek) et
// le motif « combobox » de l'APG du W3C (liste, sélection automatique).
// Amélioration progressive : le <select> reste dans le formulaire, caché, et
// porte la valeur envoyée ; sans ce module, il marche seul.
let n = 0;
const fold = (s) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
const el = (tag, cls) => {
  const e = document.createElement(tag);
  e.className = cls;
  return e;
};
function enhance(sel) {
  if (sel.dataset.lingotFilter) return;
  sel.dataset.lingotFilter = "1";
  const id = "ui-cb-" + ++n;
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
  input.id = sel.id ? sel.id + "-filter" : id + "-input";
  input.autocomplete = "off";
  input.spellcheck = false;
  input.setAttribute("role", "combobox");
  input.setAttribute("aria-autocomplete", "list");
  input.setAttribute("aria-expanded", "false");
  input.setAttribute("aria-controls", id);
  for (const a of ["aria-label", "aria-labelledby", "aria-describedby", "aria-invalid", "required", "disabled"]) {
    if (sel.hasAttribute(a)) input.setAttribute(a, sel.getAttribute(a));
  }
  const label = sel.labels && sel.labels[0];
  if (label) {
    // Le libellé nomme désormais le champ de saisie.
    label.htmlFor = input.id;
  }
  list.id = id;
  list.setAttribute("role", "listbox");
  list.hidden = true;
  const empty = sel.querySelector("option[value='']");
  if (empty && empty.textContent.trim()) input.placeholder = empty.textContent.trim();
  const items = [];
  for (const o of sel.options) {
    if (o.value === "" ) continue;
    const li = el("li", "ui-combobox-option");
    li.id = id + "-" + items.length;
    li.setAttribute("role", "option");
    li.textContent = o.textContent;
    if (o.disabled) li.setAttribute("aria-disabled", "true");
    const g = o.parentElement.tagName === "OPTGROUP" ? o.parentElement.label : "";
    items.push({ li, o, g, key: fold(o.textContent + " " + g) });
  }
  let shown = [];
  let active = -1;
  const show = (open) => {
    list.hidden = !open;
    input.setAttribute("aria-expanded", String(open));
    if (!open) setActive(-1);
  };
  const setActive = (i) => {
    if (active >= 0 && shown[active]) shown[active].li.removeAttribute("aria-selected");
    active = i;
    if (i < 0 || !shown[i]) {
      input.removeAttribute("aria-activedescendant");
      return;
    }
    shown[i].li.setAttribute("aria-selected", "true");
    input.setAttribute("aria-activedescendant", shown[i].li.id);
    shown[i].li.scrollIntoView({ block: "nearest" });
  };
  const render = (q) => {
    const f = fold(q.trim());
    list.textContent = "";
    shown = [];
    let group = null;
    for (const it of items) {
      if (f && !it.key.includes(f)) continue;
      if (it.g && it.g !== group) {
        const h = el("li", "ui-combobox-group");
        h.setAttribute("role", "presentation");
        h.textContent = it.g;
        list.append(h);
      }
      group = it.g;
      it.li.classList.toggle("ui-combobox-chosen", it.o.selected && sel.value !== "");
      list.append(it.li);
      shown.push(it);
    }
    active = -1;
    input.removeAttribute("aria-activedescendant");
    return shown.length;
  };
  const current = () => {
    const o = sel.options[sel.selectedIndex];
    return o && o.value !== "" ? o.textContent : "";
  };
  const choose = (it) => {
    if (!it || it.o.disabled) return;
    sel.value = it.o.value;
    input.value = it.o.textContent;
    sel.dispatchEvent(new Event("input", { bubbles: true }));
    sel.dispatchEvent(new Event("change", { bubbles: true }));
    show(false);
  };
  const open = (moveTo) => {
    if (render(input.value === current() ? "" : input.value) === 0) return show(false);
    show(true);
    if (moveTo === "first") setActive(0);
    else if (moveTo === "last") setActive(shown.length - 1);
    else if (moveTo === "chosen") setActive(Math.max(0, shown.findIndex((it) => it.o.selected)));
  };
  input.value = current();
  input.addEventListener("input", () => {
    if (render(input.value) === 0) return show(false);
    show(true);
    setActive(0);
  });
  input.addEventListener("keydown", (e) => {
    const isOpen = !list.hidden;
    switch (e.key) {
      case "ArrowDown":
        e.preventDefault();
        if (!isOpen) open(e.altKey ? "" : "chosen");
        else if (!e.altKey) setActive(Math.min(active + 1, shown.length - 1));
        break;
      case "ArrowUp":
        e.preventDefault();
        if (!isOpen) open("last");
        else if (e.altKey) show(false);
        else setActive(Math.max(active - 1, 0));
        break;
      case "Enter":
        if (isOpen && active >= 0) {
          e.preventDefault();
          choose(shown[active]);
        }
        break;
      case "Escape":
        if (isOpen) {
          e.preventDefault();
          show(false);
        } else if (input.value) {
          e.preventDefault();
          input.value = "";
          if (empty) {
            sel.value = "";
            sel.dispatchEvent(new Event("change", { bubbles: true }));
          }
        }
        break;
      case "PageDown":
      case "PageUp":
        if (isOpen) {
          e.preventDefault();
          setActive(e.key === "PageDown" ? Math.min(active + 10, shown.length - 1) : Math.max(active - 10, 0));
        }
        break;
      case "Tab":
        show(false);
        break;
    }
  });
  input.addEventListener("click", () => (list.hidden ? open("chosen") : show(false)));
  input.addEventListener("blur", () => {
    show(false);
    // Un texte qui ne nomme aucune option reprend celui de la valeur.
    if (input.value !== current()) input.value = empty && !input.value ? "" : current();
    if (!input.value && empty && sel.value !== "") {
      sel.value = "";
      sel.dispatchEvent(new Event("change", { bubbles: true }));
    }
  });
  list.addEventListener("mousedown", (e) => e.preventDefault());
  list.addEventListener("click", (e) => {
    const li = e.target.closest("[role=option]");
    if (li) choose(shown.find((it) => it.li === li));
  });
  // `required` passe au champ visible : un <select> caché ne peut pas
  // montrer son message.
  if (sel.required) sel.required = false;
  if (sel.form) {
    sel.form.addEventListener("reset", () => setTimeout(() => (input.value = current())));
    sel.form.addEventListener("submit", () => {
      if (input.value === current()) return;
      const exact = items.find((it) => fold(it.o.textContent) === fold(input.value.trim()));
      if (exact) choose(exact);
      else input.value = current();
    });
  }
  box.append(input, list);
  sel.before(box);
  sel.hidden = true;
  sel.tabIndex = -1;
}
for (const sel of document.querySelectorAll("select.ui-select-filter")) enhance(sel);

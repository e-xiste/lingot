// Lingot, sélecteurs (interface riche, tranche 3, 10 décembre 2026).
// `<select multiple ui="multiselect">` : choix multiple filtrable, motif
// « combobox » de l'APG du W3C avec une liste à sélection multiple, et les
// choix en étiquettes retirables. `<select ui="reference vue">` : une ligne
// d'une autre table, cherchée à la frappe par une vue de l'application
// (`GET /_lingot/ui/reference/<vue>?q=`), sous sa règle d'accès.
// Amélioration progressive : le <select> reste dans le formulaire, caché, et
// porte ce qui est envoyé ; sans ce module, il marche seul.
let n = 0;
const LIMIT = 100;
const fold = (s) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase().trim();
const el = (tag, cls) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  return e;
};
const free = (want) => {
  let id = want;
  while (document.getElementById(id)) id = "lingot-pk-" + ++n;
  return id;
};
const fire = (sel) => {
  sel.dispatchEvent(new Event("input", { bubbles: true }));
  sel.dispatchEvent(new Event("change", { bubbles: true }));
};
const probe = el("select");
probe.required = true;
const PICK = probe.validationMessage || "Select an item in the list.";
function enhance(sel) {
  if (sel.dataset.lingotPicker) return;
  sel.dataset.lingotPicker = "1";
  const multi = sel.multiple;
  const view = sel.dataset.reference;
  // Textes de l'application (E0518) : « Retirer|Aucun|Un|# » pour le choix
  // multiple, « Aucun|Un|#|Échec » pour la référence.
  const t = ((multi ? sel.dataset.multiselectLabels : sel.dataset.referenceLabels) || "").split("|");
  const [remove, none, one, many, failed] = multi ? t : ["", ...t];
  const id = free("lingot-pk-" + ++n);
  const box = el("div", "ui-picker-box");
  const input = el("input", "ui-inputtext ui-picker-input");
  const list = el("ul", "ui-picker-list");
  const status = el("div", "ui-picker-status");
  status.setAttribute("role", "status");
  for (const c of sel.classList) {
    if (c === "ui-invalid" || c === "ui-variant-filled") input.classList.add(c);
    else if (/^ui-select-(sm|lg|fluid)$/.test(c)) input.classList.add(c.replace("ui-select-", "ui-inputtext-"));
    else if (!c.startsWith("ui-")) box.classList.add(c);
  }
  if (sel.classList.contains("ui-select-fluid")) box.classList.add("ui-picker-fluid");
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
  const required = sel.required;
  sel.required = false;
  input.required = required && !multi;
  // Nom : celui du <select>, sans le texte des options.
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
  if (multi) list.setAttribute("aria-multiselectable", "true");
  if (sel.hasAttribute("aria-labelledby")) list.setAttribute("aria-labelledby", sel.getAttribute("aria-labelledby"));
  else if (name) list.setAttribute("aria-label", name);
  list.hidden = true;
  const empty = [...sel.options].find((o) => o.value === "");
  if (empty && empty.text) input.placeholder = empty.text;
  const items = [];
  if (multi) for (const o of sel.options) if (o.value !== "") items.push({ o, text: o.text, key: fold(o.text), off: o.disabled });
  let shown = [];
  let active = -1;
  let moved = false;
  const node = (it) => {
    if (!it.li) {
      it.li = el("li", "ui-picker-option");
      it.li.id = id + "-" + ++n;
      it.li.setAttribute("role", "option");
      it.li.textContent = it.text;
      if (it.off) it.li.setAttribute("aria-disabled", "true");
    }
    if (multi) it.li.setAttribute("aria-selected", String(it.o.selected));
    return it.li;
  };
  const setActive = (i) => {
    const old = shown[active];
    if (old) {
      old.li.classList.remove("ui-picker-active");
      if (!multi) old.li.removeAttribute("aria-selected");
    }
    active = shown[i] && !shown[i].off ? i : -1;
    if (active < 0) return input.removeAttribute("aria-activedescendant");
    const li = shown[active].li;
    li.classList.add("ui-picker-active");
    if (!multi) li.setAttribute("aria-selected", "true");
    input.setAttribute("aria-activedescendant", li.id);
    const top = li.offsetTop;
    if (top < list.scrollTop) list.scrollTop = top;
    else if (top + li.offsetHeight > list.scrollTop + list.clientHeight) list.scrollTop = top + li.offsetHeight - list.clientHeight;
  };
  const show = (open) => {
    list.hidden = !open;
    input.setAttribute("aria-expanded", String(open));
    if (!open) setActive(-1);
  };
  const fill = (found) => {
    list.textContent = "";
    active = -1;
    input.removeAttribute("aria-activedescendant");
    shown = found.slice(0, LIMIT);
    for (const it of shown) list.append(node(it));
    return found.length;
  };
  // Le nombre de résultats, dit une fois la frappe posée.
  let said;
  const say = (k) => {
    clearTimeout(said);
    said = setTimeout(() => (status.textContent = k === 0 ? none : k === 1 ? one : (many || "").replace("#", k)), 300);
  };
  const step = (dir, far) => {
    const from = active < 0 && dir < 0 ? shown.length : active;
    let best = active;
    for (let i = from + dir, k = 0; i >= 0 && i < shown.length; i += dir) {
      if (!shown[i].off) {
        best = i;
        if (++k >= far) break;
      }
    }
    return best < 0 && dir > 0 ? shown.findIndex((s) => !s.off) : best;
  };
  const current = () => {
    const o = sel.options[sel.selectedIndex];
    return o && o.value !== "" ? o.text : "";
  };
  const check = () =>
    input.setCustomValidity(
      multi ? (required && !sel.selectedOptions.length ? PICK : "") : !input.value.trim() || input.value === current() ? "" : PICK,
    );
  let chips;
  const chipsOf = () => {
    chips.textContent = "";
    for (const it of items) {
      if (!it.o.selected) continue;
      const li = el("li", "ui-picker-chip");
      const s = el("span");
      const b = el("button", "ui-picker-remove");
      s.textContent = it.text;
      b.type = "button";
      b.disabled = sel.disabled;
      b.setAttribute("aria-label", remove + " " + it.text);
      b.item = it;
      li.append(s, b);
      chips.append(li);
    }
    chips.hidden = !chips.children.length;
  };
  const sync = () => {
    if (multi) {
      chipsOf();
      shown.forEach(node);
    } else input.value = current();
    check();
  };
  const toggle = (it, on = !it.o.selected) => {
    if (!it || it.off) return;
    it.o.selected = on;
    fire(sel);
  };
  const drop = (b, to) => {
    const bs = [...chips.querySelectorAll("button")];
    const i = bs.indexOf(b);
    toggle(b.item, false);
    const next = chips.querySelectorAll("button");
    (to || next[i] || next[i - 1] || input).focus();
  };
  const choose = (it) => {
    if (!it) return;
    let o = [...sel.options].find((x) => x.value === it.value);
    if (!o) sel.add((o = new Option(it.text, it.value)));
    const changed = !o.selected;
    o.selected = true;
    input.value = o.text;
    if (changed) fire(sel);
    show(false);
    check();
  };
  const filter = () => {
    const f = fold(input.value);
    return fill(items.filter((it) => !f || it.key.includes(f)));
  };
  let ctl;
  let wait;
  const stop = () => {
    clearTimeout(wait);
    if (ctl) ctl.abort();
  };
  const search = () => {
    stop();
    const q = input.value.trim();
    if (q.length < 2 || input.value === current()) return show(false);
    wait = setTimeout(async () => {
      ctl = new AbortController();
      try {
        const r = await fetch("/_lingot/ui/reference/" + view + "?q=" + encodeURIComponent(q), {
          headers: { "X-Lingot-Reference": "1" },
          signal: ctl.signal,
        });
        if (!r.ok) throw r.status;
        if (document.activeElement != input) return;
        const k = fill((await r.json()).map((x) => ({ value: String(x.id), text: x.label })));
        moved = false;
        show(k > 0);
        setActive(0);
        say(k);
      } catch (e) {
        if (e && e.name === "AbortError") return;
        show(false);
        status.textContent = failed || "";
      }
    }, 200);
  };
  // Tab et la sortie du champ (référence) : l'option choisie aux flèches,
  // sinon celle que le texte nomme, sinon le choix d'avant ; un texte vide
  // efface le choix s'il y a une option vide.
  const settle = () => {
    if (multi) return show(false);
    stop();
    const t = fold(input.value);
    const it = (!list.hidden && moved && shown[active]) || (t && shown.find((s) => fold(s.text) === t));
    if (it) return choose(it);
    show(false);
    if (!t && empty) {
      input.value = "";
      if (sel.value !== "") {
        empty.selected = true;
        fire(sel);
      }
    } else input.value = current();
    check();
  };
  const open = () => {
    if (!multi) return search();
    const k = filter();
    show(k > 0);
    moved = false;
    setActive(step(1, 1));
  };
  input.addEventListener("input", () => {
    moved = false;
    check();
    if (!multi) return search();
    const k = filter();
    show(k > 0);
    setActive(step(1, 1));
    say(k);
  });
  input.addEventListener("keydown", (e) => {
    if (e.isComposing || e.keyCode === 229) return;
    const isOpen = !list.hidden;
    const go = (i) => {
      e.preventDefault();
      moved = true;
      setActive(i);
    };
    const rtl = getComputedStyle(box).direction === "rtl";
    switch (e.key) {
      case "ArrowDown":
        if (!isOpen) {
          e.preventDefault();
          open();
        } else if (!e.altKey) go(step(1, 1));
        break;
      case "ArrowUp":
        if (isOpen && e.altKey) {
          e.preventDefault();
          settle();
        } else if (isOpen) go(step(-1, 1));
        break;
      case "PageDown":
      case "PageUp":
        if (isOpen) go(step(e.key === "PageDown" ? 1 : -1, 10));
        break;
      case "Enter":
        if (isOpen && active >= 0) {
          e.preventDefault();
          if (multi) toggle(shown[active]);
          else choose(shown[active]);
        }
        break;
      case "Escape":
        if (isOpen) {
          e.preventDefault();
          show(false);
        } else if (input.value) {
          e.preventDefault();
          input.value = multi ? "" : current() === input.value ? "" : current();
          check();
        }
        break;
      case "Backspace":
        if (multi && !input.value && chips.lastElementChild) {
          e.preventDefault();
          drop(chips.lastElementChild.lastChild, input);
        }
        break;
      case rtl ? "ArrowRight" : "ArrowLeft":
        if (multi && !input.selectionStart && !input.selectionEnd && chips.lastElementChild) {
          e.preventDefault();
          chips.lastElementChild.lastChild.focus();
        }
        break;
      case "Tab":
        settle();
        break;
    }
  });
  let pressed = false;
  input.addEventListener("pointerdown", () => (pressed = true));
  input.addEventListener("click", () => {
    if (!pressed) return;
    pressed = false;
    if (list.hidden) open();
    else show(false);
  });
  input.addEventListener("blur", () => {
    pressed = false;
    if (!list.hidden || (!multi && input.value !== current())) settle();
  });
  list.addEventListener("mousedown", (e) => e.preventDefault());
  list.addEventListener("click", (e) => {
    e.preventDefault();
    const it = shown.find((x) => x.li === e.target.closest("[role=option]"));
    if (multi) toggle(it);
    else choose(it);
  });
  addEventListener("pageshow", sync);
  sel.addEventListener("change", sync);
  if (sel.form) {
    sel.form.addEventListener("reset", () => setTimeout(sync));
    sel.form.addEventListener("submit", () => !multi && input.value !== current() && settle());
  }
  if (multi) {
    chips = el("ul", "ui-picker-chips");
    if (name) chips.setAttribute("aria-label", name);
    chips.addEventListener("click", (e) => {
      const b = e.target.closest("button");
      if (b) drop(b);
    });
    chips.addEventListener("keydown", (e) => {
      const b = e.target.closest("button");
      if (!b) return;
      const bs = [...chips.querySelectorAll("button")];
      const i = bs.indexOf(b);
      const back = getComputedStyle(box).direction === "rtl" ? "ArrowRight" : "ArrowLeft";
      if (e.key === "Backspace" || e.key === "Delete") drop(b);
      else if (e.key === back) bs[Math.max(i - 1, 0)].focus();
      else if (e.key === (back === "ArrowLeft" ? "ArrowRight" : "ArrowLeft")) (bs[i + 1] || input).focus();
      else return;
      e.preventDefault();
    });
    box.append(chips);
  }
  box.append(input, list, status);
  sync();
  sel.before(box);
  sel.hidden = true;
  sel.tabIndex = -1;
}
const all = (root) => root.querySelectorAll("select.ui-picker").forEach(enhance);
all(document);
// Un formulaire `ui="form"` rendu de nouveau par le serveur.
document.addEventListener("lingot:swap", (e) => all(e.target));

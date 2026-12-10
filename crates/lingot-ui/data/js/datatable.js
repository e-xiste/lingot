// Lingot, `ui="datatable editable"` (APG Data Grid) : une cellule, un `ui="form"`.
const F = "input:not([type=hidden]):not([type=submit]):not([type=button]),select,textarea";
const A = "a[href],button,input,select,textarea";
const form = (c) => c.querySelector(":scope>form.ui-form");
const field = (c) => form(c)?.querySelector(F);
const on = (c) => c.classList.contains("ui-datatable-editing");
const grid = (c) => c?.closest("table.ui-datatable-editable");
const all = (g) => [...g.rows].map((r) => [...r.cells]);
const tick = (x) => /^(checkbox|radio)$/.test(x?.type);
// Sans champ : le seul lien ou bouton.
const target = (c) => {
  if (field(c)) return c;
  const f = c.querySelectorAll(A);
  return f.length === 1 ? f[0] : c;
};
const sent = new WeakMap();
// n° 57, M1 : une ligne envoie une cellule à la fois.
const wait = new Map();
const busy = (r) => r.querySelector("form[aria-busy=true]");
const shown = (x) => (tick(x) ? x.defaultChecked : (x.options ? x.value : x.defaultValue).trim());
function next(r) {
  if (busy(r)) return;
  for (const [c, a] of wait) if (c.parentElement === r && (wait.delete(c), save(c, a))) return;
}

function prep(g) {
  g.setAttribute("role", "grid");
  let first, cur;
  for (const c of all(g).flat()) {
    if (field(c)) for (const b of form(c).querySelectorAll("button,[type=submit]")) b.hidden = true;
    else if (c.tagName === "TD") c.setAttribute("aria-readonly", "true");
    for (const e of c.querySelectorAll(A)) e.tabIndex = -1;
    c.tabIndex = -1;
    if (c.dataset.on) cur = c;
    first ||= c.tagName === "TD" && c;
  }
  roam(g, cur || first);
}

// Un arrêt de tabulation : la cellule active.
function roam(g, c) {
  if (!c) return;
  for (const e of g.querySelectorAll("[data-on]")) delete e.dataset.on;
  for (const e of g.querySelectorAll("[tabindex='0']")) e.tabIndex = -1;
  c.dataset.on = 1;
  target(c).tabIndex = 0;
}

function go(c) {
  roam(grid(c), c);
  target(c).focus();
}

function move(c, dr, dc, to) {
  const rows = all(grid(c));
  const r = rows.findIndex((x) => x.includes(c));
  const i = to === "row" ? r : to ? (dr < 0 ? 0 : rows.length - 1) : Math.max(0, Math.min(rows.length - 1, r + dr));
  const row = rows[i];
  const k = to ? (dc < 0 ? 0 : row.length - 1) : Math.max(0, Math.min(row.length - 1, rows[r].indexOf(c) + dc));
  if (row[k]) go(row[k]);
}

function edit(c, all) {
  const x = field(c);
  if (!x) return;
  c.classList.add("ui-datatable-editing");
  x.tabIndex = 0;
  if (document.activeElement !== x) x.focus();
  if (all) x.select?.();
}

const changed = (x) =>
  tick(x) ? x.checked !== x.defaultChecked : x.options ? [...x.options].some((o) => o.selected !== o.defaultSelected) : x.value !== x.defaultValue;

function save(c, after) {
  const f = form(c);
  const x = field(c);
  if (!x || !f.isConnected || !changed(x)) return false;
  if (busy(c.parentElement)) return f.ariaBusy || wait.set(c, after), true;
  const h = {};
  for (const i of f.querySelectorAll("[type=hidden][name]")) h[i.name] = i.value;
  sent.set(c, { h, after, v: tick(x) ? x.checked : x.value.trim() });
  f.requestSubmit();
  return true;
}

function cancel(c) {
  const x = field(c);
  if (tick(x)) x.checked = x.defaultChecked;
  else if (x.options) for (const o of x.options) o.selected = o.defaultSelected;
  else x.value = x.defaultValue;
  for (const a of ["aria-invalid", "aria-describedby"]) x.removeAttribute(a);
  x.classList.remove("ui-invalid");
  for (const m of c.querySelectorAll(".ui-error")) m.hidden = true;
  const a = form(c).querySelector(":scope>.ui-form-alert");
  if (a) a.textContent = "";
}

function leave(c) {
  c.classList.remove("ui-datatable-editing");
  go(c);
}

document.addEventListener("keydown", (e) => {
  const c = e.target.closest?.("td,th");
  const g = grid(c);
  const k = e.key;
  if (!g || e.altKey) return;
  if (on(c)) {
    if (k === "Escape") cancel(c), leave(c);
    else if (k === "Enter" && !e.shiftKey) save(c, c) || leave(c);
    else if (k === "Tab") {
      const cs = all(g).flat();
      const to = cs[cs.indexOf(c) + (e.shiftKey ? -1 : 1)];
      if (!to) return save(c);
      save(c, to);
      c.classList.remove("ui-datatable-editing");
      go(to);
    } else return;
    return e.preventDefault();
  }
  const x = field(c);
  const ctrl = e.ctrlKey || e.metaKey;
  const d = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1], PageUp: [-5, 0], PageDown: [5, 0] }[k];
  if (d) move(c, d[0], d[1] * (getComputedStyle(g).direction === "rtl" ? -1 : 1));
  else if (k === "Home" || k === "End") move(c, k === "Home" ? -1 : 1, k === "Home" ? -1 : 1, ctrl ? "grid" : "row");
  else if (x && (k === "Enter" || k === "F2")) edit(c);
  else if (x && k === " " && tick(x)) x.click(), save(c, c);
  else return x && k.length === 1 && !ctrl && k !== " " && !tick(x) && edit(c, 1);
  e.preventDefault();
});

// Focus dans le champ : édition.
document.addEventListener("focusin", (e) => {
  const c = e.target.closest?.("td,th");
  if (!grid(c)) return;
  roam(grid(c), c);
  if (field(c) === e.target && !on(c)) edit(c);
});
// Sortie : enregistré.
document.addEventListener("focusout", (e) => {
  const c = e.target.closest?.("td,th");
  if (!grid(c) || !on(c) || c.contains(e.relatedTarget)) return;
  c.classList.remove("ui-datatable-editing");
  field(c).tabIndex = -1;
  save(c);
});

// Succès : la version passe à la ligne, sauf d'une autre (n° 57, G2).
document.addEventListener("lingot:swap", (e) => {
  const f = e.target;
  const c = f.parentElement;
  const g = grid(c);
  if (!g || form(c) !== f) return;
  const s = sent.get(c) || {};
  sent.delete(c);
  const code = e.detail || 200;
  if (code < 400 && s.v != null && shown(field(c)) !== s.v) return location.reload();
  if (code < 400)
    for (const h of f.querySelectorAll("[type=hidden][name]")) {
      const old = s.h?.[h.name];
      if (old != null && old !== h.value)
        for (const o of c.parentElement.querySelectorAll(`form [type=hidden][name="${CSS.escape(h.name)}"]`)) if (o.value === old) o.value = h.value;
    }
  else if (!f.querySelector("[aria-invalid=true]")) {
    const d = f.dataset;
    f.querySelector(":scope>.ui-form-alert").textContent = (code === 409 && d.formConflict) || (code === 404 && d.formGone) || d.formFailed;
  }
  prep(g);
  setTimeout(() => {
    next(c.parentElement);
    const a = document.activeElement;
    const o = a.closest?.("td,th");
    if ((a !== document.body && !g.contains(a)) || (o && o !== c && on(o))) return;
    if (code >= 400) edit(c);
    else if (s.after?.isConnected) c.classList.remove("ui-datatable-editing"), go(s.after);
    else if (c.contains(a)) leave(c);
  });
});

// Envoi fini sans fragment : la file repart.
new MutationObserver((m) => m.forEach(({ target: t }) => t.isConnected && grid(t) && next(t.closest("tr")))).observe(document, { attributeFilter: ["aria-busy"], subtree: true });

document.querySelectorAll("table.ui-datatable-editable").forEach(prep);

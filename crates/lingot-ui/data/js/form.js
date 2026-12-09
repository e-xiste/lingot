// Lingot, formulaire sans rechargement (`ui="form"`) et sauvegarde
// automatique (`ui="form autosave"`), 9 décembre 2026.
// Amélioration progressive : sans ce module, le formulaire se poste et la
// page revient (303). Avec lui, l'envoi passe par `fetch` (en-tête
// `X-Lingot-Form`) ; Lingot répond où aller, puis rend la même page, coupée à
// ce formulaire, aux zones `lingot-live` et aux notifications. Les textes
// viennent de l'application (`data-form-*`), les messages des champs de son
// gabarit (`ui="error"`), les règles de l'action (`data-rules`).
const H = "X-Lingot-Form";
const here = () => location.pathname + location.search;
const kin = (f) => [...document.querySelectorAll("form")].filter((g) => g.getAttribute("action") === f.getAttribute("action"));
const tag = (f) => f.getAttribute("action").slice(9) + " " + (kin(f).indexOf(f) + 1);
const auto = (f) => f.classList.contains("ui-form-autosave");
const ours = (f) => f && f.classList && f.classList.contains("ui-form");
const states = new WeakMap();
const st = (f) => states.get(f) || (states.set(f, {}), states.get(f));
const seen = new WeakMap();
let n = 0;
let said;
const el = (t, cls, role) => {
  const e = document.createElement(t);
  e.className = cls;
  if (role) e.setAttribute("role", role);
  return e;
};
const status = (f) => f.querySelector(":scope > .ui-form-status");
const alarm = (f) => f.querySelector(":scope > .ui-form-alert");

function init(f) {
  if (!status(f)) f.append(el("p", "ui-form-status", "status"), el("p", "ui-form-alert", "alert"));
  for (const x of f.querySelectorAll("[aria-invalid=true]")) seen.set(x, x.value);
}

// Le message `ui="error"` d'un champ : nommé par `aria-describedby`, sinon
// le premier qui le suit, avant tout autre champ.
function msg(x, root) {
  const id = x.getAttribute("aria-describedby");
  if (id) return root.querySelector(`[id="${id}"]`);
  const all = [...root.querySelectorAll("input,select,textarea,button,.ui-error")];
  for (let i = all.indexOf(x) + 1; i < all.length; i++) {
    const e = all[i];
    if (e.classList.contains("ui-error")) return e;
    if (e.type !== "hidden" && e.type !== "button") return null;
  }
  return null;
}

function mark(x, on, src) {
  const m = msg(x, x.form);
  x.classList.toggle("ui-invalid", on);
  if (on) {
    x.setAttribute("aria-invalid", "true");
    seen.set(x, x.value);
  } else x.removeAttribute("aria-invalid");
  if (!m) return;
  if (src) m.replaceChildren(...src.cloneNode(true).childNodes);
  m.hidden = !on;
  if (on) {
    m.id ||= "ui-form-error-" + ++n;
    x.setAttribute("aria-describedby", m.id);
  } else x.removeAttribute("aria-describedby");
}

// Les contraintes de l'action, comme le serveur les juge : `e` vide refusé,
// `p` forme, `min`/`max` en caractères, `lo`/`hi` bornes d'un entier, `o`
// caractères admis. Le serveur reste juge : rien n'empêche l'envoi.
function bad(x) {
  const f = x.form;
  const s = st(f);
  const r = (s.rules ||= JSON.parse(f.dataset.rules || "{}"))[x.name];
  if (!r || x.disabled || !("value" in x)) return false;
  const v = x.value;
  if (v === "") return !!r.e;
  const c = [...v];
  return (
    (r.p && !new RegExp("^(?:" + r.p + ")$").test(v)) ||
    c.length < (r.min ?? 0) ||
    c.length > (r.max ?? Infinity) ||
    +v < (r.lo ?? -Infinity) ||
    +v > (r.hi ?? Infinity) ||
    (r.o != null && c.some((ch) => !r.o.includes(ch)))
  );
}

function check(x) {
  if (!msg(x, x.form)) return;
  if (bad(x)) mark(x, true);
  else if (x.getAttribute("aria-invalid") === "true" && x.value !== seen.get(x)) mark(x, false);
}

function parts(doc) {
  const p = { live: [], toast: [] };
  for (const t of doc.querySelectorAll("template[data-part]")) {
    const k = t.dataset.part;
    const e = t.content.firstElementChild;
    if (k === "form") {
      p.form = e;
      p.count = +t.dataset.count;
    } else if (e) p[k].push(e);
  }
  return p;
}

function zones(list) {
  const now = document.querySelectorAll("[lingot-live]");
  if (list.length !== now.length) return;
  list.forEach((z, i) => {
    if (!now[i].isEqualNode(z) && !now[i].contains(document.activeElement)) now[i].replaceChildren(...z.childNodes);
  });
}

function toasts(list) {
  for (const t of document.querySelectorAll(".ui-toast")) if (!t.closest("form,[lingot-live]")) t.remove();
  if (!list.length) return;
  document.body.append(...list);
  if (!said) document.body.append((said = el("div", "ui-toast-announce", "status")));
  const text = list
    .map((t) => {
      const c = t.cloneNode(true);
      for (const x of c.querySelectorAll("button,[aria-hidden=true]")) x.remove();
      return c.textContent.replace(/\s+/g, " ").trim();
    })
    .join(" ");
  setTimeout(() => {
    said.textContent = text;
    setTimeout(() => (said.textContent = ""), 7000);
  }, 300);
}

// Envoi ordinaire : la page rend ce formulaire de nouveau (vidé, ou marqué
// là où l'action a échoué) ; le focus va au premier champ fautif. Refusé,
// il garde ce qui a été tapé (un mot de passe aussi, que la page ne réécrit
// jamais).
function swap(f, doc, code) {
  const p = parts(doc);
  zones(p.live);
  if (!p.form || p.count !== kin(f).length) return location.reload();
  const a = document.activeElement;
  const name = f.contains(a) && a.name;
  const g = p.form;
  if (code >= 400)
    for (const x of f.elements) {
      const y = x.name && x.type !== "hidden" && x.type !== "file" && g.querySelector(`[name="${x.name}"]`);
      if (!y) continue;
      if (x.type === "checkbox" || x.type === "radio") {
        const z = g.querySelector(`[name="${x.name}"][value="${CSS.escape(x.value)}"]`);
        if (z) z.checked = x.checked;
      } else y.value = x.value;
    }
  f.replaceWith(g);
  init(g);
  g.dispatchEvent(new CustomEvent("lingot:swap", { bubbles: true }));
  toasts(p.toast);
  const to =
    g.querySelector("[aria-invalid=true]") ||
    (name && g.querySelector(`[name="${name}"]:not([type=hidden])`)) ||
    g.querySelector("input:not([type=hidden]),select,textarea");
  to?.focus();
}

// Sauvegarde automatique : la saisie reste ; seuls les champs cachés (la
// version de la ligne) et les marques d'erreur viennent de la réponse.
function merge(f, doc, code) {
  const p = parts(doc);
  const g = p.form;
  zones(p.live);
  status(f).textContent = "";
  if (code === 409) {
    st(f).stop = true;
    alarm(f).textContent = f.dataset.formConflict;
    return;
  }
  if (!g) return;
  for (const h of g.querySelectorAll("input[type=hidden][name]")) {
    const o = f.querySelector(`input[type=hidden][name="${h.name}"]`);
    if (o) o.value = h.value;
  }
  for (const x of f.querySelectorAll("[name]")) {
    if (x.type === "hidden") continue;
    const y = g.querySelector(`[name="${x.name}"]`);
    const on = y?.getAttribute("aria-invalid") === "true";
    if (on) mark(x, true, msg(y, g));
    else if (x.getAttribute("aria-invalid") === "true" && code < 400) mark(x, false);
  }
  if (code < 400) status(f).textContent = f.dataset.formSaved;
}

function failed(f) {
  const s = st(f);
  if (auto(f)) s.dirty = true;
  status(f).textContent = "";
  alarm(f).textContent = f.dataset.formOffline;
}

async function send(f, sub, keep) {
  const s = st(f);
  const a = auto(f);
  if (s.stop) return;
  if (s.busy) {
    s.again = a;
    return;
  }
  clearTimeout(s.timer);
  if (a && [...f.elements].some(bad)) return;
  s.dirty = false;
  alarm(f).textContent = "";
  if (!navigator.onLine) return failed(f);
  s.busy = true;
  f.setAttribute("aria-busy", "true");
  const buttons = a ? [] : [...f.querySelectorAll("button:not([type=button]):not([type=reset]),input[type=submit]")].filter((b) => !b.disabled);
  for (const b of buttons) b.disabled = true;
  if (a) status(f).textContent = f.dataset.formSaving;
  const t = tag(f);
  const data = new FormData(f, sub);
  try {
    const r = await fetch(f.action, {
      method: "POST",
      body: f.enctype === "multipart/form-data" ? data : new URLSearchParams(data),
      headers: { [H]: t },
      credentials: "same-origin",
      keepalive: !!keep,
    });
    const to = r.headers.get("X-Lingot-Location");
    // Refus du protocole (jeton périmé, corps trop grand) : la page de
    // Lingot, par l'envoi ordinaire.
    if (!to) return a ? failed(f) : HTMLFormElement.prototype.submit.call(f);
    if (to !== here() && !a) return location.assign(to);
    const g = await fetch(here(), { headers: { [H]: t }, credentials: "same-origin" });
    if (!g.headers.get("X-Lingot-Fragment")) return a ? failed(f) : location.assign(g.url);
    const doc = new DOMParser().parseFromString(await g.text(), "text/html");
    if (a) merge(f, doc, r.status);
    else swap(f, doc, r.status);
  } catch {
    failed(f);
  } finally {
    s.busy = false;
    f.removeAttribute("aria-busy");
    for (const b of buttons) b.disabled = false;
    if (s.again || s.dirty) {
      s.again = false;
      later(f);
    }
  }
}

function later(f, ms = 1000) {
  const s = st(f);
  clearTimeout(s.timer);
  s.timer = setTimeout(() => send(f), ms);
}

for (const f of document.querySelectorAll("form.ui-form")) init(f);
document.addEventListener("submit", (e) => {
  const f = e.target;
  if (!ours(f) || e.defaultPrevented) return;
  e.preventDefault();
  if (!st(f).busy) send(f, e.submitter);
});
// Un clic quitte le champ au moment où le bouton est pressé : le message
// montré là pousserait le bouton hors du pointeur, et le clic serait perdu.
// Le champ est jugé quand le bouton est relâché, après le clic.
let down = false;
const held = new Set();
document.addEventListener("pointerdown", () => (down = true), true);
const up = () =>
  setTimeout(() => {
    down = false;
    for (const x of held) if (x.isConnected) check(x);
    held.clear();
  });
document.addEventListener("pointerup", up, true);
document.addEventListener("pointercancel", up, true);
document.addEventListener("focusout", (e) => {
  const x = e.target;
  const f = x.form;
  if (!ours(f) || !x.name) return;
  if (down) held.add(x);
  else check(x);
  if (auto(f) && st(f).dirty) send(f);
});
document.addEventListener("input", (e) => {
  const x = e.target;
  const f = x.form;
  if (!ours(f) || !x.name) return;
  if (x.getAttribute("aria-invalid") === "true" && !bad(x) && x.value !== seen.get(x)) mark(x, false);
  if (auto(f)) {
    st(f).dirty = true;
    status(f).textContent = "";
    later(f);
  }
});
// Revenu en ligne, ou la page s'en va : ce qui n'est pas enregistré part.
addEventListener("online", () => {
  for (const f of document.querySelectorAll("form.ui-form-autosave")) if (st(f).dirty) send(f);
});
document.addEventListener("visibilitychange", () => {
  if (document.hidden) for (const f of document.querySelectorAll("form.ui-form-autosave")) if (st(f).dirty) send(f, null, true);
});

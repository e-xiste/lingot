// Lingot, `ui="form"` : `fetch`, `X-Lingot-Form` ; la réponse porte
// l'adresse, le formulaire, les zones et les notifications.
const H = "X-Lingot-Form";
const here = () => location.pathname + location.search;
const kin = (f) => [...document.querySelectorAll("form")].filter((g) => g.getAttribute("action") === f.getAttribute("action"));
const tag = (f) => f.getAttribute("action").slice(9) + " " + (kin(f).indexOf(f) + 1);
const auto = (f) => f.classList.contains("ui-form-autosave");
const ours = (f) => f && f.classList && f.classList.contains("ui-form");
const states = new WeakMap();
const st = (f) => states.get(f) || (states.set(f, {}), states.get(f));
const seen = new WeakMap();
// Valeurs d'un formulaire vidé par un succès : pas jugées en le quittant (m6).
const base = new WeakMap();
const typed = (x) => x.name && !/^(hidden|file|password|checkbox|radio|submit|button|select.*)$/.test(x.type) && "value" in x;
let n = 0;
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

// Conflit : la saisie à côté du champ, en lecture seule, jamais dedans.
function kept(f, values) {
  for (const x of f.elements) {
    const v = values[x.name];
    if (!typed(x) || v == null || v === x.value) continue;
    const d = el("div", "ui-form-kept");
    const p = el("p", "");
    const t = el("textarea", "ui-textarea ui-textarea-fluid");
    p.textContent = f.dataset.formKept || "";
    p.id = "ui-form-kept-" + ++n;
    t.readOnly = true;
    t.value = v;
    t.setAttribute("aria-labelledby", p.id);
    d.append(p, t);
    (x.closest("label") || x).after(d);
  }
}

// Le `ui="error"` d'un champ : `aria-describedby`, sinon le suivant.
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

// Règles : `e` requis, `p` forme, `min`/`max`, `lo`/`hi`, `o` admis.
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
  const on = x.getAttribute("aria-invalid") === "true";
  if (!on && x.value === base.get(x)) return;
  if (bad(x)) mark(x, true);
  else if (on && x.value !== seen.get(x)) mark(x, false);
}

function parts(doc) {
  const p = { live: [], toast: [] };
  for (const t of doc.querySelectorAll("template[data-part]")) {
    const k = t.dataset.part;
    const e = t.content.firstElementChild;
    if (k === "form") p.form = e;
    else if (e) p[k].push(e);
  }
  return p;
}

// Zone réécrite : le bouton qui a le focus est retrouvé par les champs
// cachés de son formulaire.
const sig = (f) => [...f.querySelectorAll("[type=hidden]")].map((x) => (/^_(csrf|back|then|form)$/.test(x.name) ? "" : x.name + x.value)) + "";
const twins = (z, k) => [...z.querySelectorAll("form")].filter((g) => sig(g) === k);
const zone = (f) => f.closest("[lingot-live]");
// Le formulaire, ou celui qui le remplace dans sa zone réécrite.
const heir =
  (f, z = zone(f), k = sig(f), i = z && twins(z, k).indexOf(f)) =>
  () =>
    f.isConnected ? f : z && twins(z, k)[i];
const warn = (h, text) => {
  const g = h();
  if (g) init(g), (alarm(g).textContent = text);
};
// Une zone réécrite garde le focus du bouton et le message d'un échec
// (n° 62, M1), jusqu'au prochain envoi de ce formulaire.
document.addEventListener(
  "lingot:live",
  (e) => {
    const z = e.target;
    const a = document.activeElement;
    const f = z.contains(a) && a.form;
    const h = f && heir(f);
    const j = f && [...f.elements].indexOf(a);
    const said = [...z.querySelectorAll(".ui-form-alert:not(:empty)")].map((p) => [heir(p.parentNode), p.textContent]);
    queueMicrotask(() => {
      for (const w of said) warn(...w);
      const g = f && !a.isConnected && h();
      if (g) (g.elements[j]?.type === "hidden" ? g.querySelector("button") : g.elements[j])?.focus();
    });
  },
  true,
);
// Rien n'est parti (hors ligne) et aucun texte : l'envoi ordinaire.
const plain = (f) => setTimeout(() => (f.isConnected ? ((st(f).plain = 1), f.requestSubmit()) : location.reload()));
// La page relue (`fetch` envoie les cookies du site par défaut).
const fresh = async (t) => {
  const r = await fetch(here(), { headers: { [H]: t } });
  return r.headers.get("X-Lingot-Fragment") && parts(new DOMParser().parseFromString(await r.text(), "text/html"));
};
// Requête partie, issue inconnue (n° 62, M1) : jamais renvoyée, l'action
// a pu s'exécuter. Les zones sont relues, l'échec dit (`role="alert"`).
async function lost(f, text = "") {
  const h = heir(f);
  try {
    zones((await fresh(tag(f))).live, zone(f));
  } catch {}
  warn(h, text);
}

function zones(list, mine) {
  const now = document.querySelectorAll("[lingot-live]");
  if (list.length !== now.length) return mine && location.reload();
  list.forEach((z, i) => {
    if (!now[i].isEqualNode(z) && (now[i] === mine || !now[i].contains(document.activeElement)) && now[i].dispatchEvent(new CustomEvent("lingot:live", { detail: z, cancelable: !0 }))) now[i].replaceChildren(...z.childNodes);
  });
}

// Notifications : dans le dialogue modal ouvert (le reste est inerte).
const host = () => document.querySelector("dialog:modal") || document.body;
function say(text) {
  const h = host();
  let said = h.querySelector(":scope > .ui-toast-announce");
  if (!said) h.append((said = el("div", "ui-toast-announce", "status")));
  setTimeout(() => {
    said.textContent = text;
    setTimeout(() => (said.textContent = ""), 7000);
  }, 300);
}
function toasts(list) {
  for (const t of document.querySelectorAll(".ui-toast")) if (!t.closest("form,[lingot-live]")) t.remove();
  if (!list.length) return;
  host().append(...list);
  say(
    list
      .map((t) => {
        const c = t.cloneNode(true);
        for (const x of c.querySelectorAll("button,[aria-hidden=true]")) x.remove();
        return c.textContent.replace(/\s+/g, " ").trim();
      })
      .join(" "),
  );
}

// Envoi : réussi, vidé, dialogue fermé ; refusé, marqué, saisie gardée.
function swap(f, doc, code, sent, z) {
  const p = parts(doc);
  const g = p.form;
  const h = z && heir(f);
  zones(p.live, z);
  // Sans message de la page (n° 62, m4) : le bouton qui a remplacé
  // celui-ci est annoncé par son nom, sauf s'il a le focus (déjà lu).
  if (z)
    return p.toast.length
      ? toasts(p.toast)
      : setTimeout(() => {
          const b = h()?.querySelector("button");
          if (b && b !== document.activeElement) say(b.ariaLabel || b.textContent.trim());
        });
  if (!g) return location.reload();
  const a = document.activeElement;
  const name = f.contains(a) && a.name;
  for (const x of f.elements) {
    if (!x.name || x.type === "file") continue;
    const y = g.querySelector(`[name="${x.name}"]`);
    if (!y) continue;
    if (x.type === "checkbox" || x.type === "radio") {
      const z = g.querySelector(`[name="${x.name}"][value="${CSS.escape(x.value)}"]`);
      if (z && code >= 400) z.checked = x.checked;
    } else if (code >= 400) y.value = x.value;
    else if (typed(x) && x.value !== sent.get(x.name)) {
      const s = sent.get(x.name) || "";
      y.value = s && x.value.startsWith(s) ? x.value.slice(s.length).trimStart() : x.value;
    }
  }
  f.replaceWith(g);
  init(g);
  if (code < 400) for (const x of g.elements) base.set(x, x.value);
  g.dispatchEvent(new CustomEvent("lingot:swap", { bubbles: true, detail: code }));
  const d = code < 400 && g.closest("dialog");
  if (d && d.open) d.close();
  toasts(p.toast);
  if (d) return;
  const to =
    g.querySelector("[aria-invalid=true]") ||
    (name && g.querySelector(`[name="${name}"]:not([type=hidden])`)) ||
    g.querySelector("input:not([type=hidden]),select,textarea");
  to?.focus();
}

// Sauvegarde automatique : la saisie reste ; la version après un succès.
function merge(f, doc, code) {
  const s = st(f);
  const p = parts(doc);
  const g = p.form;
  zones(p.live);
  status(f).textContent = "";
  if (!g) return;
  for (const h of code < 400 ? g.querySelectorAll("input[type=hidden][name]") : []) {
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
  if (code < 400 && !s.dirty) status(f).textContent = f.dataset.formSaved;
}

// Conflit (409) : la version actuelle, la saisie à côté (m10).
async function conflict(f, t) {
  const s = st(f);
  const mine = {};
  for (const x of f.elements) if (typed(x)) mine[x.name] = x.value;
  alarm(f).textContent = f.dataset.formConflict;
  try {
    const g = (await fresh(t))?.form;
    if (!g) return;
    for (const x of f.elements) {
      const y = x.name && x.type !== "file" && g.querySelector(`[name="${x.name}"]`);
      if (y && x.type !== "checkbox" && x.type !== "radio") x.value = y.value;
    }
    kept(f, mine);
    s.stop = false;
  } catch {}
}

// Refus sans champ en cause : la saisie reste, l'autosave s'arrête (M2).
function stop(f, r) {
  const d = f.dataset;
  const e = r ? r.headers.get("X-Lingot-Error") || "" : "";
  const c = r ? r.status : 0;
  const text = (c === 401 || /^(csrf|origin)\b/.test(e) ? d.formExpired : c === 404 ? d.formGone : c === 413 ? d.formTooLarge : "") || d.formFailed;
  if (!text || zone(f)) return lost(f, text);
  st(f).stop = auto(f);
  status(f).textContent = "";
  alarm(f).textContent = text;
}

// Réseau coupé, ou 502 à 504 : seul cas où l'on réessaie (2 à 64 s, six fois).
// `sent` : la requête est partie ; sans cela, rien n'a pu être envoyé.
function offline(f, retry, sent) {
  const s = st(f);
  const text = f.dataset.formOffline;
  if (sent && (!text || zone(f))) return lost(f, text);
  if (!text) return plain(f);
  s.off = true;
  status(f).textContent = "";
  alarm(f).textContent = f.dataset.formOffline;
  if (!auto(f)) return;
  s.dirty = true;
  if (retry && s.tries < 6) later(f, 1000 * 2 ** ++s.tries);
}

async function send(f, sub, keep) {
  const s = st(f);
  const a = auto(f);
  init(f);
  if (s.stop) return;
  if (s.busy) {
    s.again = a;
    return;
  }
  clearTimeout(s.timer);
  if (a && [...f.elements].some(bad)) return;
  s.dirty = false;
  s.tries ||= 0;
  alarm(f).textContent = "";
  if (!navigator.onLine) return offline(f);
  s.busy = true;
  f.setAttribute("aria-busy", "true");
  const z = zone(f);
  const buttons = a || z ? [] : [...f.querySelectorAll("button:not([type=button]):not([type=reset]),input[type=submit]")].filter((b) => !b.disabled);
  for (const b of buttons) b.disabled = true;
  if (a) status(f).textContent = f.dataset.formSaving;
  const t = tag(f);
  const data = new FormData(f, sub);
  let r;
  try {
    r = await fetch(f.action, {
      method: "POST",
      body: f.enctype === "multipart/form-data" ? data : new URLSearchParams(data),
      headers: { [H]: t },
      credentials: "same-origin",
      keepalive: !!keep,
    });
    const to = r.headers.get("X-Lingot-Location");
    const c = r.status;
    // Sans adresse : refus (jeton, taille) ou panne ; jamais renvoyé (m1).
    if (!to) return a && c > 501 && c < 505 ? offline(f, true, 1) : stop(f, r);
    s.off = false;
    s.tries = 0;
    if (!r.headers.get("X-Lingot-Fragment")) {
      return a && c !== 200 ? stop(f, r) : location.assign(to);
    }
    const doc = new DOMParser().parseFromString(await r.text(), "text/html");
    if (!a) swap(f, doc, c, data, z);
    else if (c === 409) {
      s.stop = true;
      merge(f, doc, c);
      await conflict(f, t);
    } else merge(f, doc, c);
  } catch {
    if (!r) offline(f, a, 1);
  } finally {
    s.busy = false;
    f.removeAttribute("aria-busy");
    for (const b of buttons) b.disabled = false;
    if (s.again && !s.stop) {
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

// Retour arrière (n° 55-56) : saisie restaurée à côté, choix remis, annoncés.
function restored(f) {
  const s = st(f);
  if ((!auto(f) && !f.dataset.formKept) || s.judged || s.typed) return;
  const mine = {};
  let m = 0;
  for (const x of f.elements)
    if (x.type === "checkbox" || x.type === "radio") (m |= x.checked !== x.defaultChecked), (x.checked = x.defaultChecked);
    else if (x.options) for (const o of x.options) (m |= o.selected !== o.defaultSelected), (o.selected = o.defaultSelected);
    else if (typed(x) && x.value !== x.defaultValue) (mine[x.name] = x.value), (x.value = x.defaultValue), (m = 1);
  if (m) kept(f, mine), (s.judged = 1), (alarm(f).textContent = f.dataset.formConflict || "");
}
const all = () => document.querySelectorAll("form.ui-form");
// Jugé après l'historique ou un rechargement seulement (n° 56, m1).
const back = /^(back_forward|reload)$/.test(performance.getEntriesByType?.("navigation")[0]?.type);
for (const f of all()) init(f), back && restored(f);
// Cache avant-arrière : version périmée, la page est relue.
addEventListener("pageshow", (e) => {
  if (!e.persisted) for (const f of all()) back && !st(f).dirty && !st(f).busy && restored(f);
  else if (!unsaved().length) location.reload();
});
document.addEventListener("submit", (e) => {
  const f = e.target;
  if (!ours(f) || e.defaultPrevented || st(f).plain) return;
  e.preventDefault();
  if (!st(f).busy) send(f, e.submitter);
});
// Un champ quitté par un clic est jugé au relâchement.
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
  st(f).typed = 1;
  if (x.getAttribute("aria-invalid") === "true" && !bad(x) && x.value !== seen.get(x)) mark(x, false);
  if (auto(f)) {
    st(f).dirty = true;
    status(f).textContent = "";
    later(f);
  }
});
// Revenu en ligne, ou la page s'en va : ce qui n'est pas enregistré part.
const unsaved = () => [...document.querySelectorAll("form.ui-form-autosave")].filter((f) => st(f).dirty || st(f).stop || st(f).off);
addEventListener("online", () => {
  for (const f of unsaved()) {
    st(f).tries = 0;
    send(f);
  }
});
document.addEventListener("visibilitychange", () => {
  if (document.hidden) for (const f of unsaved()) if (!st(f).stop) send(f, null, true);
});
// Saisie non enregistrée (arrêt, hors ligne) : le navigateur demande.
addEventListener("beforeunload", (e) => {
  if (unsaved().some((f) => st(f).stop || st(f).off)) e.preventDefault();
});

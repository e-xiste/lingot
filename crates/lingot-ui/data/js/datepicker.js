// Lingot, sélecteur de date (`ui="input calendar"`), 9 décembre 2026.
// D'après le DatePicker d'ExhaustiveUI (MIT : e-xiste, OpenNG, PrimeTek) et
// le « Date Picker Dialog » de l'APG. Le champ natif garde la valeur.
let n = 0;
const DAY = 864e5;
const el = (tag, cls) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  return e;
};
const attr = (e, a, v) => (v == null || v === false ? e.removeAttribute(a) : e.setAttribute(a, v));
// `Date.UTC` lit les années 0 à 99 comme 1900 à 1999 (rapport n° 48).
const utc = (y, m, d) => new Date(0).setUTCFullYear(y, m, d);
const parse = (s) => {
  const m = /^(\d{4,})-(\d\d)-(\d\d)$/.exec(s);
  return m ? utc(+m[1], m[2] - 1, +m[3]) : null;
};
const ymd = (t) => {
  const d = new Date(t);
  return [d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate(), d.getUTCDay()];
};
const addMonths = (t, k) => {
  const [y, m, d] = ymd(t);
  return utc(y, m + k, Math.min(d, ymd(utc(y, m + k + 1, 0))[2]));
};
// Premier jour (0 : dimanche) ; sans `getWeekInfo` ni `weekInfo`, dimanche
// pour quelques régions, lundi ailleurs.
const firstDay = (lang) => {
  try {
    const l = new Intl.Locale(lang);
    const w = l.getWeekInfo ? l.getWeekInfo() : l.weekInfo;
    return w ? w.firstDay % 7 : +!/^(US|CA|MX|BR|JP|KR|TW|IL|IN|PH|ZA|SA)$/.test(l.maximize().region);
  } catch {
    return 1;
  }
};
// Couche supérieure et ancrage CSS (rapport n° 49).
const layer =
  !!HTMLElement.prototype.showPopover &&
  CSS.supports("position-area", "bottom span-right") &&
  CSS.supports("anchor-scope", "all") &&
  CSS.supports("width", "anchor-size(width)");
function enhance(input) {
  if (input.dataset.lingotCalendar) return;
  input.dataset.lingotCalendar = 1;
  let lang = (input.closest("[lang]") || document.documentElement).lang;
  try {
    lang = Intl.getCanonicalLocales(lang)[0];
  } catch {}
  lang = lang || navigator.language;
  // Grégorien comme la valeur du champ, même en `fa` (rapport n° 49).
  const fmt = (o) => new Intl.DateTimeFormat(lang, { timeZone: "UTC", calendar: "gregory", ...o });
  const full = fmt({ dateStyle: "full" });
  const title = fmt({ month: "long", year: "numeric" });
  const num = new Intl.NumberFormat(lang, { useGrouping: false });
  const rel = new Intl.RelativeTimeFormat(lang, { numeric: "auto" });
  const fd = firstDay(lang);
  let id = "lingot-dp-" + ++n;
  while (document.getElementById(id)) id = "lingot-dp-" + ++n;
  const wrap = el("div", "ui-datepicker-wrap" + (input.classList.contains("ui-inputtext-fluid") ? " ui-datepicker-fluid" : ""));
  const button = (cls, text) => {
    const b = el("button", cls);
    b.type = "button";
    b.textContent = text || "";
    return b;
  };
  const btn = button("ui-datepicker-button");
  attr(btn, "aria-haspopup", "dialog");
  attr(btn, "aria-expanded", false + "");
  attr(btn, "aria-controls", id);
  const panel = el("div", "ui-datepicker-panel");
  panel.id = id;
  panel.hidden = true;
  // Hors d'atteinte des `transform` et `overflow` d'un dialogue (n° 49).
  if (layer) panel.popover = "manual";
  attr(panel, "role", "dialog");
  attr(panel, "aria-modal", "true");
  attr(panel, "aria-labelledby", id + "-t");
  const head = el("div", "ui-datepicker-header");
  const h = el("h2", "ui-datepicker-title");
  h.id = id + "-t";
  attr(h, "aria-live", "polite");
  const navs = [-12, -1, 1, 12].map((k) => {
    const y = k % 12 ? "" : " ui-datepicker-year";
    const b = button("ui-datepicker-nav ui-datepicker-" + (k < 0 ? "prev" : "next") + y);
    b.onclick = () => {
      go(addMonths(focus, k));
      if (b.disabled) cell(focus).focus();
    };
    b.k = k;
    return b;
  });
  head.append(navs[0], navs[1], h, navs[2], navs[3]);
  const grid = el("table", "ui-datepicker-grid");
  attr(grid, "role", "grid");
  attr(grid, "aria-labelledby", h.id);
  const hr = grid.createTHead().insertRow();
  const long = fmt({ weekday: "long" });
  const short = fmt({ weekday: "short" });
  for (let i = 0; i < 7; i++) {
    const t = Date.UTC(2023, 0, 1 + ((fd + i) % 7));
    const th = el("th");
    th.scope = "col";
    th.abbr = long.format(t);
    th.textContent = short.format(t).replace(/\.$/, "");
    hr.append(th);
  }
  const body = grid.createTBody();
  const cells = [];
  for (let i = 0; i < 42; i++) {
    const td = (i % 7 ? body.rows[body.rows.length - 1] : body.insertRow()).insertCell();
    td.append(el("span"));
    cells.push(td);
  }
  const foot = el("div", "ui-datepicker-footer");
  const todayBtn = button("ui-datepicker-today", rel.format(0, "day"));
  foot.append(todayBtn);
  panel.append(head, grid, foot);

  // Le <label> qui entoure le champ entoure aussi le calendrier.
  let name = input.getAttribute("aria-label");
  const label = input.labels[0];
  if (label && !name) {
    const c = label.cloneNode(true);
    for (const x of c.querySelectorAll("input")) x.remove();
    name = c.textContent.replace(/\s+/g, " ").trim();
    if (label.contains(input) && name && !input.hasAttribute("aria-labelledby")) attr(input, "aria-label", name);
  }
  // Le bouton est nommé par l'application (`data-calendar-label`, exigé à
  // la vérification, tranche 4), suivi de la date choisie.
  const call = input.dataset.calendarLabel || name;
  const rename = () => {
    const t = parse(input.value);
    attr(btn, "aria-label", [call, t != null && full.format(t)].filter(Boolean).join(", "));
    btn.disabled = input.disabled || input.readOnly;
  };
  // Le panneau est modal (`aria-modal`) : le reste de la page devient
  // `inert` tant qu'il est ouvert (tranche 4), puis le redevient. Son champ
  // et son bouton restent vivants : y revenir ferme le calendrier.
  let inerted = [];
  const fence = (on) => {
    for (const x of inerted) x.inert = false;
    inerted = [];
    if (!on) return;
    for (let e = wrap; e.parentElement && e !== document.body; e = e.parentElement) {
      for (const s of e.parentElement.children) {
        if (s !== e && !s.inert && s.tagName !== "SCRIPT") {
          s.inert = true;
          inerted.push(s);
        }
      }
    }
  };

  let focus, min, max, chosen, today, start;
  const out = (t) => t < min || t > max;
  const clamp = (t) => Math.min(Math.max(t, min), max);
  const cell = (t) => cells[Math.round((t - start) / DAY)];
  const render = () => {
    const [y, m] = ymd(focus);
    const first = utc(y, m, 1);
    start = first - ((ymd(first)[3] - fd + 7) % 7) * DAY;
    h.textContent = title.format(first);
    cells.forEach((td, i) => {
      const t = start + i * DAY;
      const on = ymd(t)[1] === m;
      td.firstChild.textContent = on ? num.format(ymd(t)[2]) : "";
      td.removeAttribute("tabindex");
      attr(td, "aria-selected", on && t === chosen && "true");
      attr(td, "aria-current", on && t === today && "date");
      attr(td, "aria-disabled", on && out(t) && "true");
      if (on && !out(t)) td.tabIndex = t === focus ? 0 : -1;
    });
    // Chaque flèche est nommée par le mois où elle mène (« février 2030 »),
    // pas par rapport à aujourd'hui (rapport n° 48).
    for (const b of navs) {
      const to = clamp(addMonths(focus, b.k));
      const [ty, tm] = ymd(to);
      b.disabled = ty === y && tm === m;
      attr(b, "aria-label", title.format(to));
    }
    todayBtn.disabled = out(today);
  };
  const go = (t) => {
    t = clamp(t);
    const was = cell(focus);
    const keep = was === document.activeElement;
    const [y, m] = ymd(focus);
    focus = t;
    if (ymd(t)[0] !== y || ymd(t)[1] !== m) render();
    else {
      was.tabIndex = -1;
      cell(t).tabIndex = 0;
    }
    if (keep) cell(t).focus();
  };
  const close = (back) => {
    if (panel.hidden) return;
    fence(false);
    if (layer && panel.matches(":popover-open")) panel.hidePopover();
    panel.hidden = true;
    attr(btn, "aria-expanded", "false");
    if (back) btn.focus();
  };
  const open = () => {
    const d = new Date();
    today = utc(d.getFullYear(), d.getMonth(), d.getDate());
    min = parse(input.min) ?? -Infinity;
    max = parse(input.max) ?? Infinity;
    chosen = parse(input.value);
    focus = clamp(chosen ?? today);
    render();
    panel.hidden = false;
    if (layer) panel.showPopover();
    attr(btn, "aria-expanded", "true");
    place();
    cell(focus).focus();
    fence(true);
  };
  // Rapport n° 48 : le panneau s'ouvre du côté où il tient, en sens logique
  // (au début du champ, sinon à sa fin ; dessous, sinon dessus). Si rien ne
  // tient, il se fixe au milieu de la fenêtre, borné et défilable.
  // Mesuré entier, puis placé (n° 49).
  const place = () => {
    const c = panel.classList;
    c.remove("ui-datepicker-up", "ui-datepicker-end", "ui-datepicker-fixed");
    c.toggle("ui-datepicker-measure", layer);
    const r = wrap.getBoundingClientRect();
    const w = panel.offsetWidth;
    const ht = panel.offsetHeight + 4;
    c.remove("ui-datepicker-measure");
    const de = document.documentElement;
    const rtl = getComputedStyle(wrap).direction === "rtl";
    const fits = (x) => x >= 0 && x + w <= de.clientWidth;
    const x = fits(rtl ? r.right - w : r.left) ? "" : fits(rtl ? r.left : r.right - w) ? "end" : 0;
    const y = de.clientHeight - r.bottom >= ht ? "" : r.top >= ht ? "up" : 0;
    for (const k of x === 0 || y === 0 ? ["fixed"] : [x, y]) k && c.add("ui-datepicker-" + k);
    // Le jour actif reste en vue (n° 49, B5).
    if (!panel.hidden) cell(focus)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  };
  const choose = (t) => {
    if (out(t)) return;
    const v = new Date(t).toISOString().slice(0, 10);
    close(true);
    if (input.value !== v) {
      input.value = v;
      for (const e of ["input", "change"]) input.dispatchEvent(new Event(e, { bubbles: true }));
    }
  };

  btn.onclick = () => (panel.hidden ? open() : close(true));
  todayBtn.onclick = () => choose(today);
  input.addEventListener("keydown", (e) => {
    if (e.altKey && e.key === "ArrowDown") {
      e.preventDefault();
      open();
    }
  });
  grid.onclick = (e) => {
    const td = e.target.closest("td[tabindex]");
    if (td) choose(start + cells.indexOf(td) * DAY);
  };
  grid.onkeydown = (e) => {
    if (e.target.tagName !== "TD") return;
    const dir = getComputedStyle(grid).direction === "rtl" ? -DAY : DAY;
    const wd = (ymd(focus)[3] - fd + 7) % 7;
    const s = e.shiftKey ? 12 : 1;
    const to = {
      ArrowLeft: focus - dir,
      ArrowRight: focus + dir,
      ArrowUp: focus - 7 * DAY,
      ArrowDown: focus + 7 * DAY,
      Home: focus - wd * DAY,
      End: focus + (6 - wd) * DAY,
      PageUp: addMonths(focus, -s),
      PageDown: addMonths(focus, s),
    }[e.key];
    if (to != null) go(to);
    else if (e.key === "Enter" || e.key === " ") choose(focus);
    else return;
    e.preventDefault();
  };
  panel.onkeydown = (e) => {
    if (e.key === "Escape") close(true);
    else if (e.key === "Tab") {
      const f = [...panel.querySelectorAll("button:enabled, td[tabindex='0']")];
      const i = f.indexOf(document.activeElement) + (e.shiftKey ? -1 : 1);
      f.at(i % f.length).focus();
    } else return;
    e.preventDefault();
  };
  // Le <label> ne transmet pas au champ un clic du calendrier.
  panel.onclick = (e) => e.preventDefault();
  // Un clic ne prend pas le focus : il reste au jour actif.
  panel.onmousedown = (e) => e.preventDefault();
  addEventListener("pointerdown", (e) => panel.contains(e.target) || btn.contains(e.target) || close(), true);
  panel.addEventListener("focusout", (e) => e.relatedTarget && !wrap.contains(e.relatedTarget) && close());
  // Le champ reprend le focus (on y tape une date) : le panneau, qui
  // montrerait l'ancien mois, se ferme (rapport n° 48).
  input.addEventListener("focusin", () => close());
  addEventListener("pageshow", rename);
  addEventListener("pagehide", () => close());
  addEventListener("resize", () => panel.hidden || place());
  // Son dialogue se ferme : lui aussi.
  input.closest("dialog")?.addEventListener("close", () => close());
  input.addEventListener("change", rename);
  input.form?.addEventListener("reset", () => setTimeout(rename));
  rename();
  input.before(wrap);
  wrap.append(input, btn, panel);
}
// Au doigt, le sélecteur natif ; à la souris ou au clavier, le calendrier.
const coarse = matchMedia("(pointer: coarse)");
const run = (root = document) => coarse.matches || root.querySelectorAll("input.ui-datepicker[type=date]").forEach(enhance);
run();
coarse.addEventListener("change", () => run());
// Un formulaire `ui="form"` rendu de nouveau par le serveur.
document.addEventListener("lingot:swap", (e) => run(e.target));

// Lingot, code à usage unique (`ui="inputotp"`), tranche 6 (12 décembre
// 2026). D'après l'InputOtp d'ExhaustiveUI (MIT : e-xiste, OpenNG,
// PrimeTek), avec un seul champ : il reste dans la page, étendu sur des
// cases qui montrent ses caractères. Collage, retour arrière, remplissage
// par SMS (`autocomplete="one-time-code"`) et envoi sont ceux du navigateur.
const el = (tag, cls) => {
  const e = document.createElement(tag);
  e.className = cls;
  return e;
};
const V = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
// Chiffres de pleine chasse (NFKC), arabes et persans en chiffres ASCII
// (rapport n° 64, m11).
const ascii = (t) => t.normalize("NFKC").replace(/[\u0660-\u0669\u06f0-\u06f9]/g, (c) => c.charCodeAt() & 15);
function enhance(input) {
  const n = input.maxLength;
  if (input.dataset.lingotOtp || !(n > 0)) return;
  input.dataset.lingotOtp = 1;
  const c = input.classList;
  const size = c.contains("ui-inputtext-sm") ? " ui-inputotp-sm" : c.contains("ui-inputtext-lg") ? " ui-inputotp-lg" : "";
  const wrap = el("span", "ui-inputotp-wrap" + size + (c.contains("ui-variant-filled") ? " ui-inputotp-filled" : ""));
  const slots = [];
  for (let i = 0; i < n; i++) {
    const s = el("span", "ui-inputotp-slot");
    s.setAttribute("aria-hidden", "true");
    slots.push(s);
  }
  const text = c.contains("ui-inputotp-text");
  // Un message entier (« Votre code 2026 : 123456 », rapport n° 64, m13) :
  // la suite d'exactement `n` chiffres est le code ; sinon, les chiffres
  // dans l'ordre (« 123 456 », « 123-456 »).
  const exact = new RegExp("(?<!\\d)\\d{" + n + "}(?!\\d)");
  const clean = (t) => {
    t = ascii(t + "");
    return ((!text && t.match(exact)) || [t.replace(text ? /[^0-9a-z]/gi : /\D/g, "")])[0].slice(0, n);
  };
  const get = () => V.get.call(input);
  const all = () => get() && !input.selectionStart && input.selectionEnd === get().length;
  // La case active est celle du prochain caractère ; tout le code
  // sélectionné (Ctrl+A), toutes ses cases.
  const draw = () => {
    const v = get();
    const on = document.activeElement === input;
    const sel = all();
    slots.forEach((s, i) => {
      s.textContent = v[i] || "";
      s.classList.toggle("ui-inputotp-active", on && (sel ? i < v.length : i === Math.min(v.length, n - 1)));
    });
  };
  // Nettoie, puis redessine. Une valeur posée par un script n'émet aucun
  // événement (rapport n° 64, m14) : la propriété `value` du champ passe
  // par ici.
  const set = (v) => {
    v = clean(v);
    if (v !== get()) V.set.call(input, v);
    draw();
  };
  Object.defineProperty(input, "value", { configurable: true, get, set });
  // Le curseur reste en fin de saisie, sauf quand tout est sélectionné :
  // le caractère tapé remplace alors le code (rapport n° 64, m15).
  const end = () => {
    const l = get().length;
    try {
      if (!all()) input.setSelectionRange(l, l);
    } catch {}
    draw();
  };
  // Une saisie en cours de composition (IME) n'est nettoyée qu'à sa fin.
  input.addEventListener("input", (e) => (e.isComposing ? draw() : set(get())));
  for (const ev of ["compositionend", "change"]) input.addEventListener(ev, () => set(get()));
  // Un texte arrivé d'un coup remplace le code (collage) ou le complète
  // (clavier d'un téléphone, glisser-déposer) : le navigateur couperait à
  // `maxlength` avant le nettoyage (rapport n° 64, m12).
  const insert = (e, t, whole) => {
    if (!t) return;
    e.preventDefault();
    set(whole || all() ? t : get() + t);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  };
  input.addEventListener("paste", (e) => insert(e, e.clipboardData?.getData("text"), 1));
  input.addEventListener("beforeinput", (e) => {
    const t = e.data ?? e.dataTransfer?.getData("text");
    if (!e.isComposing && t?.length > 1) insert(e, t);
  });
  for (const ev of ["focus", "blur", "keyup", "click", "select"]) input.addEventListener(ev, end);
  input.form?.addEventListener("reset", () => setTimeout(draw));
  input.before(wrap);
  wrap.append(...slots, input);
  draw();
}
const run = (root = document) => root.querySelectorAll("input.ui-inputotp").forEach(enhance);
run();
// Un formulaire `ui="form"` rendu de nouveau par le serveur.
document.addEventListener("lingot:swap", (e) => run(e.target));

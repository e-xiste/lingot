// Lingot, mot de passe (`ui="password"`), tranche 6 (12 décembre 2026).
// D'après le Password d'ExhaustiveUI (MIT : e-xiste, OpenNG, PrimeTek) : un
// bouton montre ou masque la saisie, une barre dit la force d'un nouveau
// mot de passe. Le champ natif garde la valeur, son `autocomplete` et son
// nom : un gestionnaire de mots de passe le remplit comme avant.
const NS = "http://www.w3.org/2000/svg";
const el = (tag, cls) => {
  const e = document.createElement(tag);
  e.className = cls;
  return e;
};
// La longueur d'abord (rapport n° 64, m7), dans toute écriture : une lettre
// sans casse (idéogramme, lettre arabe) compte double. Faible : moins de
// 8 caractères, moins de 5 différents, ou une seule famille sous 12. Fort :
// 12 caractères de deux familles, ou 20, dont 8 différents, sans compter
// ceux qui suivent leur voisin, au-delà de deux (rapport n° 65, n7 : `1234`,
// `abcd`, `aaaa`, une rangée de clavier). Une indication : la barre ne connaît pas les mots
// courants, l'action juge.
const ROWS = "qwertyuiop\nasdfghjkl\nzxcvbnm";
const score = (v) => {
  if (!v) return 0;
  const n = [...v].length + (v.match(/\p{Lo}/gu) || []).length;
  const c = [...v.toLowerCase()];
  const m = n - Math.max(0, c.filter((x, i) => i && (Math.abs(x.codePointAt() - c[i - 1].codePointAt()) < 2 || ROWS.includes(c[i - 1] + x))).length - 2);
  const uniq = new Set(v).size;
  const two = [/\p{Ll}/u, /\p{Lu}/u, /\p{Lo}/u, /\p{N}/u, /[^\p{L}\p{N}]/u].filter((r) => r.test(v)).length > 1;
  return n < 8 || uniq < 5 || (n < 12 && !two) ? 1 : uniq > 7 && (m > 19 || (m > 11 && two)) ? 3 : 2;
};
const LEVELS = ["", " ui-password-weak", " ui-password-medium", " ui-password-strong"];
function enhance(input) {
  if (input.dataset.lingotPassword) return;
  input.dataset.lingotPassword = 1;
  const labels = (input.dataset.passwordLabels || "").split("|");
  const wrap = el("span", "ui-password-wrap" + (input.classList.contains("ui-inputtext-fluid") ? " ui-password-fluid" : ""));
  const btn = el("button", "ui-password-toggle");
  btn.type = "button";
  btn.setAttribute("aria-label", labels[0]);
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  for (const d of ["M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12zm10 3a3 3 0 1 0 0-6 3 3 0 0 0 0 6z", "M4 3l16 18"]) {
    const p = document.createElementNS(NS, "path");
    p.setAttribute("d", d);
    svg.append(p);
  }
  btn.append(svg);
  // Un bouton à bascule : son nom ne change pas, `aria-pressed` dit l'état.
  const show = (on) => {
    input.type = on ? "text" : "password";
    btn.setAttribute("aria-pressed", on + "");
  };
  btn.onclick = () => show(input.type === "password");
  // Envoyé, il repart masqué : ni le retour arrière du navigateur ni la
  // saisie semi-automatique ne le gardent en clair.
  input.form?.addEventListener("submit", () => show(false));
  // Dans un `<label>`, le nom du bouton s'ajouterait à celui du champ : le
  // champ garde le texte que son libellé portait.
  const label = input.closest("label");
  if (label && !input.hasAttribute("aria-label") && !input.hasAttribute("aria-labelledby")) {
    const name = label.textContent.trim().replace(/\s+/g, " ");
    if (name) input.setAttribute("aria-label", name);
  }
  input.before(wrap);
  wrap.append(input, btn);
  show(false);
  if (!input.classList.contains("ui-password-meter")) return;
  // La barre est sous le champ, hors du nom du champ (`aria-hidden`) ; le
  // niveau est dit à part, quand il change.
  const bar = el("span", "ui-password-strength");
  bar.setAttribute("aria-hidden", "true");
  const say = el("span", "ui-password-status");
  say.setAttribute("role", "status");
  let was = -1;
  const level = () => {
    const s = score(input.value);
    if (s === was) return;
    was = s;
    bar.className = "ui-password-strength" + LEVELS[s];
    bar.textContent = say.textContent = (s && labels[s]) || "";
  };
  input.addEventListener("input", level);
  input.addEventListener("change", level);
  // Une valeur posée par un script n'émet aucun événement (rapport n° 64,
  // m8) : la propriété `value` du champ prévient elle-même.
  const V = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
  Object.defineProperty(input, "value", {
    configurable: true,
    get: () => V.get.call(input),
    set(v) {
      V.set.call(input, v);
      level();
    },
  });
  // Un formulaire remis à zéro vide ses champs après son événement.
  input.form?.addEventListener("reset", () => setTimeout(level));
  wrap.after(bar);
  (input.closest("label") || bar).after(say);
  level();
}
const run = (root = document) => root.querySelectorAll("input.ui-password").forEach(enhance);
run();
// Un formulaire `ui="form"` rendu de nouveau par le serveur.
document.addEventListener("lingot:swap", (e) => run(e.target));

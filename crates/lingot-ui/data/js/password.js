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
// Seuils d'ExhaustiveUI. Moyen : deux familles parmi minuscules, majuscules
// et chiffres, 6 caractères. Fort : les trois, 8 caractères.
const score = (v) => {
  const l = /[a-z]/.test(v);
  const u = /[A-Z]/.test(v);
  const d = /\d/.test(v);
  return !v ? 0 : l && u && d && v.length >= 8 ? 3 : l + u + d >= 2 && v.length >= 6 ? 2 : 1;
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
  input.form?.addEventListener("reset", () => setTimeout(level));
  wrap.after(bar);
  (input.closest("label") || bar).after(say);
  level();
}
const run = (root = document) => root.querySelectorAll("input.ui-password").forEach(enhance);
run();
// Un formulaire `ui="form"` rendu de nouveau par le serveur.
document.addEventListener("lingot:swap", (e) => run(e.target));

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
  const strip = c.contains("ui-inputotp-text") ? /[^0-9a-z]/gi : /\D/g;
  const clean = (t) => t.replace(strip, "").slice(0, n);
  // La case active est celle du prochain caractère ; le curseur du champ
  // reste en fin de saisie.
  const draw = () => {
    const v = input.value;
    const at = document.activeElement === input ? Math.min(v.length, n - 1) : -1;
    slots.forEach((s, i) => {
      s.textContent = v[i] || "";
      s.classList.toggle("ui-inputotp-active", i === at);
    });
  };
  const end = () => {
    const l = input.value.length;
    try {
      input.setSelectionRange(l, l);
    } catch {}
    draw();
  };
  input.addEventListener("input", () => {
    const v = clean(input.value);
    if (v !== input.value) input.value = v;
    draw();
  });
  // « 123 456 » ou « 123-456 » collé : le navigateur couperait à
  // `maxlength` avant de retirer les séparateurs.
  input.addEventListener("paste", (e) => {
    const t = e.clipboardData?.getData("text");
    if (t == null) return;
    e.preventDefault();
    input.value = clean(t);
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
  for (const ev of ["focus", "blur", "keyup", "click"]) input.addEventListener(ev, end);
  input.form?.addEventListener("reset", () => setTimeout(draw));
  input.before(wrap);
  wrap.append(...slots, input);
  draw();
}
const run = (root = document) => root.querySelectorAll("input.ui-inputotp").forEach(enhance);
run();
// Un formulaire `ui="form"` rendu de nouveau par le serveur.
document.addEventListener("lingot:swap", (e) => run(e.target));

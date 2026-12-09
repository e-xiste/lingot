// Lingot, notification (`ui="toast"`), tranche 4 (9 décembre 2026).
// Une région `status` ou `alert` n'annonce que ce qui change : la
// notification déjà là au chargement (« Enregistré. » après une action)
// ne serait jamais lue. Une région cachée de même rôle est créée vide, puis
// reçoit son texte un instant après, ce qu'un lecteur d'écran annonce ; le
// texte en est retiré quand la notification s'est effacée.
const regions = {};
const region = (role) => {
  let r = regions[role];
  if (!r) {
    r = regions[role] = document.createElement("div");
    r.className = "ui-toast-announce";
    r.setAttribute("role", role);
    document.body.append(r);
  }
  return r;
};
const shown = [...document.querySelectorAll(".ui-toast")].filter((t) => !t.matches("dialog:not([open])"));
const said = shown.map((t) => {
  const c = t.cloneNode(true);
  for (const x of c.querySelectorAll("button, [aria-hidden='true']")) x.remove();
  return [region(t.getAttribute("role") === "alert" ? "alert" : "status"), c.textContent.replace(/\s+/g, " ").trim()];
});
setTimeout(() => {
  for (const [r, text] of said) {
    if (!text) continue;
    const p = document.createElement("p");
    p.textContent = text;
    r.append(p);
  }
}, 300);
setTimeout(() => {
  for (const r of Object.values(regions)) r.replaceChildren();
}, 7000);

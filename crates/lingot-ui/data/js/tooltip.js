// Lingot, infobulle (`ui="tooltip"`), tranche 4 (9 décembre 2026).
// Échap cache l'infobulle montrée sans déplacer ni le focus ni le pointeur
// (WCAG 1.4.13, « dismissible ») ; elle revient au prochain survol ou focus.
// Son texte reste dans l'arbre d'accessibilité : il nomme le bouton.
const OFF = "ui-tooltip-off";
addEventListener(
  "keydown",
  (e) => {
    if (e.key !== "Escape") return;
    let hid = false;
    for (const t of document.querySelectorAll(".ui-tooltip")) {
      const p = t.parentElement;
      if (!p || p.classList.contains(OFF) || !p.matches(":hover, :focus-visible")) continue;
      p.classList.add(OFF);
      const back = () => p.classList.remove(OFF);
      p.addEventListener("pointerenter", back, { once: true });
      p.addEventListener("focusin", back, { once: true });
      hid = true;
    }
    // Échap ferme d'abord l'infobulle, pas le dialogue qui la contient.
    if (hid) e.preventDefault();
  },
  true,
);

// Lingot, modules client (10 décembre 2026) : pour chaque hôte
// `lingot-module`, importe le module de l'application et l'appelle avec
// l'hôte, les données de son `lingot-data` et l'interface `lingot`.
const fail = async (r) => {
  let e = {};
  try {
    e = (await r.json()).error || {};
  } catch {}
  throw { status: r.status, code: e.code || "", field: e.field };
};
const json = (r) => (r.ok ? r.json() : fail(r));
const fill = (to, params) => {
  for (const [k, v] of Object.entries(params || {})) {
    if (v == null) to.delete(k);
    else to.set(k, typeof v === "object" ? JSON.stringify(v) : v);
  }
  return to;
};
const data = (el) => (el.dataset.lingotJson ? JSON.parse(el.dataset.lingotJson) : null);

for (const host of document.querySelectorAll("[lingot-module]")) {
  const link = document.querySelector(`link[data-lingot-module="${host.getAttribute("lingot-module")}"]`);
  if (!link) continue;
  const lingot = {
    // Relit le chargement de l'hôte : les paramètres de la page tels que
    // l'adresse les porte, ceux de `params` par-dessus (`null` en retire un).
    // Avec un curseur, le numéro de page (`?page=N`) est retiré : un
    // curseur nomme déjà sa page (rapport n° 83, m5).
    read: (params) =>
      fetch(location.pathname + "?" + fill(new URLSearchParams(location.search), { ...(params && params.cursor != null && !("page" in params) ? { page: null } : {}), ...params, _data: 1 }), {
        headers: { "X-Lingot-Data": host.getAttribute("lingot-data") || "" },
      }).then(json),
    // Appelle une action de `lingot-actions` ; rend ce qu'elle rend.
    act: (action, params) =>
      fetch("/_action/" + action, {
        method: "POST",
        headers: { "X-Lingot-Module": "1" },
        body: fill(new URLSearchParams({ _csrf: host.dataset.lingotCsrf || "" }), params),
      }).then(json),
  };
  import(link.href)
    .then((m) => m.default(host, data(host), lingot))
    .then((update) => {
      let last = host.dataset.lingotJson;
      // `lingot-live` sur l'hôte : le module reçoit les données relues, son
      // contenu n'est pas réécrit.
      host.addEventListener("lingot:live", (e) => {
        e.preventDefault();
        const next = e.detail.dataset.lingotJson;
        if (next === last || typeof update !== "function") return;
        last = next;
        update(data(e.detail));
      });
    })
    .catch((e) => console.error("lingot-module", host.getAttribute("lingot-module"), e));
}

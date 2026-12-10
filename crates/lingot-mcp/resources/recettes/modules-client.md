# Recette : JavaScript de l'application (module client)

Quand aucun composant `ui` ne suffit (graphique, éditeur, glisser-déposer). `client/chart.js`, un module ES autonome :

```js
export default function (host, data, lingot) {
  const draw = (d) => { host.textContent = d.rows.map((r) => r.total).join(" "); };
  draw(data);
  host.addEventListener("click", async () => {
    await lingot.act("add_sale", { total: 1 });
    draw(await lingot.read());
  });
  return draw; // rappelée avec les données relues (`lingot-live`)
}
```

Son hôte, dans un gabarit :

```html
<div lingot-module="chart" lingot-data="sales" lingot-actions="add_sale" lingot-live>
  <ul>{{#each sales.rows as s}}<li>{{s.total}}</li>{{/each}}</ul>
</div>
```

- `host` : l'élément ; son contenu rendu par le serveur reste le repli sans JavaScript.
- `data` : le `load` nommé par `lingot-data`, en JSON comme l'API (`{"rows": [...], "next_cursor"}` ; un objet pour `returns one`), sous la règle de la vue ; `null` sans `lingot-data`.
- `lingot.read(params)` : relit ce `load` ; `params` remplace des paramètres de la page (`{q: "x"}`, `null` en retire un).
- `lingot.act(action, params)` : appelle une action de `lingot-actions` (jeton CSRF géré) ; rend ses `return`. Refus : exception `{status, code, field}`.
- Hôte : `<div>`, `<section>`, `<article>`, `<aside>`, `<figure>`, `<span>`, hors `{{#if}}` et `{{#each}}` (E0544). Noms inconnus : E0540, E0542, E0543.
- Fichier : `client/<nom>.js`, `export default`, sans `import`, `eval` ni `new Function` (E0541, E0547). Servi sous un nom à empreinte, aux seules pages de l'hôte ; `<script>` et `on*` restent refusés.
- Style : classes qu'un gabarit emploie déjà, ou `el.style.x = ...` ; pas d'attribut `style`.
- Hôte tiers (`fetch`, images) : `[client] hosts = "https://api.example.org"` ; rien d'autre ne sort.
- Poids : budget E0521 (`[ui] max_js_bytes`, ou `[client]` sans `[ui]`). `lingot access` liste modules, vues lues, actions.

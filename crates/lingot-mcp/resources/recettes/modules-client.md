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

- `host` : l'élément ; son contenu rendu par le serveur : le repli sans JavaScript.
- `data` : le `load` de `lingot-data`, en JSON comme l'API (`{"rows": [...], "next_cursor"}` ; objet ou `null` pour `returns one`), toutes les colonnes de la vue, sous sa règle ; `null` sans `lingot-data`.
- `lingot.read(params)` : relit ce `load` ; `params` remplace des paramètres de la page (`{q: "x"}`, `{cursor: data.next_cursor}`, `null` en retire un).
- `lingot.act(action, params)` : appelle une action de `lingot-actions`, elle seule (sinon `not_declared`) ; rend ses `return`. Refus : exception `{status, code, field}`.
- Hôte : `<div>`, `<section>`, `<article>`, `<aside>`, `<figure>`, `<span>`, hors `{{#if}}` et `{{#each}}` (E0544). Noms inconnus : E0540, E0542, E0543.
- Fichier : `client/<nom>.js`, `export default` (E0541), sans `import` (E0547) : colle la bibliothèque dedans. `eval`, `Function()` : bloqués au navigateur, notés par `lingot check`.
- Style : classes qu'un gabarit emploie déjà, ou `el.style.x = ...` ; pas d'attribut `style`.
- Hôte tiers (`fetch`, images) : `[client] hosts = "https://api.example.org"` ; rien d'autre ne sort.
- Poids : budget E0521 (`[ui]`, ou `[client]` sans). `lingot access` liste modules, vues, actions.

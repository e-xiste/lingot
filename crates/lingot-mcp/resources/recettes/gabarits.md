# Recette : gabarits (partiel à argument, dates, liens, comparaisons)

```html
{{#each posts.rows as p}}{{> post}}{{/each}}
{{> post p=post}}
```

`templates/_post.html` :

```html
<article>
  <a href="/u/{{p.handle}}">{{p.handle}}</a>
  <time datetime="{{p.created_at}}">{{date p.created_at 'fr'}}</time>
  <p>{{links p.body tag='/tag/' mention='/u/'}}</p>
  {{#if p.likes}}<span>{{p.likes}}</span>{{/if}}
  {{#if p.likes >= 100}}<strong>Populaire</strong>{{/if}}
</article>
```

- Un partiel est recopié à sa place : il lit les `load`, `params` et variables de boucle de qui l'inclut. `{{> post p=post}}` lui donne une ligne sous le nom qu'il lit : un `load` `returns one` ou une variable de boucle (`{{> post p=row}}`), jamais une liste (E0505). Plusieurs : `{{> pair a=x b=y}}`.
- Condition : faux si `null`, `false`, `0`, vide. `< <= > >=` : `int`, `decimal`, `date` contre un littéral (`'9.99'`, `'2027-01-01'`) ou un chemin de même type ; `timestamp` entre chemins.
- `{{date x}}` : `date` ou `timestamp` en toutes lettres (« 2 mars 2027 à 09:00 », heure de `[server] timezone`), dans la langue de la requête avec `[i18n]` ; sinon nomme-la : `{{date x 'fr'}}` (codes : recette `traductions`). `{{x}}` reste ISO, pour `datetime=`. Pas dans un attribut.
- `{{money x 'EUR'}}` : un `int` en centimes écrit en montant (`19,90 €`, `€19.90`), langue comme `{{date}}` (`{{money x 'EUR' 'fr'}}` sans `[i18n]`). La vue rend les centimes, pas un texte. Pas dans un attribut.
- `{{number x}}` : un `int` ou un `decimal` groupé par milliers (`12 345` avec espace fine insécable, `12,345`), langue comme `{{date}}` (`{{number x 'fr'}}` sans `[i18n]`). Pas de mise en forme à écrire soi-même.
- `{{links x tag='/tag/' mention='/u/'}}` : le texte échappé, sauts de ligne en `<br>`, `#mot` et `@nom` (lettres, chiffres, `_`, hors milieu de mot) en `<a href="/tag/mot">`, mot en minuscules et encodé, 200 liens au plus. Un préfixe suffit, en `/`. Rien d'autre n'est interprété (Markdown : recette `markdown`). Ni dans `<a>`, `<button>`, `<label>`, ni dans un attribut.
- `<nav ui="tabs">` : Lingot pose `aria-current="page"` sur le lien dont le `href` (sans `?`) est le chemin de la page, même interpolé (`href="/u/{{u.handle}}/followers"`).
- Une zone `lingot-live` va aussi dans un hôte `lingot-module`.
- `ui="card"` empile ses enfants en colonne : une rangée (`class="flex gap-3"`) va sur un `<div>` enfant.

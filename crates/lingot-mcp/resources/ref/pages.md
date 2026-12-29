# Référence : pages et routes

Complète `lingot://spec` (deux pages d'exemple, `load`, accès). Ce qu'un gabarit lit : `ref/gabarits`.

- Paramètre de requête mal formé : 400, ou, avec `day date = null else 'bad_day'`, le défaut et ce code dans `request.error` (page rendue). Segment du chemin illisible (`/cities/0` pour `{id}`) : 404, la page introuvable.
- `load` : arguments optionnels omis, `cursor` et `limit` compris. Un `load` ne lit pas un autre `load`.
- `load b = toutes(...) or miennes(...)` : la première vue qui admet l'appelant répond, sinon le dernier refus ; deux à quatre vues de mêmes colonnes et forme (E0607). Une règle écrite comme condition exclut l'anonyme : finir l'`or` par une seule vue `public` (deux : E0607), ou une vue `public` dont le `where` porte chaque choix. Choisir par un paramètre de la page : `load c = par_pays(country => :country) when (:country is not null) or toutes()` (`is [not] null`, `=`, `<>`, `in`, `and`, `or`, `not` ; pas sur la dernière vue ; `:country` y est non nul).
- `returns one` vide : 404 (garde : filtre-la par `session.user_id`). Page d'erreur dans le `layout`.
- Ce que le `layout` lit (utilisateur courant) se charge une fois : `layout "base.html" load me = who();` (vue `public`), recette `gabarit-commun`.
- Réservés : `/_action/`, `/_lingot/`, `/api/`, `/static/`.
- `cache interval '1 hour'`, `public/`, langue dans le chemin, `{{#head}}`, `{{#code}}`, `404.html`, gabarit par langue : recette `site`.
- Fichier servi : `download`, `ref/donnees`. CSV d'une vue de liste : `download "/e.csv" () from v() as csv;` (`as csv local` : forme de la langue, pour un tableur) ; impression : recette `exports`.
- `download "/e.csv" () from toutes() or miennes() as csv;` : comme `load ... or`, la première vue dont la règle admet l'appelant répond, sinon le dernier refus ; chaque vue avec ses arguments, toutes de la même sorte (`as csv`, `as image`, `through f` ou fichier).

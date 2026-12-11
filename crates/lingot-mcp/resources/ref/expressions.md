# Référence : expressions

Fonctions, calculs, dates, texte : dans une vue, un `check`, une valeur d'`insert` ou de `set`. Type rendu par chaque fonction, noms pris : recette `fonctions`.

- Fonctions : `now()` (à la seconde), `today()`, `lower(t)`, `upper(t)`, `trim(t)`, `length(t)`, `coalesce(a, b)`, `only(t, 'ABC123')` (`bool` : rien d'autre dans `t`), `starts_with(t, p)` (préfixe ; borné par l'index avec une égalité ou `scan` ; `:q` vide = `null`).
- Sous-chaîne : `contains(t, motif)`, octet pour octet (`%`, `_` littéraux), sans casse par `lower`, filtre sans index. Indexés : mots `matches(n.title, :q)`, lieu `within`, `inside` (recettes `recherche`, `geo`).
- `case when <cond> then a [when ...] [else b] end`, partout : mêmes types, `null` sans `else`, paresseux.
- Calcul entre `int` : `+ - * / %` (`set qty = qty + 1`, `sum(l.qty * l.price)`) ; `/` tronque : arrondi `(p * :pct + 50) / 100`. `date ± int` (jours), `date - date`. `null` donne `null` ; erreurs `overflow`, `division_by_zero`. `n.due >= today() - 7` borne l'index ; un calcul sur une colonne de la table filtre.
- Durée : `interval '90 minutes'` (`second minute hour day` ; `:n * interval '1 minute'`), jamais colonne, paramètre ni résultat. `timestamp ± interval` ; `timestamp - timestamp` se compare à une durée ; `date ± interval` : l'instant à cette heure locale (`:d + interval '9 hours'` ; le jour : `n.at >= :d + interval '0 seconds' and n.at < :d + interval '1 day'`).
- `extract(c from x)`, un `int` : `year month day hour minute second dow` (0 = dimanche) `epoch`, en heure locale ; `epoch` d'une durée : ses secondes. `date(ts)` : jour local. `date_trunc('week' | 'month' | 'year', d)` : le lundi, le premier du mois ou de l'année de `d` (`date` ; un `timestamp` : son jour local), une `date`. Le mois de `:m`, borné par l'index : `n.at >= date_trunc('month', :m) + interval '0 seconds' and n.at < date_trunc('month', date_trunc('month', :m) + 31) + interval '0 seconds'` ; la semaine : `+ 7`.
- Texte : `a || b` (sous `+ -`) : un côté `text`, l'autre aussi `int`, `date`, `timestamp` ou énumération (forme JSON), ni `bool` ni `id`. `lpad(x, n, 'c')` (`n` ≤ 100), à gauche.
- Nombres exacts à virgule (`decimal`, `round`) : recette `decimaux`. Champs d'un document (`json_text` et voisines) : recette `json`.

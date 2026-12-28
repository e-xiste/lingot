# Référence : vues

Complète `lingot://spec` (deux vues d'exemple, forme, `from`, `where`, filtre optionnel). Fonctions, calculs, dates et texte : `ref/expressions`.

## Forme

- `page 20 max 100` : taille par `?limit=` (1 à 100). `page 20 numbered 50` : page N par `?page=` (1 à 50), avec ou sans filtre (recette `pagination`). `sort (a, b)` : tri par `?sort=-a` (recette `tableau`).
- Avant le `select`, sans `;` : `check <cond> else '<code>' [status 404]`, jugé après la règle, répond le code au lieu d'une liste vide (paramètres, `exists`, prédicats ; `null` échoue). Recette `verifications`.
- Comparaison ou prédicat projeté : `b.user_id = session.user_id as mine` (`null` : anonyme).

## Sources et filtres

- `from` : une table avec alias (ou une suite, plus bas). Jointure avec un paramètre : `on s.id = :service_id` ; le `on` d'un `left join` porte ensuite des inégalités.
- `[not] exists (select 1 ...)` : imbricables.
- `is [not] null` filtre après l'index.
- Suite : `from generate_series(0, 35) g` (ou `(a, b, pas)`), première source, alias obligatoire ; `g.value` est un `int`, bornes incluses. Plus de 1 000 valeurs ou pas ≤ 0 : `overflow`. `limit`, pas `page`. Jointures, `exists`, `array` : par `g.value`, recette `creneaux`. Une table jointe par `g.value` seule est lue pour tous : `lingot access` l'écrit (`by value`). Borne en paramètre sur une vue `public` : `check :n between 0 and 31 else 'bad_n'` avant le `select` (note de `lingot check`). Total par valeur : pas `(select count(*) ...)` (E0404), mais `from generate_series(0, 6) g left join t x on x.owner = session.user_id and x.at >= today() + g.value + interval '0 seconds' and x.at < today() + g.value + interval '1 day' group by g.value` avec `count(x.id)` (0 sans ligne).
- Parcours déclaré : une vue sans égalité sur sa première table finit, après `limit n` / `page n`, par `scan (<table>)` : `... where s.active = true order by s.name, s.id limit 200 scan (services);`. Recette `listes`.

## Agrégats et tri

- Agrégats : `count(*)`, `count(c)`, `sum`, `min`, `max`, avec `filter (where ...)` facultatif ; `group by` sur des colonnes ou des expressions sans agrégat (`group by date(n.created_at)`, projetée à l'identique) ; sans lui, une seule ligne, admise avec `returns one`. Sans ligne : `count` 0, `sum`, `min`, `max` `null` : `coalesce(sum(n.x), 0) as total`.
- `order by` : colonnes, expressions ou alias d'une colonne projetée (`order by total desc, lower(n.title)`), `asc` / `desc`, `nulls first` / `nulls last`. Sur une expression, le tri se fait en mémoire : `limit`, jamais `page`. Un `text` se trie octet par octet (« Éléonore » après « Zoé ») : `order by unaccent(c.name), c.id` trie sans casse ni accents ; pour une vue `page n`, range la clé dans une colonne (`name_key`, écrite `unaccent(:name)`) et trie par elle.
- Vue groupée : tri par expression du `group by` ou alias d'agrégat.

## Lignes imbriquées, objets, totaux par ligne

- `array(select ... where <égalité avec la ligne> order by ... limit n) as nom` (n ≤ 100), dans la projection d'une vue : une liste d'objets (`[{"v": 1}]`) ; une seule expression sans alias rend des valeurs (`["a", "b"]`, recette `creneaux`). Sans égalité si elle part d'une suite, aux bornes sans colonne : `array(select ... from generate_series(0, 35) g where ... order by g.value limit 36)`. Taille calculée et page : `limit <expr> max n offset <expr>` (recette `collections`).
- Série par ligne : un `array` agrège avec `group by` : `array(select g.value as back, count(x.id) as n from generate_series(0, 11) g left join t x on x.parent_id = p.id and x.day = today() - g.value group by g.value order by g.value limit 12) as weeks`. Le `on` de **chaque** table porte l'égalité avec la ligne (`x.parent_id = p.id`, sinon E0404 hors d'une vue `public` : la table serait lue pour tous), puis les conditions sur `g.value` ; `count(x.id)` rend 0 pour une valeur sans ligne. Sans suite : `array(select x.day, count(*) as n from t x where x.parent_id = p.id group by x.day order by x.day limit 30)`. Coût : un sous-plan par ligne de la vue, qui lit les lignes liées (`lingot explain` : `Collect array, one sub-plan per row`). Un agrégat sans `group by` est une valeur : sans `array`.
- Objet imbriqué : `s.id as service.id, s.name as service.name` rend `"service": {"id": 3, "name": "Coupe"}` ; un niveau, vue ou `array` ; gabarit `{{b.service.name}}`, tri `order by service.name`. Recette `api-contrat`.
- `(select <agrégat> from ... where x.parent_id = p.id) as nom` : un total par ligne, seul dans sa colonne de vue (oui/non : `exists (select 1 ...) as liked`). Une valeur faite d'agrégats (calcul, `coalesce`, `case`), une égalité avec la ligne, ni `group by`, ni `order by`, ni `limit` ; `filter` et d'autres conditions admis. Recette `agregats`.

## Refusés

`distinct`, `union`, `with`, `having`, `like` (`contains`, `starts_with`), fenêtrage, `case x when`, autres sous-requêtes, `order by 1`.

## Performance

Chaque table est atteinte par une égalité sur un paramètre, `session.user_id` ou une colonne de jointure (E0401), sauf la première table d'une vue qui porte `scan (...)`. Une inégalité ne borne que la colonne qui suit, dans la table filtrée (sur une table jointe : filtre, vue à `limit`). Une table jointe fixée à une ligne par son `id` ou un `unique` (`a.handle = :handle`) est lue d'abord : `p` se trie et se pagine comme sous `p.author_id = ...`. Le tri d'une vue `page` suit les colonnes de la table filtrée ; sinon : `limit`, qui borne le résultat. Lire plus de 200 000 lignes (`[server] max_rows_read`) : 400 `too_costly`.

Filtre facultatif sur la première table, `(:country is null or c.country = :country)` sous des `and` : paramètre donné, Lingot lit l'index (`country`, puis l'ordre) au lieu de filtrer la table entière ; absent, le plan écrit. Rien à déclarer, une seule vue suffit (pas de vues choisies par des gardes). Deux tels filtres au plus par vue ; le premier donné choisit, l'autre filtre son intervalle. Coût : un index par filtre et par ordre (tris de `sort (...)` compris), listé par `lingot_explain` (`When :country is not null`).

Plan d'une vue : outil `lingot_explain`. Lien « page suivante », filtres conservés : recette `pagination`. Fil paginé au travers d'une jointure : recette `fil`.

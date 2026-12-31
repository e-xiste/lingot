# Recette : recherche plein texte (`matches`)

```lingot
view search_notes(notebook_id id, q text = null) as
  select n.id, n.title
  from notes n
  where n.notebook_id = :notebook_id and matches(n.title, n.body, :q)
  order by rank desc, n.id desc
  page 20;
policy search_notes: can_read(:notebook_id);
```

- `matches(x.col, ..., :q)` : 1 à 8 colonnes `text` de la première table, puis le texte cherché (paramètres seulement). Un terme du `where` joint par `and`, un seul par vue.
- Mots : lettres et chiffres, sans casse ni accents (`ete` trouve `Été`), 2 à 40 caractères, pas de racinisation. Tous les mots doivent être présents ; le dernier peut être un début de mot (recherche à la frappe). Texte `null` ou vide : aucune ligne. Plus de 16 mots : `too_costly`.
- Ordre : `order by rank desc, x.id desc` (pertinence : la première colonne pèse le plus) ou `order by x.id desc` (les plus récentes, moins coûteux). `rank` ne se projette pas.
- Accès : bornez par les lignes lisibles (`x.notebook_id = :notebook_id` sous une règle qui contrôle `:notebook_id`, ou `x.owner = session.user_id`). Sans borne, seulement `public` ou `operator`. Sinon E0225.
- Les autres termes du `where` filtrent (`and n.pinned = false`). Pas de `scan`, pas d'agrégat.
- L'index est déduit et tenu à jour dans la transaction de chaque écriture. Ajouter la vue sur une table remplie : `lingot migrate` le construit.
- Classer par pertinence lit toutes les lignes trouvées : un mot très fréquent peut rendre `too_costly` ; `order by x.id desc` s'arrête à la page.
- `lingot-live` suit seul. `contains` et `starts_with` restent des comparaisons exactes.
- Résultats et liste paginée dans la même page : un curseur par liste. `page "/notes" (q text = null, cursor text = null, found_cursor text = null) load list = my_notes(cursor => :cursor) load found = search_notes(q => :q, cursor => :found_cursor)` ; `<nav ui="paginator found">` écrit ses liens dans `found_cursor` et garde `cursor`. Le nom finit par `_cursor`.
- Compte et page en une réponse, `{count, page, rows}` : vue `returns one` d'une ligne (`from shops s where s.id = :id`), `(select count(*) from items n where n.shop_id = s.id and contains(n.name, :q)) as count` et `array(select ... limit coalesce(:size, 25) max 100 offset (coalesce(:page, 1) - 1) * coalesce(:size, 25)) as rows`. L'index de `contains` sert les deux si une vue `scan (items)` cherche la même colonne.

# Recette : compteurs par groupe

`left join` garde les groupes vides (compteur à 0) ; `count(col)` ne compte que les lignes jointes ; `filter (where ...)` donne plusieurs compteurs en un passage.

```sql
view home() as
  select b.id, b.name,
         count(n.id) as note_count,
         count(n.id) filter (where n.pinned = true) as pinned_count,
         count(n.id) filter (where n.remind_on >= today()) as reminder_count
  from members m
  join notebooks b on b.id = m.notebook_id
  left join notes n on n.notebook_id = b.id
  where m.user_id = session.user_id
  group by b.id, b.name
  order by b.name, b.id
  limit 500;
```

- Toute colonne projetée hors agrégat figure dans `group by`.
- Un agrégat porte toujours `as nom`. `sum`, `min`, `max` d'un groupe vide valent `null` : `coalesce(sum(x.qty * x.price), 0) as total` (l'argument peut être un calcul).
- Une vue groupée se termine par `limit` (pas `page`).
- Les conditions sur la table du `left join` vont dans `filter (...)` ou dans le `on`, pas dans le `where` (elles élimineraient les groupes vides).
- Pas de `having` : filtre dans le gabarit.
- Ne tiens pas de compteur à la main dans les actions : un agrégat qui ne lit de la table comptée que des colonnes de largeur fixe (ni `text`, ni `id` hors de `count(n.id)`) lit un index compté déduit, une entrée par valeur distincte. `lingot explain` écrit `CountedRange`.

## Total par ligne

Dans une vue paginée ou `returns one`, où `group by` n'a pas sa place : une sous-requête d'agrégat par ligne.

```sql
view notebook_notes(notebook_id id) as
  select n.id, n.title,
         (select count(*) from note_keywords nk where nk.note_id = n.id) as keyword_count
  from notes n
  where n.notebook_id = :notebook_id
  order by n.created_at desc, n.id desc
  page 20;
```

- Une seule valeur par sous-requête, faite d'agrégats (calcul, `coalesce`, `case`), liée à la ligne par une égalité ; ni `group by`, ni `order by`, ni `limit`.
- Sans ligne, `sum`, `min`, `max` rendent `null` : `(select coalesce((100 * sum(x.min) + 270) / 540, 0) from ...)`.
- Coût : une lecture d'index par ligne affichée, puis une par valeur distincte (index compté) ou par ligne comptée. `lingot_explain` le montre.
- On ne trie ni ne filtre sur ce total.

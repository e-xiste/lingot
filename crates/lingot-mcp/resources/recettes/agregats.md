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
- Un agrégat porte toujours `as nom`. `sum`, `min`, `max` d'un groupe vide valent `null` : `coalesce(sum(n.size), 0) as total`.
- Une vue groupée se termine par `limit` (pas `page`).
- Les conditions sur la table du `left join` vont dans `filter (...)` ou dans le `on`, pas dans le `where` (elles élimineraient les groupes vides).
- Pas de `having` : filtre dans le gabarit, `{{#if b.note_count}}`.

## Total par ligne dans une page de détail

Une vue `returns one` ne mélange pas colonnes simples et agrégat, et une vue `page` ne groupe pas. Sépare : une vue pour la ligne, une vue pour le total (un agrégat sans `group by` rend toujours une ligne).

```sql
view notebook_size(notebook_id id) returns one as
  select count(n.id) as note_count, coalesce(sum(n.size), 0) as total_size
  from notes n where n.notebook_id = :notebook_id;
```

```sql
page "/notebooks/{notebook_id}" (notebook_id id)
  load notebook = notebook_detail(notebook_id => :notebook_id)
  load size = notebook_size(notebook_id => :notebook_id)
  render "notebook.html";
```

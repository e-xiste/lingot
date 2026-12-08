# Recette : historique d'une ligne et ses auteurs (`with history`)

```lingot
table notes (
  id id primary key,
  notebook_id id not null references notebooks(id) on delete cascade,
  title text not null
) with history;

view note_history(id id) as
  select h.id, h.at, h.kind, h.action, u.email as author, h.title
  from history(notes) h
  left join auth_user u on u.id = h.author
  where h.row_id = :id
  order by h.id desc
  page 20;
policy note_history: can_read_note(:id);
```

- Chaque `insert`, `update` (si une valeur change) et `delete` d'une ligne écrit une entrée, dans la même transaction : rien pour une écriture refusée ou défaite.
- Colonnes de `history(t)` : `id`, `row_id` (la ligne), `at` (seconde), `author` (`session.user_id`, `null` pour l'opérateur, un travail planifié ou un import), `action` (son nom), `kind` (`insert`, `update`, `delete`), puis les colonnes de `t` (valeurs après l'écriture, avant pour `delete`). Un `file` n'y garde que nom, taille et type : ne le projette pas nu.
- Lecture : dans une vue seulement, en première table, avec `h.row_id = :p` au premier niveau du `where`, et une règle qui contrôle `:p` pour `t` (comme `can_read_note`). Sinon E0224. Pas de `scan` : même l'opérateur lit ligne par ligne.
- Une ligne supprimée ne passe plus la règle : son historique n'est plus lisible que par l'opérateur.
- Ni `auth_user`, ni jeton de `random_token()` dans une table à historique.
- Ajouter ou retirer `with history` : `lingot migrate` (retrait : `migrate drop table history(notes);`). Les renommages suivent seuls.
- Coût : une écriture de plus par ligne écrite, comptée dans les budgets.
- Rétention : `) with history keep 90 days;` (jours, 1 à 36 500). Au démarrage puis toutes les 10 min, le serveur retire par tranches courtes les entrées plus vieilles, lignes supprimées comprises ; rien si l'horloge est figée. Ajouter ou changer `keep` : `lingot migrate`.
- `lingot-live` sur la page d'historique suit seul.

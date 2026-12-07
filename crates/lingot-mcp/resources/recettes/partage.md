# Recette : partage et rôles

Une table de membres porte tous les accès, propriétaire compris. Un seul chemin : membres → conteneur → contenu.

```sql
enum role ('owner', 'editor', 'reader');

table members (
  id          id primary key,
  notebook_id id not null references notebooks(id) on delete cascade,
  user_id     id not null references auth_user(id) on delete cascade,
  role        role not null,
  unique (notebook_id, user_id)
);

predicate can_read(notebook_id id) as
  exists (select 1 from members m
          where m.notebook_id = :notebook_id and m.user_id = session.user_id);

predicate can_edit(notebook_id id) as
  exists (select 1 from members m
          where m.notebook_id = :notebook_id and m.user_id = session.user_id
            and m.role in ('owner', 'editor'));

-- Ligne enfant : joindre jusqu'aux membres.
predicate can_edit_note(note_id id) as
  exists (select 1 from notes n
          join members m on m.notebook_id = n.notebook_id
          where n.id = :note_id and m.user_id = session.user_id
            and m.role in ('owner', 'editor'));

policy notebook_notes: can_read(:notebook_id);
policy create_note:    can_edit(:notebook_id);
policy delete_note:    can_edit_note(:note_id);
```

Insérer ou déplacer dans un carnet exige de contrôler `:notebook_id` (E0305) ; ouvert à tous : `unscoped (notebooks)`.

Le créateur devient propriétaire dans la même action :

```sql
action create_notebook(name text) as
begin
  let notebook_id = insert into notebooks (name) values (:name) returning id;
  insert into members (notebook_id, user_id, role) values (:notebook_id, session.user_id, 'owner');
end;
```

Inviter par adresse sous un rôle au moins égal (`m.role = 'owner'`) : `insert into members (notebook_id, user_id, role) select :notebook_id, u.id, :role from auth_user u where u.email = lower(:email);` après `check exists (...) else 'user_not_found';`. Boutons : la vue rend `m.role`, le gabarit teste `{{#if notebook.role != 'reader'}}`.

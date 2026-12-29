# Recipe: sharing and roles

A members table carries every access, owner included. A single path: members → container → content.

```sql
enum role ('owner', 'editor', 'reader');

table members (
  id id primary key,
  notebook_id id not null references notebooks(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  role role not null,
  unique (notebook_id, user_id)
);

predicate can_read(notebook_id id) as
  exists (select 1 from members m
          where m.notebook_id = :notebook_id and m.user_id = session.user_id);

predicate can_edit(notebook_id id) as
  exists (select 1 from members m
          where m.notebook_id = :notebook_id and m.user_id = session.user_id
            and m.role in ('owner', 'editor'));

-- Child row: join up to the members.
predicate can_edit_note(note_id id) as
  exists (select 1 from notes n
          join members m on m.notebook_id = n.notebook_id
          where n.id = :note_id and m.user_id = session.user_id
            and m.role in ('owner', 'editor'));

policy notebook_notes: can_read(:notebook_id);
policy create_note: can_edit(:notebook_id);
policy delete_note: can_edit_note(:note_id);
```

Inserting or moving into a notebook requires checking `:notebook_id` (E0305); open to all: `unscoped (notebooks)`.

The creator becomes owner:

```sql
action create_notebook(name text) as
begin
  let notebook_id = insert into notebooks (name) values (:name) returning id;
  insert into members (notebook_id, user_id, role) values (:notebook_id, session.user_id, 'owner');
end;
```

Inviting by address under `m.role = 'owner'`, to a lower role (`check :role <> 'owner' else 'bad_role';`): `insert into members (notebook_id, user_id, role) select :notebook_id, u.id, :role from auth_user u where u.email = lower(:email);` after `check exists (...) else 'user_not_found';`. Buttons: the view returns `m.role`, the template tests `{{#if notebook.role != 'reader'}}`.

## Access request approved by its `id`

```sql
table requests (
  id id primary key,
  notebook_id id not null references notebooks(id) on delete cascade,
  user_id id not null default session.user_id references auth_user(id) on delete cascade,
  unique (notebook_id, user_id)
);

action approve(request_id id) as
begin
  insert into members (notebook_id, user_id, role)
    select r.notebook_id, r.user_id, 'reader' from requests r where r.id = :request_id
    on conflict do nothing;
  delete from requests where id = :request_id;
end;
policy approve: exists (select 1 from requests r
  join members m on m.notebook_id = r.notebook_id
  where r.id = :request_id and m.user_id = session.user_id and m.role = 'owner');
```

No `unscoped`: the policy proves the row the action reads by its key (`r.id = :request_id`) and the copied column (`r.notebook_id`). A policy that proves only the requester (`r.user_id = session.user_id`) stays refused (E0305). Requesting: `insert into requests (notebook_id) values (:notebook_id) on conflict do nothing;` under `authenticated`.

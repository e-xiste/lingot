# Recette : application à rôles (administrateur, personnel, client)

Le rôle est une colonne du profil, une ligne par compte. L'administrateur écrit tout, le personnel ses dossiers, le client lit le sien. Aucun `unscoped` pour le rôle : il est **prouvé** (`ref/acces`).

```sql
enum role ('client', 'staff', 'admin');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  role role not null default 'client',
  unique (user_id)
);
table cases (
  id id primary key,
  staff_id id not null references auth_user(id) on delete restrict,
  client_id id references auth_user(id) on delete set null,
  title text not null,
  invite text,
  unique (invite)
);

predicate is_admin() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role = 'admin');
predicate is_staff() as
  exists (select 1 from profiles p where p.user_id = session.user_id and p.role in ('staff', 'admin'));
predicate can_manage(case_id id) as
  exists (select 1 from cases c where c.id = :case_id and c.staff_id = session.user_id) or is_admin();

view all_cases() as select c.id, c.title from cases c order by c.id page 20 scan (cases);
policy all_cases: is_admin();
view my_cases() as select c.id, c.title from cases c where c.staff_id = session.user_id order by c.id page 20;
policy my_cases: is_staff();
view client_cases() as select c.id, c.title from cases c where c.client_id = session.user_id order by c.id limit 50;
policy client_cases: authenticated;

action rename_case(case_id id, title text) as
begin
  update cases set title = :title where id = :case_id;
end;
policy rename_case: can_manage(:case_id);

action set_role(user_id id, role role) as
begin
  update profiles set role = :role where user_id = :user_id;
end;
policy set_role: is_admin() unscoped (profiles);
```

- Page : `load cases = all_cases() or my_cases()` ; export : `download "/cases.csv" () from all_cases() or my_cases() as csv;`.
- Prouvé : `unique (user_id)`, une seule colonne de compte, un rôle exigé qui n'est pas le défaut, et chaque action qui peut l'écrire l'exige (`set_role` ; son `unscoped (profiles)` dit que le rôle donné survit à qui l'a donné). `lingot access` : `global role proven`.
- Premier administrateur : `lingot import` (`profiles.csv`) ou une action `operator`. Inscription : recette `comptes` (défaut `client`).
- Reste à déclarer : `auth_set_password` d'un autre compte (`unscoped (auth_user)`).

## Compte d'un tiers : invitation

`auth_signup` ouvre la session de qui l'appelle : le personnel ne crée pas le compte de son client, il lui remet un lien `/join?token=...`.

```sql
action invite(case_id id) as
begin
  let token = random_token();
  update cases set invite = :token where id = :case_id and client_id is null;
  return :token as token;
end;
policy invite: can_manage(:case_id);

action join_case(token text, email text, password text) as
begin
  let c = select x.id from cases x where x.invite = :token;
  check :c is not null else 'bad_token' status 404;
  let uid = auth_signup(:email, :password);
  insert into profiles (user_id) values (:uid);
  update cases set client_id = :uid, invite = null where id = :c;
end;
policy join_case: public unscoped (cases);
```

`unscoped (cases)` : la ligne est trouvée par le jeton, pas par le compte. `cases.client_id` n'est alors plus une preuve (`lingot access`) : une action du client qui écrit par elle déclare aussi `unscoped`.

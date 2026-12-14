# Recette : application à rôles (administrateur, personnel, client)

Le rôle est une colonne du profil, une ligne par compte. L'administrateur écrit tout, le personnel ses dossiers, le client lit le sien. Le rôle est **prouvé** (`ref/acces`).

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
  invite_until timestamp,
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
- Prouvé : `unique (user_id)`, une seule colonne de compte, un rôle exigé qui n'est pas le défaut, et chaque action qui peut l'écrire l'exige (`set_role` ; son `unscoped (profiles)` dit que le rôle donné survit à qui l'a donné).
- Premier administrateur : `lingot import` (`profiles.csv`) ou une action `operator`. Inscription : recette `comptes` (défaut `client`).
- Reste à déclarer : `auth_set_password` d'un autre compte (`unscoped (auth_user)` ; elle donne le rôle, `lingot access` la nomme).
- Un rôle global ne cloisonne pas ses porteurs entre eux : sous `policy a: is_staff();`, chaque membre du personnel écrit les dossiers des autres. Cloisonner : `can_manage` (le référent, `or is_admin()`). `lingot check` le note (table fille comprise) quand `cases.staff_id` sert ailleurs de preuve ; voulu : `unscoped (cases)`.

## Compte d'un tiers : invitation

`auth_signup` ouvre la session de qui l'appelle : le personnel ne crée pas le compte de son client, il lui remet un lien `/join?token=...`.

```sql
action invite(case_id id) as
begin
  let token = random_token();
  let n = update cases set invite = :token, invite_until = now() + interval '7 days'
    where id = :case_id and client_id is null;
  check :n = 1 else 'already_joined' status 409;
  return :token as token;
end;
policy invite: can_manage(:case_id);

action join_case(token text, email text, password text) as
begin
  let uid = auth_signup(:email, :password);
  insert into profiles (user_id) values (:uid);
  let n = update cases set client_id = :uid, invite = null, invite_until = null
    where invite = :token and invite_until > now();
  check :n = 1 else 'bad_token' status 404;
end;
policy join_case: public;
```

Aucun `unscoped` : le jeton est **prouvé** (`ref/acces`), nomme la ligne, se consomme et vaut sept jours. Jeton faux : tout est défait, le compte aussi. La colonne `invite` ne se lit jamais : le lien se montre une fois, par `request.result.token` ; `c.invite is not null as invited` dit qu'une invitation court. `cases.client_id` reste une preuve pour les actions du client. Un lien survit à son émetteur : l'action qui change le référent le révoque (`set staff_id = :s, invite = null, invite_until = null`).

## Inviter dans une équipe

La place est la ligne de membre sans compte : pas de table d'invitations recopiée (E0305, une ligne trouvée par jeton puis recopiée ne prouve rien).

```sql
enum member_role ('member', 'manager');
table teams (id id primary key, name text not null);
table members (
  id id primary key,
  team_id id not null references teams(id) on delete cascade,
  user_id id references auth_user(id) on delete cascade,
  role member_role not null default 'member',
  invite text,
  invite_until timestamp,
  unique (user_id),
  unique (invite)
);
predicate manages(team_id id) as
  exists (select 1 from members m where m.team_id = :team_id and m.user_id = session.user_id and m.role = 'manager')
  or is_admin();

action invite_member(team_id id) as
begin
  let token = random_token();
  insert into members (team_id, role, invite, invite_until)
    values (:team_id, 'member', :token, now() + interval '7 days');
  return :token as token;
end;
policy invite_member: manages(:team_id);

action accept_invite(token text) as
begin
  let n = update members set user_id = session.user_id, invite = null, invite_until = null
    where invite = :token and invite_until > now();
  check :n = 1 else 'bad_invite' status 404;
end;
policy accept_invite: authenticated;
```

- Nommer un responsable : la même action avec `'manager'` sous `policy invite_manager: is_admin();`, sans `unscoped` tant que chaque règle qui éprouve `members.role` admet `or is_admin()` à côté (comme `manages`).
- Nouveau compte : `let uid = auth_signup(:email, :password);` puis `set user_id = :uid` (`policy: public`).
- En attente : `m.user_id is null as pending`. Révoquer : `delete from members where id = :id and user_id is null` sous `manages`.

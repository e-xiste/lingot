# Recipe: application with roles (administrator, staff, client)

The role is a column of the profile, one row per account. The administrator writes everything, the staff their cases, the client reads theirs. The role is **proven** (`ref/acces`).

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

- Page: `load cases = all_cases() or my_cases()`; export: `download "/cases.csv" () from all_cases() or my_cases() as csv;`.
- Proven: `unique (user_id)`, a single account column, a required role that is not the default, and every action that can write it requires it (`set_role`; its `unscoped (profiles)` says that the role given outlives whoever gave it).
- First administrator: `lingot import` (`profiles.csv`) or an `operator` action. Sign-up: recipe `comptes` (default `client`).
- Still to declare: `auth_set_password` of another account (`unscoped (auth_user)`; it gives the role, `lingot access` names it).
- A global role does not partition its holders from each other: under `policy a: is_staff();`, each staff member writes the others' cases. To partition: `can_manage` (the person in charge, `or is_admin()`). `lingot check` notes it (child table included) when `cases.staff_id` serves as proof elsewhere; intended: `unscoped (cases)`.

## A third party's account: invitation

`auth_signup` opens the session of whoever calls it: the staff do not create their client's account, they hand over a link `/join?token=...`.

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

No `unscoped`: the token is **proven** (`ref/acces`), names the row, is consumed and lasts seven days. A wrong token: everything is undone, the account too. The `invite` column is never read: the link is shown once, through `request.result.token`; `c.invite is not null as invited` says an invitation is pending. `cases.client_id` stays a proof for the client's actions. A link outlives its issuer: the action that changes the person in charge revokes it (`set staff_id = :s, invite = null, invite_until = null`).

## Inviting into a team

The seat is the member row without an account: no copied invitations table (E0305, a row found by token then copied proves nothing).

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

- Naming a manager: the same action with `'manager'` under `policy invite_manager: is_admin();`, without `unscoped` as long as every policy that tests `members.role` admits `or is_admin()` beside it (like `manages`).
- New account: `let uid = auth_signup(:email, :password);` then `set user_id = :uid` (`policy: public`).
- Pending: `m.user_id is null as pending`. Revoking: `delete from members where id = :id and user_id is null` under `manages`.

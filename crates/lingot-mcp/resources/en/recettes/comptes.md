# Recipe: sign-up with a profile, login according to the role

If sign-up also creates a row, or if login chooses the next page, write an action that calls `auth_signup` or `auth_login`. Otherwise: `lingot://recettes/auth`.

```sql
enum role ('client', 'staff');
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  name text not null,
  role role not null default 'client',
  unique (user_id)
);

action register(email text, password text, name text) as
begin
  check length(trim(:name)) between 1 and 80 else 'name_length';
  let uid = auth_signup(:email, :password);
  insert into profiles (user_id, name) values (:uid, trim(:name));
  return '/welcome' as redirect;
end;
policy register: public;

action sign_in(email text, password text) as
begin
  let uid = auth_login(:email, :password);
  let role = select p.role from profiles p where p.user_id = :uid;
  return case when :role = 'staff' then '/staff' else '/account' end as redirect;
end;
policy sign_in: public;
```

Form: `<form lingot-action="register">` with the fields `email`, `password`, `name`.

- Account and profile: both or neither. Checks, codes and attempt limit of the built-in actions; the session opens if the action succeeds.
- The address and the password are parameters passed as is; a single call per action.
- The password is read nowhere else (no `return`, no `insert`), except `check length(:password) >= 12 else 'weak';`.
- Inside the action, `session.user_id` keeps its value from before the call: use `:uid`.
- The `:uid` of `auth_signup` designates the row created (`update ... where user_id = :uid`); that of `auth_login` does not.
- Such an action is not exposed (`expose`) and not scheduled.

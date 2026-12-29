# Recipe: forgotten password

```sql
table password_resets (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  token text not null,
  expires_at timestamp not null,
  unique (token)
);
table outbox (id id primary key, recipient text not null, body text not null);

action forgot_password(email text) as
begin
  let token = random_token();
  insert into password_resets (user_id, token, expires_at)
    select u.id, :token, now() + interval '30 minutes' from auth_user u where u.email = lower(trim(:email));
  insert into outbox (recipient, body)
    select u.email, '/reset?token=' || :token from auth_user u where u.email = lower(trim(:email));
end;
policy forgot_password: public;

action reset_password(token text, password text) as
begin
  let uid = select r.user_id from password_resets r where r.token = :token and r.expires_at > now();
  check :uid is not null else 'invalid_token' status 404;
  delete from password_resets where user_id = :uid;
  auth_set_password(:uid, :password);
  return '/login' as redirect;
end;
policy reset_password: public unscoped (password_resets, auth_user);

page "/reset" (token text = '') render "reset.html";
```

`reset.html`: `<form lingot-action="reset_password">`, a hidden field `token` with value `{{params.token}}`, a `password` field.

- `let t = random_token();`: 43 unpredictable characters; no other form.
- Unknown address: nothing is written, same response.
- `unscoped (...)`: these rows are found by the token, not by `session.user_id`; without it, E0305.
- `auth_set_password(<account>, :password);`: codes `password_too_short`, `not_found` (account `null` or missing); closes the account's sessions, keeps its API tokens (`auth_revoke_tokens(<account>, null);` deletes them). Changing your own: `auth_set_password(session.user_id, :password);`, policy `authenticated`.
- A program sends `outbox`, read by an `operator` view (`lingot://recettes/operateur`).

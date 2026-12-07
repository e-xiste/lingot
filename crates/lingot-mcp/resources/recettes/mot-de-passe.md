# Recette : mot de passe oublié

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

`reset.html` : `<form lingot-action="reset_password">`, champ caché `token` de valeur `{{params.token}}`, champ `password`.

- `let t = random_token();` : 43 caractères imprévisibles ; aucune autre forme.
- Adresse inconnue : rien n'est écrit, même réponse.
- `unscoped (...)` : ces lignes sont trouvées par le jeton, pas par `session.user_id` ; sans lui, E0305.
- `auth_set_password(<compte>, :password);` : codes `password_too_short`, `not_found` (compte `null` ou absent) ; ferme les sessions du compte, garde ses jetons d'API (`auth_revoke_tokens(<compte>, null);` les supprime). Changer le sien : `auth_set_password(session.user_id, :password);`, règle `authenticated`.
- Un programme envoie `outbox`, lue par une vue `operator` (`lingot://recettes/operateur`).

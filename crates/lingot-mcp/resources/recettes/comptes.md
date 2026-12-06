# Recette : inscription avec profil, connexion selon le rôle

Si l'inscription crée aussi une ligne, ou si la connexion choisit la page suivante, écris une action qui appelle `auth_signup` ou `auth_login`. Sinon : `lingot://recettes/auth`.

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

Formulaire : `<form lingot-action="register">` avec les champs `email`, `password`, `name`.

- Compte et profil : les deux ou aucun. Contrôles, codes et limite de tentatives des actions intégrées ; la session s'ouvre si l'action réussit.
- L'adresse et le mot de passe sont des paramètres passés tels quels ; un seul appel par action.
- Le mot de passe ne se lit nulle part ailleurs (ni `return`, ni `insert`), sauf `check length(:password) >= 12 else 'weak';`.
- Dans l'action, `session.user_id` garde sa valeur d'avant l'appel : utilise `:uid`.
- `:uid` d'`auth_signup` désigne la ligne créée (`update ... where user_id = :uid`) ; celui d'`auth_login`, non.
- Une telle action ne s'expose pas (`expose`) et ne se planifie pas.

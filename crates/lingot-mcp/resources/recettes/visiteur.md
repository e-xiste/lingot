# Recette : des lignes à un visiteur sans compte

Un panier, des propositions, des favoris avant l'inscription : `session.visitor` désigne le navigateur, avec ou sans compte. Ne fabrique pas de compte anonyme.

```sql
table proposals (
  id      id primary key,
  visitor text not null default session.visitor,
  title   text not null
);
view mine() as
  select p.id, p.title from proposals p
  where p.visitor = session.visitor order by p.id limit 50;
policy mine: public;
action propose(title text) as begin
  insert into proposals (title) values (:title);
end;
policy propose: public;
action withdraw(id id) as begin
  delete from proposals where id = :id;
end;
policy withdraw: exists (select 1 from proposals p
  where p.id = :id and p.visitor = session.visitor);
```

- `session.visitor` : `text`, opaque, posé et signé par le serveur. Le cookie dure `[auth] session_days` depuis sa pose (30 jours par défaut, jusqu'à 400 : `session_days = 400` pour garder un navigateur un an). Il change à la connexion et à la déconnexion. `null` sur `/api/`, pour `schedule` et en page `cache`.
- La colonne `default session.visitor` porte le navigateur auteur. Elle ne reçoit que `session.visitor` (E0305 sinon). Laisse-la hors de l'`insert`.
- Une règle qui lit `session.visitor` se juge pour tout appelant : pas de renvoi à la connexion, 403 si elle refuse.
- Une page `cache` ne charge pas une vue qui lit `session.visitor` (E0523).
- Rattacher au compte : dans l'action qui appelle `auth_login` ou `auth_signup`, qui lit encore l'ancien navigateur : `let uid = auth_signup(:email, :password); insert into kept (owner, title) select :uid, p.title from proposals p where p.visitor = session.visitor;`.

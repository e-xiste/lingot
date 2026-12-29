# Recipe: rows for a visitor without an account

A cart, proposals, favourites before sign-up: `session.visitor` designates the browser, with or without an account. Do not make up an anonymous account.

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

- `session.visitor`: `text`, opaque, set and signed by the server. The cookie lasts `[auth] session_days` from when it is set (30 days by default, up to 400: `session_days = 400` to keep a browser for a year). It changes at login and logout. `null` under `/api/`, for `schedule` and on a `cache` page.
- The column `default session.visitor` carries the authoring browser. It receives only `session.visitor` (E0305 otherwise). Leave it out of the `insert`.
- A policy that reads `session.visitor` is judged for any caller: no redirect to login, 403 if it refuses.
- A `cache` page does not load a view that reads `session.visitor` (E0523).
- Attaching to the account: in the action that calls `auth_login` or `auth_signup`, which still reads the old browser: `let uid = auth_signup(:email, :password); insert into kept (owner, title) select :uid, p.title from proposals p where p.visitor = session.visitor;`.

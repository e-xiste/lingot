# Recipe: notify the accounts named in a JSON array (mentions)

```sql
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  handle text not null,
  unique (user_id), unique (handle)
);
table notifications (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  post_id id not null references posts(id) on delete cascade,
  unique (user_id, post_id)
);

action publish(body text, mentions json = null) as
begin
  check length(:body) between 1 and 500 else 'body_length';
  let post_id = insert into posts (body) values (:body) returning id;
  insert into notifications (user_id, post_id)
    select x.user_id, :post_id
    from json_each(:mentions, '') e
    join profiles x on x.handle = json_text(e.value, '')
    where x.user_id <> session.user_id
    on conflict do nothing;
  return :post_id as id;
end;
policy publish: authenticated unscoped (profiles);
```

- `mentions`: an array of names (`["zoe", "max"]`) or of identifiers (`join profiles x on x.id = json_id(e.value, '')`), sent by the API or a client module, or drawn from the text by an `extern function` (recipe `extensions`): `let refs = find_refs(:body);`.
- The join reads other accounts' rows: E0409 without an exemption. `unscoped (profiles)`, after the policy, declares it; `lingot access` says first the table read and where each column goes. Allowed for a table with an account column; never `auth_user` (go through your profiles table), nor under `public`.
- Write this way only what a stranger may cause: a notification, not a right.
- Unknown name, duplicate: no row. More than 10,000 elements: `too_costly`. Other rules of `json_each`: recipe `flux`.
- Displaying: `{{links p.body mention='/u/' tag='/tag/'}}` (recipe `gabarits`).

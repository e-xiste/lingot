# Recipe: ingest a feed (`json_each`)

```sql
table offers (
  id id primary key,
  ref text not null,
  title text,
  price decimal(2),
  unique (ref)
);

effect pull_offers() as
  get "https://partner.example/offers"
  then ingest(doc => response.json);

action ingest(doc json = null) as
begin
  check :doc is not null else 'not_json';
  insert into offers (ref, title, price)
  select coalesce(json_text(e.value, '/ref'), ''), json_text(e.value, '/title'),
         json_decimal(e.value, '/price', 2)
  from json_each(:doc, '/offers') e
  where json_text(e.value, '/ref') is not null
  order by e.index
  on conflict do nothing;
end;
policy ingest: operator;
```

- `json_each(j, '/p') e` (without `as`): first source of an action's `insert ... select` only (E0408). `j`: a parameter, a variable or a computation on them. `e.value` (`json`), `e.index` (`int`, from 0).
- Not an array: zero rows. More than 10,000 elements: 400 `too_costly`, nothing written; each element counts in `max_rows_read`.
- Join by equality on `id` or `unique`; no `in batches`.
- Attaching: `join lists x on x.id = json_id(e.value, '/list_id') where x.owner = session.user_id`, then `x.id`. `json_id` has no other place (E0223). Someone else's or an invalid `id`: no row.
- Outside `operator`, each joined or read table itself carries `x.<account> = session.user_id` (E0409), or an `exists` on `x.id` of members with checked writes, or `x.id = :p` that the policy proves; no chain. Naming other accounts: `unscoped (t)`, recipe `mentions`.
- `check :doc is not null`: a response that is not JSON or exceeds 65,536 bytes: `response.json` null. A long feed: by pages.
- An `ingest` that fails (`check`, `too_costly`): job `failed`, no retry. A `then` continuation has the JSON budget, even `operator`.
- ~150,000 rows/s: ingestion as `operator` or by an account, never `public`.
- Updating the row already there: `lingot://recettes/upsert`.

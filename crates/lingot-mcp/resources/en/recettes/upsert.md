# Recipe: update on conflict (`do update`)

The row that already holds the `unique` key is updated instead of being ignored.

```sql
table prices (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  ref text not null,
  price decimal(2),
  seen int not null default 0,
  unique (owner, ref)
);

action sync(doc json = null) as
begin
  insert into prices (ref, price)
  select coalesce(json_text(e.value, '/ref'), ''), json_decimal(e.value, '/price', 2)
  from json_each(:doc, '/items') e
  where json_text(e.value, '/ref') is not null
  on conflict (owner, ref) do update
    set price = coalesce(excluded.price, prices.price), seen = prices.seen + 1;
end;
policy sync: authenticated;
```

- `(k)`: all the columns of a `unique` constraint, any order (E0216); not `id`. Without a target: E0110.
- `set`: not `id`, the key or a `file`. Values: `excluded.c` (proposed row, defaults included), `prices.c` (existing row), parameters, variables, computations; no subquery. Always qualify. A key keeps its table (E0205).
- `where <cond>` after `set`: false, the row stays as it is.
- A null key: never a conflict, the row is inserted.
- Outside `operator` (E0305), a column of the key receives `session.user_id` (or its default), a `:p` that the policy checks, the `id` created by the action or `x.id` of a joined table that itself carries `x.<account> = session.user_id` (no `exists`). Otherwise an account would overwrite another's row. A shared row: `policy a: authenticated unscoped (t);`. Any account column of the key is enough: a message's recipient rewrites it.
- Two elements with the same key in one statement, or another `unique` constraint violated: `unique_violation`, the whole action is undone.
- `let n = insert ... do update ...;` counts: 1, or 0 if the `where` is false. Not `in batches` (E0902).
- `lingot access`: `upserts: prices on conflict (owner, ref) do update set price, seen`.

# Recipe: JSON contract

## Nested object: dotted alias

```sql
view staff_bookings(staff_id id) as
  select b.id, s.id as service.id, s.name as service.name, c.name as client.name
  from bookings b join services s on s.id = b.service_id
    left join clients c on c.id = b.client_id
  where b.staff_id = :staff_id order by b.start, b.id page 20;
```

```
{"rows": [{"id": 41, "service": {"id": 3, "name": "Coupe"}, "client": {"name": null}}], "next_cursor": null}
```

- `as object.key`, a single level. The object takes the place of its first key; its keys follow the order of the `select`.
- `left join` without a row: the object stays, its values are `null` (never `"client": null`).
- In a view (`returns one`, `page`, `limit`) and in an `array(select ...)`; not in an action, nor in another subquery (E0220).
- A name is a column or an object, not both; an object does not carry the name of a table alias.
- Sorting: `order by service.name`. Template: `{{b.service.name}}`; `{{b.service}}` alone is refused.

## An action's response: `returns view(...)`

```sql
expose action create_booking as post "/api/bookings" status 201 returns booking(id => id);
```

- The `returns one` view is read in the action's transaction, right after it (the state it leaves, even under concurrency), under its policy and its `check`s: body of its `GET`, status of the `expose`.
- `param => name`: a value of the `return` or a parameter of the action, without `:` or literal.
- The view refuses (403, 404, `check`): its error answers, **the action stays done**.
- An `operator` action: an `operator` view (E0606).

## Renaming the server's codes

```toml
[api.errors]
invalid_param = "invalid"
```

JSON of the `expose`s; status and `X-Lingot-Error` header kept. Not the codes of `check`s. Keys: `bad_path bad_query body_too_large division_by_zero forbidden foreign_key_violation internal invalid_cursor invalid_json invalid_param invalid_redirect method_not_allowed no_browser not_found overflow password_too_short timeout too_costly unauthenticated unique_violation unsupported_media_type`.

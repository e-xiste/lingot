# Recipe: JSON documents (`json`)

`json`: a valid JSON document, stored compact (65,536 bytes, 33 levels including the innermost value, duplicate keys refused), returned as is by the API.

```sql
table offers (
  id id primary key,
  ref text not null,
  title text,
  raw json not null,
  unique (ref)
);

effect fetch_offer(ref text) as
  get "https://partner.example/offers/{ref}"
  then save_offer(ref => :ref, doc => response.json);

action save_offer(ref text, doc json = null) as
begin
  check :doc is not null else 'not_json';
  insert into offers (ref, title, raw)
  values (:ref, json_text(:doc, '/title'), :doc);
end;
policy save_offer: operator;

view offer(id id) returns one as
  select o.id, o.title, o.raw, json_int(o.raw, '/stock') as stock
  from offers o where o.id = :id;
policy offer: public;
```

- Reading a part, through a literal JSON pointer (RFC 6901, `~1` for `/`): `json_text(j, '/a/0/b')` (`text`), `json_int` (`int`), `json_decimal(j, '/p', 2)` (`decimal(2)`, no rounding), `json_bool`, `json_get` (a `json`). Absent, `null` or of another type: `null`.
- The value read compares and sorts like any other; the `json` itself never (E0223): no `=`, `order by`, `group by`, `||`, index, `unique`, not in a `where` outside the `json_*`, not in an effect's header, path or `query` (body `json (...)`: yes).
- Inputs: through the API, the JSON value as is; elsewhere, the text is parsed; invalid: `invalid_param`. The `null` document is the null value, except `e.value` of a `null` element (`json_each`).
- Template: `{{ o.raw }}`, compact escaped text.
- A request scans at most 64 MiB of JSON (reads, `json_each`): otherwise 400 `too_costly`. A read of `:doc`: once.
- `response.json` (effect): the parsed body, or `null` if it is not valid JSON or exceeds 65,536 bytes; only to a `json = null` parameter. One row per element of an array: `lingot://recettes/flux`.

# Reference: views

Completes `lingot://spec` (two example views, shape, `from`, `where`, optional filter). Functions, arithmetic, dates and text: `ref/expressions`.

## Shape

- `page 20 max 100`: size through `?limit=` (1 to 100). `page 20 numbered 50`: page N through `?page=` (1 to 50), with or without a filter (recipe `pagination`). `sort (a, b)`: sorting through `?sort=-a` (recipe `tableau`).
- Before the `select`, without `;`: `check <cond> else '<code>' [status 404]`, judged after the policy, answers the code instead of an empty list (parameters, `exists`, predicates; `null` fails). Recipe `verifications`.
- Projected comparison or predicate: `b.user_id = session.user_id as mine` (`null`: anonymous).

## Sources and filters

- `from`: one table with an alias (or a series, below). A join with a parameter: `on s.id = :service_id`; the `on` of a `left join` then carries inequalities.
- `[not] exists (select 1 ...)`: nestable.
- `is [not] null` filters after the index.
- Series: `from generate_series(0, 35) g` (or `(a, b, step)`), first source, alias required; `g.value` is an `int`, bounds included. More than 1,000 values or step ≤ 0: `overflow`. `limit`, not `page`. Joins, `exists`, `array`: through `g.value`, recipe `creneaux`. A table joined by `g.value` alone is read for everyone: `lingot access` says so (`by value`). A bound as a parameter on a `public` view: `check :n between 0 and 31 else 'bad_n'` before the `select` (a note of `lingot check`). Total per value: not `(select count(*) ...)` (E0404), but `from generate_series(0, 6) g left join t x on x.owner = session.user_id and x.at >= today() + g.value + interval '0 seconds' and x.at < today() + g.value + interval '1 day' group by g.value` with `count(x.id)` (0 without a row).
- Declared scan: a view without equality on its first table ends, after `limit n` / `page n`, with `scan (<table>)`: `... where s.active = true order by s.name, s.id limit 200 scan (services);`. Recipe `listes`.

## Aggregates and sorting

- Aggregates: `count(*)`, `count(c)`, `sum`, `min`, `max`, with an optional `filter (where ...)`; `group by` on columns or expressions without aggregate (`group by date(n.created_at)`, projected identically); without it, a single row, allowed with `returns one`. Without a row: `count` 0, `sum`, `min`, `max` `null`: `coalesce(sum(n.x), 0) as total`.
- `order by`: columns, expressions or the alias of a projected column (`order by total desc, lower(n.title)`), `asc` / `desc`, `nulls first` / `nulls last`. On an expression, sorting happens in memory: `limit`, never `page`. A `text` sorts byte by byte ("Éléonore" after "Zoé"): `order by unaccent(c.name), c.id` sorts without case or accents; for a `page n` view, store the key in a column (`name_key`, written `unaccent(:name)`) and sort by it.
- Grouped view: sort by an expression of the `group by` or an aggregate's alias.

## Nested rows, objects, totals per row

- `array(select ... where <equality with the row> order by ... limit n) as name` (n ≤ 100), in a view's projection: a list of objects (`[{"v": 1}]`); a single expression without alias returns values (`["a", "b"]`, recipe `creneaux`). Without equality when it starts from a series, with bounds that hold no column: `array(select ... from generate_series(0, 35) g where ... order by g.value limit 36)`. Computed size and page: `limit <expr> max n offset <expr>` (recipe `collections`).
- Series per row: an `array` aggregates with `group by`: `array(select g.value as back, count(x.id) as n from generate_series(0, 11) g left join t x on x.parent_id = p.id and x.day = today() - g.value group by g.value order by g.value limit 12) as weeks`. The `on` of **each** table carries the equality with the row (`x.parent_id = p.id`, otherwise E0404 outside a `public` view: the table would be read for everyone), then the conditions on `g.value`; `count(x.id)` returns 0 for a value without a row. Without a series: `array(select x.day, count(*) as n from t x where x.parent_id = p.id group by x.day order by x.day limit 30)`. Cost: one sub-plan per row of the view, which reads the linked rows (`lingot explain`: `Collect array, one sub-plan per row`). An aggregate without `group by` is a value: no `array`.
- Nested object: `s.id as service.id, s.name as service.name` returns `"service": {"id": 3, "name": "Coupe"}`; one level, view or `array`; template `{{b.service.name}}`, sort `order by service.name`. Recipe `api-contrat`.
- `(select <aggregate> from ... where x.parent_id = p.id) as name`: a total per row, alone in its view column (yes/no: `exists (select 1 ...) as liked`). A value made of aggregates (arithmetic, `coalesce`, `case`), an equality with the row, no `group by`, `order by` or `limit`; `filter` and other conditions allowed. Recipe `agregats`.

## Refused

`distinct`, `union`, `with`, `having`, `like` (`contains`, `starts_with`), window functions, `case x when`, other subqueries, `order by 1`.

## Performance

Every table is reached by an equality on a parameter, `session.user_id` or a join column (E0401), except the first table of a view that carries `scan (...)`. An inequality bounds only the next column, in the filtered table (on a joined table: a filter, a view with `limit`). A joined table pinned to one row by its `id` or a `unique` (`a.handle = :handle`) is read first: `p` sorts and pages as under `p.author_id = ...`. The order of a `page` view follows the columns of the filtered table; otherwise: `limit`, which bounds the result. Reading more than 200,000 rows (`[server] max_rows_read`): 400 `too_costly`.

Optional filter on the first table, `(:country is null or c.country = :country)` under `and`s: parameter given, Lingot reads the index (`country`, then the order) instead of filtering the whole table; absent, the written plan. Nothing to declare, a single view is enough (no views chosen by guards). Two such filters at most per view; the first one given chooses, the other filters its range. Cost: one index per filter and per order (`sort (...)` orders included), listed by `lingot_explain` (`When :country is not null`).

Plan of a view: tool `lingot_explain`. "Next page" link, filters kept: recipe `pagination`. Paged feed across a join: recipe `fil`.

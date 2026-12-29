# Recipe: counters per group

`left join` keeps empty groups (counter at 0); `count(col)` counts only joined rows; `filter (where ...)` gives several counters in one pass.

```sql
view home() as
  select b.id, b.name,
         count(n.id) as note_count,
         count(n.id) filter (where n.pinned = true) as pinned_count,
         count(n.id) filter (where n.remind_on >= today()) as reminder_count
  from members m
  join notebooks b on b.id = m.notebook_id
  left join notes n on n.notebook_id = b.id
  where m.user_id = session.user_id
  group by b.id, b.name
  order by b.name, b.id
  limit 500;
```

- Every projected column outside an aggregate appears in `group by`.
- An aggregate always carries `as name`. `sum`, `min`, `max` of an empty group are `null`: `coalesce(sum(x.qty * x.price), 0) as total` (the argument may be a computation).
- A grouped view ends with `limit` (not `page`).
- Conditions on the `left join` table go in `filter (...)` or in the `on`, not in the `where` (they would remove the empty groups).
- No `having`: filter in the template.
- Do not keep a counter by hand in actions: an aggregate that reads from the counted table only fixed-width columns (no `text`, no `id` outside `count(n.id)`) reads a deduced counted index, one entry per distinct value. `lingot explain` writes `CountedRange`.

## Total per row

In a paged or `returns one` view, where `group by` has no place: an aggregate subquery per row.

```sql
view notebook_notes(notebook_id id) as
  select n.id, n.title,
         (select count(*) from note_keywords nk where nk.note_id = n.id) as keyword_count
  from notes n
  where n.notebook_id = :notebook_id
  order by n.created_at desc, n.id desc
  page 20;
```

- A single value per subquery, made of aggregates (arithmetic, `coalesce`, `case`), tied to the row by an equality; no `group by`, `order by` or `limit`.
- Without a row, `sum`, `min`, `max` return `null`: `(select coalesce((100 * sum(x.min) + 270) / 540, 0) from ...)`.
- Cost: one index read per row displayed, then one per distinct value (counted index) or per counted row. `lingot_explain` shows it.
- This total cannot be sorted or filtered on.

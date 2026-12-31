# Recipe: full-text search (`matches`)

```lingot
view search_notes(notebook_id id, q text = null) as
  select n.id, n.title
  from notes n
  where n.notebook_id = :notebook_id and matches(n.title, n.body, :q)
  order by rank desc, n.id desc
  page 20;
policy search_notes: can_read(:notebook_id);
```

- `matches(x.col, ..., :q)`: 1 to 8 `text` columns of the first table, then the searched text (parameters only). A term of the `where` joined by `and`, a single one per view.
- Words: letters and digits, without case or accents (`ete` finds `Été`), 2 to 40 characters, no stemming. All the words must be present; the last may be the start of a word (search as you type). `null` or empty text: no row. More than 16 words: `too_costly`.
- Order: `order by rank desc, x.id desc` (relevance: the first column weighs the most) or `order by x.id desc` (the most recent, cheaper). `rank` is not projected.
- Access: bound by the readable rows (`x.notebook_id = :notebook_id` under a policy that checks `:notebook_id`, or `x.owner = session.user_id`). Without a bound, only `public` or `operator`. Otherwise E0225.
- The other terms of the `where` filter (`and n.pinned = false`). No `scan`, no aggregate.
- The index is deduced and kept up to date in each write's transaction. Adding the view on a filled table: `lingot migrate` builds it.
- Ranking by relevance reads all the rows found: a very frequent word can return `too_costly`; `order by x.id desc` stops at the page.
- `lingot-live` follows on its own. `contains` and `starts_with` stay exact comparisons.
- Results and a paged list in the same page: one cursor per list. `page "/notes" (q text = null, cursor text = null, found_cursor text = null) load list = my_notes(cursor => :cursor) load found = search_notes(q => :q, cursor => :found_cursor)`; `<nav ui="paginator found">` writes its links into `found_cursor` and keeps `cursor`. The name ends with `_cursor`.
- Count and page in one answer, `{count, page, rows}`: a `returns one` view of one row (`from shops s where s.id = :id`), `(select count(*) from items n where n.shop_id = s.id and contains(n.name, :q)) as count` and `array(select ... limit coalesce(:size, 25) max 100 offset (coalesce(:page, 1) - 1) * coalesce(:size, 25)) as rows`. The index of `contains` serves both if a `scan (items)` view searches the same column.

# Recipe: nested rows

`array(select ...)` returns, for each row, a list of objects. The subquery is tied to the row by an equality, carries its `order by` and a `limit` ≤ 100.

```sql
view notebook_notes(notebook_id id) as
  select n.id, n.title,
         array(select k.id, k.word
               from note_keywords nk
               join keywords k on k.id = nk.keyword_id
               where nk.note_id = n.id
               order by k.word, k.id
               limit 20) as keywords
  from notes n
  where n.notebook_id = :notebook_id
  order by n.id
  page 20;
```

In the template, the list is iterated directly (without `.rows`):

```html
{{#each notes.rows as n}}
<p>{{n.title}} {{#each n.keywords as k}}<span>{{k.word}}</span>{{/each}}</p>
{{/each}}
```

In JSON: `{"id": 1, "title": "...", "keywords": [{"id": 3, "word": "idée"}]}`.

A single expression **without alias** returns bare values: `array(select k.word from ... limit 20) as words` gives `"words": ["idée", "plan"]`, read with `{{#each n.words as w}}{{w}}{{/each}}`. With `k.word as word`, or several columns: objects, read with `{{k.word}}`.

Size and page chosen by the caller (API contract `{"count", "page", "rows"}`): `limit coalesce(:size, 25) max 100 offset (coalesce(:page, 1) - 1) * coalesce(:size, 25)`. The size goes from 1 to the literal `max`, the offset is zero or positive; otherwise 400 `invalid_param`. `offset` requires an order served by an index (no expression in the `order by`): skipped rows are read, not projected, and count toward the read budget. Order chosen through `?sort=`: `sort (name, population)` after the `where` of the `returns one` view, columns of the `array` (first table, not `id`); one plan per key.

`array` exists only in a view's projection. To filter on the linked rows, use `exists` in the `where`:

```sql
and (:keyword_id is null or exists (select 1 from note_keywords x
                                    where x.note_id = n.id and x.keyword_id = :keyword_id))
```

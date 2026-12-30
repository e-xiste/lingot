# Recipe: pagination

A `page n` view receives an implicit `cursor` parameter and returns `rows` and `next_cursor`. Its order ends with `id` (ascending or `desc`) and only covers the filtered table; the view may join other tables to project columns from them. An optional filter accepts any type, enumerations included (`color color = null`).

```sql
view notebook_notes(notebook_id id, pinned bool = null) as
  select n.id, n.title, n.pinned
  from notes n
  where n.notebook_id = :notebook_id
    and (:pinned is null or n.pinned = :pinned)
  order by n.created_at desc, n.id
  page 20;

page "/notebooks/{notebook_id}" (notebook_id id, pinned bool = null, cursor text = null)
  load notes = notebook_notes(notebook_id => :notebook_id, pinned => :pinned, cursor => :cursor)
  render "notebook.html";
```

The page declares `cursor text = null` and passes it to the `load`. The "next page" link carries each filter; a `null` value goes out empty and is `null` again on arrival:

```html
{{#each notes.rows as n}}<p>{{n.title}}</p>{{else}}<p>Aucune note.</p>{{/each}}
{{#if notes.next_cursor}}
<a href="/notebooks/{{params.notebook_id}}?pinned={{params.pinned}}&amp;cursor={{notes.next_cursor}}">Page suivante</a>
{{/if}}
```

Through the API: `GET /api/...?cursor=<next_cursor>`; `next_cursor` is `null` on the last page. The cursor is signed by the server: forged, or reused with other filters or another order, it returns 400 `invalid_cursor`; from a view tied to the session, it serves only its reader.

Size chosen by the caller: `page 20 max 100` (20 ≤ max ≤ 1000) adds the implicit `limit` parameter. `?limit=50`: from 1 to 100, otherwise 400 `invalid_param` (empty too); absent: 20. The cursor stays valid from one size to another. Through a page: `(..., limit int = null)` and `load notes = notebook_notes(..., limit => :limit)`; the link carries `&amp;limit={{params.limit}}`. Without `max`, the view refuses `limit`.

Page N typed by hand (`?page=3`), with or without a filter: `page 20 numbered 50` (k × size ≤ `max_rows_read`, 200,000 by default, can be raised) adds `page int = 1`. The page declares `page int = 1` and passes `page => :page`; the `paginator` component removes it from its links. Beyond 50: empty if the list ends before, otherwise 400. Less than 1, or with a cursor: 400 `invalid_param`; with `page int = 1 else 'bad_page'`, page 1 and `request.error` (likewise `sort text = null else 'bad_sort'`). Cost: (N − 1) × 20 rows skipped (`lingot_explain`). A stable-address link written by hand: `x.next_page` and `x.prev_page` (null at the ends), `{{#if notes.next_page}}<a rel="next" href="?page={{notes.next_page}}">Next</a>{{/if}}`.

# Recipe: table, sorting, pages

Without JavaScript: sorting and pages through the address, links written by Lingot.

```sql
view books_list(q text = null) as
  select b.id, b.title, b.year from books b
  where (:q is null or contains(lower(b.title), lower(:q)))
  order by b.title, b.id
  page 20 max 100 sort (title, year)
  scan (books);
page "/books" (q text = null, sort text = null, cursor text = null, limit int = null)
  load books = books_list(q => :q, sort => :sort, cursor => :cursor, limit => :limit)
  render "books.html";
```

```html
<table ui="datatable striped hover">
  <thead><tr><th ui="sort title">Title</th><th ui="sort year">Year</th></tr></thead>
  <tbody>{{#each books.rows as b}}<tr><td>{{b.title}}</td><td>{{b.year}}</td></tr>
  {{else}}<tr><td colspan="2" ui="empty">No book.</td></tr>{{/each}}</tbody>
</table>
<nav ui="paginator books" aria-label="Pages"><a rel="first">First</a><a rel="prev">Back</a><a rel="next">Next</a></nav>
```

- `sort (...)`: projected columns (a `page n` view: from the first table, not `id`), 8 at most (E0410). `?sort=year`, `?sort=-year`; unknown key: 400. Absent: the written order.
- `<th ui="sort c">`: `aria-sort` and link set; a click reverses the direction, keeps the filters, goes back to the first page. The view declares `c`, the page passes `sort => :sort` (E0522, E0212).
- `paginator x`: `first`, `prev` (optional; not for a view read by search or distance, E0522), `next`; without a page, link disabled. No total.
- Options: `striped`, `gridlines`, `hover`, `small`, `large`, `sticky`.
- Also: `<nav ui="breadcrumb">`, `<ol ui="steps">` (one `aria-current`), `<progress ui="progress">`, `<meter ui="meter">` (labels), `ui="skeleton"`, `<nav ui="sidenav">`.
- Date: `<input ui="input calendar" type="date" min max data-calendar-label="Pick a date">` (ordered literal dates, without `step`; the label names the button, E0518), keyboard calendar, the page's language; native on touch.
